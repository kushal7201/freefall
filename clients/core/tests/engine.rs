//! The app's engine against a scripted app, brain, microphone and services.
//! Nothing on this machine is captured or touched.

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

use freefall_client_core::app::ear::Ear;
use freefall_client_core::app::engine::{Engine, Host, Input};
use freefall_client_core::app::services::{self, BrainSpec, Event, Model, Problem, Progress, Services};
use freefall_client_core::audio::{MicDevice, MicEvent, Microphone};
use freefall_client_core::backend::{AppRef, Backends, Desktop, OpenKind, Opened};
use freefall_client_core::fakes::{self, FakeApp, FakeDesktop, FakeHandles, app};
use freefall_client_core::media;
use freefall_client_core::protocol::Mode;
use freefall_client_core::safety::{UserEvent, UserEventKind};
use freefall_client_core::session::UserMonitor;
use freefall_client_core::transport::{Incoming, MemTransport, Transport, mem_pair};
use serde_json::{Value, json};

type Calls = Rc<RefCell<Vec<String>>>;

struct FakeServices {
    calls: Calls,
    spec: Rc<RefCell<Option<(u64, BrainSpec)>>>,
}

impl FakeServices {
    fn note(&self, what: impl Into<String>) {
        self.calls.borrow_mut().push(what.into());
    }
}

impl Services for FakeServices {
    fn start_brain(&mut self, run: u64, spec: &BrainSpec) {
        self.note(format!("start_brain {}", spec.provider));
        *self.spec.borrow_mut() = Some((run, spec.clone()));
    }
    fn stop_brain(&mut self) {
        self.note("stop_brain");
    }
    fn ensure_ollama(&mut self, _dir: &str, _start: bool) {
        self.note("ensure_ollama");
    }
    fn list_models(&mut self) {
        self.note("list_models");
    }
    fn warm(&mut self, model: &str) {
        self.note(format!("warm {model}"));
    }
    fn pull(&mut self, name: &str) {
        self.note(format!("pull {name}"));
    }
    fn cancel_pull(&mut self) {
        self.note("cancel_pull");
    }
    fn list_speech(&mut self) {
        self.note("list_speech");
    }
    fn install_speech(&mut self, id: &str) {
        self.note(format!("install_speech {id}"));
    }
    fn remove_speech(&mut self, id: &str) {
        self.note(format!("remove_speech {id}"));
    }
    fn cancel_speech(&mut self) {
        self.note("cancel_speech");
    }
    fn list_notes(&mut self) {
        self.note("list_notes");
    }
    fn set_note(&mut self, app: &str, text: &str) {
        self.note(format!("set_note {app}: {text}"));
    }
    fn has_key(&mut self, _vendor: &str) -> bool {
        false
    }
    fn report(&mut self) {
        self.note("report");
    }
    fn shutdown(&mut self) {
        self.note("shutdown");
    }
}

struct FakeMic {
    open: Option<Sender<MicEvent>>,
    broken: bool,
}

impl Microphone for FakeMic {
    fn devices(&mut self) -> Vec<MicDevice> {
        vec![MicDevice {
            id: "mic-1".into(),
            name: "Laptop microphone".into(),
            default: true,
        }]
    }
    fn start(&mut self, _device: &str, events: Sender<MicEvent>) -> Result<(), String> {
        if self.broken {
            return Err("No microphone is connected.".into());
        }
        events.send(MicEvent::Level(0.5)).unwrap();
        events.send(MicEvent::Chunk(vec![7; 1920])).unwrap();
        self.open = Some(events);
        Ok(())
    }
    fn stop(&mut self) {
        if let Some(tx) = self.open.take() {
            tx.send(MicEvent::Chunk(vec![8; 100])).unwrap();
        }
    }
}

/// What the test sees and scripts.
#[derive(Clone)]
struct Seen {
    told: Rc<RefCell<Vec<Value>>>,
    calls: Calls,
    spec: Rc<RefCell<Option<(u64, BrainSpec)>>>,
    brains: Rc<RefCell<Vec<MemTransport>>>,
    /// The brain's answer to the next sessions; None refuses the connection.
    created: Rc<RefCell<Option<Value>>>,
    input: Rc<RefCell<Vec<UserEvent>>>,
    fakes: Rc<RefCell<Vec<(FakeHandles, FakeApp)>>>,
    apps: Rc<RefCell<Vec<AppRef>>>,
    keys: Rc<RefCell<Vec<String>>>,
    key_error: Rc<RefCell<Option<String>>>,
    modes: Rc<RefCell<Vec<Mode>>>,
}

struct FakeHost {
    seen: Seen,
    desktop: FakeDesktop,
    services: FakeServices,
    ear: Ear,
}

impl Host for FakeHost {
    type Link = MemTransport;
    fn version(&self) -> String {
        "0.0".into()
    }
    fn tell(&mut self, line: Value) {
        self.seen.told.borrow_mut().push(line);
    }
    fn connect(&mut self, _url: &str) -> Result<MemTransport, String> {
        let Some(created) = self.seen.created.borrow().clone() else {
            return Err("cannot reach the brain: refused".into());
        };
        let (client, mut brain) = mem_pair();
        let env = json!({"type": "session.created", "id": "e", "session": "s", "ts": 1.0, "data": created});
        brain.send_text(env.to_string()).unwrap();
        self.seen.brains.borrow_mut().push(brain);
        Ok(client)
    }
    fn backends(&mut self, mode: Mode, _bound: Option<&AppRef>) -> Result<Backends, String> {
        self.seen.modes.borrow_mut().push(mode);
        let (b, h, x) = fakes::app_backends(&self.seen.apps.borrow());
        self.seen.fakes.borrow_mut().push((h, x));
        Ok(b)
    }
    fn find_app(&mut self, exe: &str) -> Option<AppRef> {
        let apps = self.seen.apps.borrow();
        apps.iter().find(|a| a.exe.eq_ignore_ascii_case(exe)).cloned()
    }
    fn desktop(&mut self) -> &mut dyn Desktop {
        *self.desktop.apps.borrow_mut() = self.seen.apps.borrow().clone();
        &mut self.desktop
    }
    fn services(&mut self) -> &mut dyn Services {
        &mut self.services
    }
    fn ear(&self) -> &Ear {
        &self.ear
    }
    fn play(&mut self, _pcm: &[u8]) {}
    fn set_keys(&mut self, talk: &str, open: &str, stop: &str) -> Result<(), String> {
        self.seen.keys.borrow_mut().push(format!("{talk}|{open}|{stop}"));
        self.seen.key_error.borrow_mut().take().map_or(Ok(()), Err)
    }
    fn monitor(&mut self) -> UserMonitor {
        let input = self.seen.input.clone();
        Box::new(move || std::mem::take(&mut *input.borrow_mut()))
    }
}

struct Run {
    e: Engine<FakeHost>,
    tx: Sender<Input>,
    rx: Receiver<Input>,
    seen: Seen,
    _dir: Dir,
}

/// The engine's data folder, gone with the test.
struct Dir(PathBuf);

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

const LOCAL: &str = "ollama:lfm3:1.7b";

fn created(provider: &str, stt: &str) -> Value {
    json!({"session": "s", "brain": "freefall/0.2", "provider": provider, "decider": "local", "stt": stt,
           "voice_local": true})
}

fn engine(name: &str) -> Run {
    engine_with(name, false)
}

fn engine_with(name: &str, broken_mic: bool) -> Run {
    let (tx, rx) = channel();
    let seen = Seen {
        told: Rc::default(),
        calls: Rc::default(),
        spec: Rc::default(),
        brains: Rc::default(),
        created: Rc::new(RefCell::new(Some(created(LOCAL, "parakeet:v3")))),
        input: Rc::default(),
        fakes: Rc::default(),
        apps: Rc::new(RefCell::new(vec![app("Word", 1), app("Notepad", 2)])),
        keys: Rc::default(),
        key_error: Rc::default(),
        modes: Rc::default(),
    };
    let mic_tx = tx.clone();
    let host = FakeHost {
        seen: seen.clone(),
        desktop: FakeDesktop::default(),
        services: FakeServices {
            calls: seen.calls.clone(),
            spec: seen.spec.clone(),
        },
        ear: Ear::new(
            move || {
                Ok(Box::new(FakeMic {
                    open: None,
                    broken: broken_mic,
                }))
            },
            move |h| {
                let _ = mic_tx.send(Input::Heard(h));
            },
        ),
    };
    let dir = std::env::temp_dir().join(format!("freefall-engine-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    Run {
        e: Engine::new(host, dir.clone()),
        tx,
        rx,
        seen,
        _dir: Dir(dir),
    }
}

impl Run {
    fn app(&mut self, line: Value) {
        self.tx.send(Input::App(line)).unwrap();
        self.e.turn(&self.rx);
    }
    fn service(&mut self, e: Event) {
        self.tx.send(Input::Service(e)).unwrap();
        self.e.turn(&self.rx);
    }
    /// Let it run for a while.
    fn wait(&mut self, ms: u64) {
        let until = Instant::now() + Duration::from_millis(ms);
        while Instant::now() < until {
            self.e.turn(&self.rx);
        }
    }
    /// Everything told since the last call.
    fn told(&self) -> Vec<Value> {
        std::mem::take(&mut *self.seen.told.borrow_mut())
    }
    /// Turn until a line of this kind is told, at most five seconds.
    fn until(&mut self, ev: &str) -> Value {
        self.until_where(ev, |_| true)
    }
    fn until_where(&mut self, ev: &str, ok: impl Fn(&Value) -> bool) -> Value {
        let start = Instant::now();
        loop {
            let found = {
                let mut told = self.seen.told.borrow_mut();
                let at = told.iter().position(|l| l["ev"] == ev && ok(l));
                at.map(|i| told.drain(..=i).next_back().unwrap())
            };
            if let Some(l) = found {
                return l;
            }
            assert!(start.elapsed() < Duration::from_secs(5), "no {ev}");
            self.e.turn(&self.rx);
        }
    }
    fn calls(&self) -> Vec<String> {
        std::mem::take(&mut *self.seen.calls.borrow_mut())
    }
    fn brain_up(&mut self) {
        let run = self.seen.spec.borrow().as_ref().unwrap().0;
        self.service(Event::BrainUp {
            run,
            url: "ws://127.0.0.1:8765/v1/session".into(),
            token: None,
        });
    }
    /// Settings, consent and a session with a local planner.
    fn ready(&mut self, settings: Value) {
        let mut s = json!({"provider": LOCAL, "consent": []});
        s.as_object_mut().unwrap().extend(settings.as_object().unwrap().clone());
        self.app(json!({"do": "configure", "settings": s}));
        self.app(json!({"do": "connect"}));
        self.service(Event::OllamaUp);
        if self.seen.spec.borrow().is_none() {
            self.service(Event::Models(Some(vec![model("lfm3:1.7b", 1_000)])));
        }
        self.brain_up();
        self.until_where("brain", |l| l["state"] == "connected");
        self.sent();
        self.calls();
        self.told();
    }
    fn say(&mut self, kind: &str, data: Value) {
        let env = json!({"type": kind, "id": "e", "session": "s", "ts": 1.0, "data": data});
        self.seen
            .brains
            .borrow_mut()
            .last_mut()
            .unwrap()
            .send_text(env.to_string())
            .unwrap();
        self.e.turn(&self.rx);
    }
    /// What the brain got since the last call: event names, with sizes for audio.
    fn sent(&self) -> Vec<(String, Value)> {
        let mut brains = self.seen.brains.borrow_mut();
        let brain = brains.last_mut().unwrap();
        let mut out = Vec::new();
        while let Some(m) = brain.recv(Duration::from_millis(5)).unwrap() {
            match m {
                Incoming::Text(t) => {
                    let v: Value = serde_json::from_str(&t).unwrap();
                    out.push((v["type"].as_str().unwrap().to_string(), v["data"].clone()));
                }
                Incoming::Binary(b) => {
                    let (kind, _, _, data) = media::decode(&b).unwrap();
                    let name = if kind as u8 == 1 { "frame" } else { "audio" };
                    out.push((name.into(), json!(data.len())));
                }
                Incoming::Closed => {
                    out.push(("closed".into(), Value::Null));
                    break;
                }
            }
        }
        out
    }
    /// Turn until the brain got this, at most five seconds; all it got.
    fn until_sent(&mut self, name: &str) -> Vec<(String, Value)> {
        let (start, mut all) = (Instant::now(), Vec::new());
        while !all.iter().any(|(n, _)| n == name) {
            assert!(start.elapsed() < Duration::from_secs(5), "no {name}: {all:?}");
            self.e.turn(&self.rx);
            all.extend(self.sent());
        }
        all
    }
    fn names(&self) -> Vec<String> {
        self.sent().into_iter().map(|(n, _)| n).collect()
    }
    fn escape_twice(&self) {
        let esc = |t| UserEvent {
            kind: UserEventKind::KeyDown { escape: true },
            tag: 0,
            t,
        };
        self.seen.input.borrow_mut().extend([esc(1.0), esc(1.2)]);
    }
}

fn model(name: &str, mb: u64) -> Model {
    Model {
        name: name.into(),
        bytes: mb * 1_000_000,
        vision: false,
        loaded: false,
    }
}

#[test]
fn it_starts_ollama_picks_an_installed_model_and_connects() {
    let mut r = engine("start");
    r.app(json!({"do": "configure", "settings": {"consent": []}}));
    assert_eq!(r.seen.keys.borrow().as_slice(), ["ctrl+win|ctrl+alt+space|"]);
    assert!(r.calls().is_empty(), "nothing starts before it is asked for");
    r.app(json!({"do": "connect"}));
    assert_eq!(r.calls(), ["ensure_ollama"]);
    r.service(Event::OllamaUp);
    assert_eq!(r.calls(), ["list_models"]);
    r.service(Event::Models(Some(vec![
        model("big:70b", 40_000),
        model("lfm3:1.7b", 1_000),
    ])));
    assert_eq!(r.calls(), ["start_brain ollama:lfm3:1.7b"]);
    r.brain_up();
    let up = r.until_where("brain", |l| l["state"] == "connected");
    assert_eq!(
        (
            up["provider"].clone(),
            up["recipients"].clone(),
            up["voice_local"].clone()
        ),
        (json!(LOCAL), json!([]), json!(true))
    );
    assert_eq!(r.calls(), ["warm lfm3:1.7b"], "in memory before the first request");
}

#[test]
fn without_a_model_simple_commands_still_work() {
    let mut r = engine("nomodel");
    r.app(json!({"do": "configure", "settings": {"consent": []}}));
    r.app(json!({"do": "connect"}));
    r.service(Event::OllamaDown {
        problem: Problem::new("Ollama is missing", "Ollama is not installed.", "model"),
    });
    let n = r.until("notice");
    assert_eq!(
        (n["short"].clone(), n["action"].clone()),
        (json!("Ollama is missing"), json!("model"))
    );
    assert!(r.calls().iter().any(|c| c.starts_with("start_brain ollama:")));
    r.brain_up();
    r.until_where("brain", |l| l["state"] == "connected");
    r.app(json!({"do": "ask", "text": "open notepad"}));
    assert!(r.names().contains(&"input.text.append".to_string()));
}

#[test]
fn nothing_is_captured_or_sent_before_the_first_yes() {
    let mut r = engine("consent");
    r.app(json!({"do": "configure", "settings": {"provider": LOCAL}}));
    r.app(json!({"do": "ask", "text": "hello"}));
    let c = r.until("consent");
    assert_eq!((c["recipients"].clone(), c["new"].clone()), (json!([]), json!([])));
    assert!(r.calls().is_empty());
    // It does not look busy while the user has to answer.
    r.until_where("activity", |l| {
        l["state"] == "waiting" && l["text"] == "Waiting for your OK"
    });
    r.app(json!({"do": "connect"}));
    r.service(Event::OllamaUp);
    r.brain_up();
    r.until("consent");
    assert_eq!(
        r.names(),
        ["session.create"],
        "connected, and nothing about the screen went out"
    );
    r.app(json!({"do": "consent", "accept": []}));
    let sent = r.names();
    assert_eq!(sent[..2], ["frame".to_string(), "media.frame.meta".to_string()]);
    assert!(sent.contains(&"input.text.append".to_string()));
}

#[test]
fn a_hosted_planner_asks_again_and_names_who_gets_the_data() {
    let mut r = engine("hosted");
    *r.seen.created.borrow_mut() = Some(json!({"session": "s", "brain": "b", "provider": "openrouter:x/y",
        "decider": "local", "stt": "parakeet:v3", "voice_local": true}));
    r.app(json!({"do": "configure", "settings": {"provider": "openrouter:x/y", "consent": []}}));
    r.app(json!({"do": "ask", "text": "hello"}));
    assert_eq!(
        r.calls(),
        ["start_brain openrouter:x/y"],
        "no Ollama for a hosted model"
    );
    r.brain_up();
    let c = r.until("consent");
    assert_eq!(
        (c["recipients"].clone(), c["new"].clone()),
        (json!(["OpenRouter"]), json!(["OpenRouter"]))
    );
    assert_eq!(r.names(), ["session.create"]);
    r.app(json!({"do": "consent", "accept": ["OpenRouter"]}));
    assert!(r.names().contains(&"input.text.append".to_string()));
}

#[test]
fn a_typed_request_brings_a_picture_first_and_the_elements_after() {
    let mut r = engine("typed");
    r.ready(json!({}));
    r.app(json!({"do": "ask", "text": "  open the report  "}));
    r.wait(60);
    let sent = r.sent();
    let names: Vec<&str> = sent.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(
        names[..4],
        ["frame", "media.frame.meta", "client.state", "input.text.append"]
    );
    assert_eq!(sent[3].1, json!({"text": "open the report"}));
    // Again with what has the keyboard by then: the first report may be older.
    assert_eq!(names[4..], ["frame", "media.frame.meta", "ax.elements", "client.state"]);
    assert_eq!(r.until("activity")["state"], "thinking");
}

#[test]
fn steps_tasks_memory_and_history_follow_the_brain() {
    let mut r = engine("steps");
    r.ready(json!({}));
    r.seen.fakes.borrow()[0].1.launcher.knows.lock().unwrap().insert(
        "Notepad".into(),
        Opened {
            kind: OpenKind::App,
            app: Some("Notepad".into()),
            target: Some(app("Notepad", 2).binding),
        },
    );
    r.app(json!({"do": "ask", "text": "open notepad"}));
    r.say(
        "task.updated",
        json!({"task_id": 1, "state": "active", "title": "open notepad", "origin": "user", "notes": []}),
    );
    let t = r.until("task");
    assert_eq!(
        (t["id"].clone(), t["state"].clone(), t["title"].clone()),
        (json!("1"), json!("active"), json!("open notepad"))
    );
    assert!(r.sent().contains(&(
        "memory.set".into(),
        json!({"text": "Recent tasks (newest first): open notepad"})
    )));
    r.say(
        "computer.commands",
        json!({"cmds": [{"cmd_id": "c1", "line": "open \"Notepad\""}]}),
    );
    let s = r.until("step");
    assert_eq!(
        (s["text"].clone(), s["state"].clone()),
        (json!("Opening Notepad"), json!("active"))
    );
    let s = r.until_where("step", |s| s["state"] != "active");
    assert_eq!(
        (s["id"].clone(), s["text"].clone(), s["state"].clone()),
        (json!("c1"), json!("Opened Notepad"), json!("done"))
    );
    r.say(
        "task.updated",
        json!({"task_id": 1, "state": "done", "title": "open notepad", "origin": "user",
               "notes": ["instant: open \"Notepad\""]}),
    );
    r.say("computer.label.updated", json!({"label": "Listening"}));
    let t = r.until("task");
    assert_eq!(
        (t["state"].clone(), t["note"].clone()),
        (json!("done"), json!("Opened Notepad"))
    );
    let h = r.until("list");
    assert_eq!(
        (h["what"].clone(), h["items"][0]["title"].clone()),
        (json!("history"), json!("open notepad"))
    );
    let a = r.until("activity");
    assert_eq!(
        (a["state"].clone(), a["text"].clone()),
        (json!("done"), json!("Opened Notepad"))
    );
    r.app(json!({"do": "list", "what": "memory"}));
    assert_eq!(r.until("list")["items"][0]["text"], json!("open notepad"));
    r.app(json!({"do": "clear", "what": "memory"}));
    assert_eq!(r.until("list")["items"], json!([]));
}

#[test]
fn a_line_that_fails_says_why_in_words() {
    let mut r = engine("fails");
    r.ready(json!({}));
    r.say("task.updated", json!({"task_id": 1, "state": "active", "title": "x"}));
    r.say(
        "computer.commands",
        json!({"cmds": [{"cmd_id": "c1", "line": "open \"Nope\""}]}),
    );
    let s = r.until_where("step", |s| s["state"] == "failed");
    assert_eq!(s["text"], json!("Opening Nope: No app or folder named \"Nope\""));
}

#[test]
fn holding_the_talk_keys_sends_speech_and_a_tap_sends_nothing() {
    let mut r = engine("talk");
    r.ready(json!({}));
    r.app(json!({"do": "talk", "on": true}));
    r.until_where("activity", |l| l["state"] == "listening");
    r.until("level");
    r.wait(500);
    r.app(json!({"do": "talk", "on": false}));
    r.until_where("activity", |l| l["state"] == "thinking");
    let sent = r.sent();
    let said = |(n, d): &(String, Value)| (n == "audio").then(|| d.as_u64().unwrap());
    assert_eq!(sent.iter().filter_map(said).sum::<u64>(), 2_020, "every sample");
    let end = sent.iter().position(|(n, _)| n == "input.audio.end").unwrap();
    assert!(
        sent[..end].iter().any(|(n, _)| n == "frame"),
        "a picture of now, before the request"
    );
    r.wait(30);
    r.sent();
    r.app(json!({"do": "talk", "on": true}));
    r.app(json!({"do": "talk", "on": false}));
    r.wait(100);
    let names = r.names();
    assert!(
        !names.iter().any(|n| n == "audio" || n == "input.audio.end"),
        "{names:?}"
    );
}

#[test]
fn speech_said_before_the_brain_is_up_waits_for_it() {
    let mut r = engine("early");
    r.app(json!({"do": "configure", "settings": {"provider": LOCAL, "consent": []}}));
    r.app(json!({"do": "talk", "on": true}));
    r.until_where("activity", |l| l["state"] == "listening");
    r.wait(250);
    r.app(json!({"do": "talk", "on": false}));
    r.until_where("activity", |l| {
        l["state"] == "thinking" && l["text"] == "Starting Ollama"
    });
    r.service(Event::OllamaUp);
    r.brain_up();
    r.wait(50);
    let sent = r.sent();
    let total: u64 = sent
        .iter()
        .filter(|(n, _)| n == "audio")
        .map(|(_, d)| d.as_u64().unwrap())
        .sum();
    assert_eq!(total, 2020, "every sample");
    assert!(sent.iter().any(|(n, _)| n == "input.audio.end"));
}

#[test]
fn a_missing_microphone_says_so() {
    let mut r = engine_with("nomic", true);
    r.ready(json!({}));
    r.app(json!({"do": "talk", "on": true}));
    let n = r.until("notice");
    assert_eq!(
        (n["full"].clone(), n["action"].clone()),
        (json!("No microphone is connected."), json!("voice"))
    );
    r.app(json!({"do": "talk", "on": false}));
    r.wait(50);
    assert!(!r.names().contains(&"input.audio.end".to_string()));
}

#[test]
fn a_question_needs_time_to_be_read_and_no_answer_is_a_no() {
    let mut r = engine("confirm");
    r.ready(json!({"countdown": 3}));
    let ask = |id: &str| json!({"confirm_id": id, "cmd_id": id, "summary": "press return (send)", "countdown_s": 60});
    r.say("confirm.request", ask("k1"));
    let q = r.until("confirm");
    assert_eq!(
        (q["id"].clone(), q["seconds"].clone(), q["detail"].clone()),
        (json!("k1"), json!(3.0), json!("In Word"))
    );
    r.sent();
    r.app(json!({"do": "confirm", "id": "k1", "approved": true}));
    assert!(r.names().is_empty(), "nobody reads that fast");
    r.wait(520);
    r.app(json!({"do": "confirm", "id": "k1", "approved": true}));
    assert_eq!(
        r.sent(),
        [("confirm.reply".into(), json!({"confirm_id": "k1", "approved": true}))]
    );
    assert_eq!(r.until("confirm_end")["approved"], json!(true));
    // A no counts at once; a second question waits its turn.
    r.say("confirm.request", ask("k2"));
    r.say("confirm.request", ask("k3"));
    r.until("confirm");
    r.app(json!({"do": "confirm", "id": "k3", "approved": false}));
    r.app(json!({"do": "confirm", "id": "k2", "approved": false}));
    assert_eq!(
        r.sent(),
        [("confirm.reply".into(), json!({"confirm_id": "k2", "approved": false}))]
    );
    assert_eq!(r.until("confirm")["id"], json!("k3"));
    r.wait(3_100);
    assert_eq!(
        r.sent(),
        [("confirm.reply".into(), json!({"confirm_id": "k3", "approved": false}))]
    );
}

#[test]
fn escape_twice_and_the_stop_button_stop_everything() {
    let mut r = engine("stop");
    r.ready(json!({}));
    r.say("task.updated", json!({"task_id": 1, "state": "active", "title": "x"}));
    r.say(
        "computer.commands",
        json!({"cmds": [{"cmd_id": "c1", "line": "wait 9000"}]}),
    );
    r.say(
        "confirm.request",
        json!({"confirm_id": "k", "cmd_id": "c2", "summary": "send", "countdown_s": 60}),
    );
    r.until("confirm");
    r.sent();
    r.escape_twice();
    r.until_where("activity", |l| l["text"] == "Stopped");
    let sent = r.sent();
    assert!(sent.contains(&("confirm.reply".into(), json!({"confirm_id": "k", "approved": false}))));
    let nack = sent.iter().find(|(n, _)| n == "computer.input.nack").unwrap();
    assert_eq!(
        (nack.1["scope"].clone(), nack.1["cmd_ids"].clone()),
        (json!("escape"), json!(["c1"]))
    );
    // The next request works again.
    r.app(json!({"do": "ask", "text": "again"}));
    assert!(r.names().contains(&"input.text.append".to_string()));
    r.app(json!({"do": "stop"}));
    assert!(r.names().contains(&"computer.input.nack".to_string()));
}

#[test]
fn a_lost_connection_comes_back_by_itself() {
    let mut r = engine("lost");
    r.ready(json!({}));
    r.say(
        "task.updated",
        json!({"task_id": 1, "state": "active", "title": "half done"}),
    );
    r.seen.brains.borrow_mut().clear();
    let b = r.until_where("brain", |l| l["state"] != "connected");
    assert_eq!(b["state"], json!("retrying"));
    r.until_where("brain", |l| l["state"] == "connected");
    assert_eq!(r.until("notice")["short"], json!("Back online"));
    r.app(json!({"do": "list", "what": "history"}));
    let h = r.until("list");
    assert_eq!(
        (h["items"][0]["title"].clone(), h["items"][0]["ok"].clone()),
        (json!("half done"), json!(false))
    );
}

#[test]
fn it_gives_up_after_a_few_tries_and_says_so() {
    let mut r = engine("giveup");
    r.ready(json!({}));
    *r.seen.created.borrow_mut() = None;
    r.seen.brains.borrow_mut().clear();
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(25) {
        r.e.turn(&r.rx);
        if r.seen.told.borrow().iter().any(|l| l["state"] == "unreachable") {
            break;
        }
    }
    r.until_where("brain", |l| l["state"] == "unreachable");
    let n = r.until("notice");
    assert_eq!(
        (n["short"].clone(), n["action"].clone()),
        (json!("Freefall could not start"), json!("retry"))
    );
    // Asking again tries again.
    *r.seen.created.borrow_mut() = Some(created(LOCAL, "off"));
    r.app(json!({"do": "ask", "text": "hello"}));
    r.until_where("brain", |l| l["state"] == "connected");
}

#[test]
fn a_brain_that_cannot_start_says_why_at_once() {
    let mut r = engine("down");
    r.app(json!({"do": "configure", "settings": {"provider": LOCAL, "consent": []}}));
    r.app(json!({"do": "connect"}));
    r.service(Event::OllamaUp);
    let run = r.seen.spec.borrow().as_ref().unwrap().0;
    r.service(Event::BrainDown {
        run: run - 1,
        problem: Problem::new("old", "an earlier one", ""),
    });
    assert!(
        !r.told().iter().any(|l| l["ev"] == "notice"),
        "late news of an earlier brain"
    );
    r.service(Event::BrainDown {
        run,
        problem: Problem::new("Freefall is damaged", "A file is missing. Install it again.", ""),
    });
    assert_eq!(r.until("notice")["short"], json!("Freefall is damaged"));
    r.calls();
    r.wait(600);
    assert_eq!(r.calls(), ["ensure_ollama"], "and it tries again");
}

#[test]
fn settings_restart_only_what_they_touch() {
    let mut r = engine("settings");
    r.ready(json!({}));
    let set = |more: Value| {
        let mut s = json!({"provider": LOCAL, "consent": []});
        s.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        json!({"do": "configure", "settings": s})
    };
    r.app(set(json!({"countdown": 5})));
    assert_eq!(r.seen.brains.borrow().len(), 1);
    r.app(set(json!({"mode": "guide"})));
    assert_eq!(
        (r.seen.brains.borrow().len(), r.calls().contains(&"stop_brain".into())),
        (2, false)
    );
    assert_eq!(r.seen.modes.borrow().as_slice(), [Mode::Background, Mode::Guide]);
    r.calls();
    r.app(json!({"do": "configure", "settings": {"provider": "ollama:other", "mode": "guide", "consent": []}}));
    assert_eq!(r.calls(), ["stop_brain", "ensure_ollama"]);
    *r.seen.key_error.borrow_mut() = Some("F8 is used by another program.".into());
    r.app(json!({"do": "configure", "settings": {"provider": "ollama:other", "mode": "guide", "consent": [], "talk_key": "f8"}}));
    assert_eq!(r.until("notice")["full"], json!("F8 is used by another program."));
}

#[test]
fn private_mode_shares_one_open_app_or_says_what_to_do() {
    let mut r = engine("private");
    r.app(json!({"do": "configure", "settings": {"provider": LOCAL, "consent": [], "capture": "app", "private_app": "paint"}}));
    r.app(json!({"do": "ask", "text": "draw a box"}));
    r.service(Event::OllamaUp);
    r.brain_up();
    let n = r.until("notice");
    assert_eq!(
        (n["short"].clone(), n["action"].clone()),
        (json!("Open paint first"), json!("privacy"))
    );
    assert!(r.seen.brains.borrow().is_empty());
    r.seen.apps.borrow_mut().push(app("Paint", 3));
    r.app(json!({"do": "ask", "text": "draw a box"}));
    let create = &r.sent()[0];
    assert_eq!(
        (create.1["target_app"].clone(), create.1["capture"].clone()),
        (json!("Paint"), json!("app"))
    );
}

/// "Replay" in History and the preview on the first page say that nothing
/// moves. So they run in a session that cannot act, whatever mode is set.
#[test]
fn a_preview_never_acts_and_the_next_request_does() {
    let mut r = engine("preview");
    r.ready(json!({"mode": "background"}));
    r.app(json!({"do": "ask", "text": "close the window", "replay": true}));
    let sent = r.until_sent("input.text.append");
    let data = |name: &str| sent.iter().find(|(n, _)| n == name).map(|(_, d)| d.clone()).unwrap();
    assert_eq!(data("session.create")["mode"], json!("dry-run"), "a session of its own");
    assert_eq!(
        (
            data("input.text.append")["text"].clone(),
            data("input.text.append")["replay"].clone()
        ),
        (json!("close the window"), json!(true))
    );
    assert_eq!(r.seen.brains.borrow().len(), 2);

    // A session starts with this word: the preview is not over with it.
    r.say("computer.label.updated", json!({"label": "Listening"}));
    r.say(
        "task.updated",
        json!({"task_id": 1, "state": "active", "title": "close the window"}),
    );
    r.wait(400);
    assert_eq!(r.seen.brains.borrow().len(), 2, "it runs still");
    r.say(
        "task.updated",
        json!({"task_id": 1, "state": "done", "title": "close the window", "notes": ["would close it"]}),
    );
    let told = r.until_where("task", |l| l["state"] == "done");
    assert_eq!(told["note"], json!("would close it"));
    // When it is over the user's own mode is back before they ask again.
    let back = r.until_sent("session.create");
    assert_eq!(
        back.iter().find(|(n, _)| n == "session.create").unwrap().1["mode"],
        json!("background")
    );
    assert_eq!(r.seen.brains.borrow().len(), 3);
    r.app(json!({"do": "ask", "text": "open notepad"}));
    let sent = r.until_sent("input.text.append");
    assert!(
        sent.iter().all(|(n, _)| n != "session.create"),
        "in the session that is open"
    );

    // Asked before the preview was over: the real one still acts.
    r.app(json!({"do": "ask", "text": "scroll down", "replay": true}));
    r.until_sent("input.text.append");
    r.app(json!({"do": "ask", "text": "scroll down"}));
    let sent = r.until_sent("input.text.append");
    assert_eq!(
        sent.iter().find(|(n, _)| n == "session.create").unwrap().1["mode"],
        json!("background")
    );

    // In dry-run mode there is nothing to change.
    let mut r = engine("preview-dry");
    r.ready(json!({"mode": "dry-run"}));
    r.app(json!({"do": "ask", "text": "scroll down", "replay": true}));
    r.until_sent("input.text.append");
    assert_eq!(r.seen.brains.borrow().len(), 1);
}

#[test]
fn drawings_answers_and_timers_reach_the_app() {
    let mut r = engine("draw");
    r.ready(json!({"mode": "guide"}));
    r.app(json!({"do": "ask", "text": "where is save"}));
    r.wait(30);
    let cmds = |line: &str| json!({"cmds": [{"cmd_id": "c", "line": line, "frame_seq": 1}]});
    r.say("computer.commands", cmds("box 10 10 20 20 \"Save\" @s keep"));
    let d = r.until("draw");
    assert_eq!(
        (d["op"].clone(), d["shape"]["label"].clone(), d["shape"]["key"].clone()),
        (json!("add"), json!("Save"), json!(1))
    );
    r.say("computer.commands", cmds("answer \"Press **Save**.\""));
    let shown = r.until("answer");
    assert_eq!(
        (&shown["text"], &shown["aloud"]),
        (&json!("Press **Save**."), &Value::Null)
    );
    // "Read this to me": the app reads it even when replies are not spoken.
    r.say(
        "computer.commands",
        cmds("answer \"Milk and \\\"good\\\" bread\" @aloud"),
    );
    let read = r.until("answer");
    assert_eq!(
        (&read["text"], &read["aloud"], &read["problem"]),
        (&json!("Milk and \"good\" bread"), &json!(true), &json!(false))
    );
    r.say("computer.commands", cmds("point 100 100 \"Here\""));
    let f = r.until("fly");
    assert_eq!(
        (f["why"].clone(), f["label"].clone(), f["x"].clone()),
        (json!("point"), json!("Here"), json!(100.5))
    );
    // One Esc clears the drawings and tells the model.
    r.sent();
    r.seen.input.borrow_mut().push(UserEvent {
        kind: UserEventKind::KeyDown { escape: true },
        tag: 0,
        t: 50.0,
    });
    assert_eq!(r.until("draw")["op"], json!("clear"));
    assert!(r.sent().contains(&(
        "draw.event".into(),
        json!({"kind": "cleared", "ids": ["s"], "by": "user"})
    )));

    let mut r = engine("timer");
    r.ready(json!({}));
    r.say(
        "computer.commands",
        json!({"cmds": [{"cmd_id": "c", "line": "system timer 1 \"tea\""}]}),
    );
    assert_eq!(r.until("timer")["label"], json!("tea"));
}

#[test]
fn hands_free_streams_until_it_is_off_and_is_deaf_to_itself() {
    let mut r = engine("live");
    r.ready(json!({}));
    r.app(json!({"do": "live", "on": true}));
    assert_eq!(r.until("live")["on"], json!(true));
    let sent = r.until_sent("audio");
    assert!(sent.contains(&("live.start".into(), json!({"provider": "local", "speak": false}))));
    r.say(
        "live.transcript",
        json!({"role": "user", "text": "freefall open notepad", "final": true}),
    );
    assert_eq!(r.until("transcript")["text"], json!("freefall open notepad"));
    // It needs its name again, and hears a request without it: the companion says so.
    r.say("live.state", json!({"on": true, "provider": "local", "open": false}));
    let l = r.until_where("live", |l| l["detail"].as_str().is_some_and(|d| d.contains("Freefall")));
    assert_eq!(l["on"], json!(true));
    r.until_where("activity", |a| a["text"] == "Say “Freefall …”");
    r.say(
        "live.transcript",
        json!({"role": "user", "text": "open Notepad.", "final": true, "ignored": true}),
    );
    assert_eq!(r.until("transcript")["ignored"], json!(true));
    r.until_where("activity", |a| a["text"] == "Say “Freefall, open Notepad”");
    r.say("live.state", json!({"on": true, "provider": "local", "open": true}));
    r.say(
        "live.transcript",
        json!({"role": "user", "text": "open Notepad", "final": true}),
    );
    r.until_where("activity", |a| a["text"] == "");
    r.app(json!({"do": "live", "on": false}));
    assert_eq!(r.until("live")["on"], json!(false));
    assert!(r.names().contains(&"live.stop".to_string()));
    // The brain refuses: it is off, and says why.
    r.app(json!({"do": "live", "on": true}));
    r.say(
        "live.state",
        json!({"on": false, "provider": "local", "error": "No speech model is installed."}),
    );
    let l = r.until_where("live", |l| l["on"] == false);
    assert_eq!(l["error"], json!("No speech model is installed."));
}

#[test]
fn the_app_in_front_is_shown_and_can_be_pinned() {
    let mut r = engine("front");
    r.ready(json!({}));
    r.seen.apps.borrow_mut().reverse();
    assert_eq!(r.until("front")["app"], json!("Notepad"));
    r.seen.apps.borrow_mut().reverse();
    let f = r.until("front");
    assert_eq!((f["app"].clone(), f["pinned"].clone()), (json!("Word"), json!(false)));
    r.app(json!({"do": "target", "pid": 2, "started": 20}));
    let f = r.until("front");
    assert_eq!((f["app"].clone(), f["pinned"].clone()), (json!("Notepad"), json!(true)));
    r.sent();
    r.app(json!({"do": "ask", "text": "type hi"}));
    let state = r.sent().into_iter().find(|(n, _)| n == "client.state").unwrap();
    assert_eq!(state.1["frontmost_app"], json!("Notepad"));
    // It closes: the app in front again.
    r.say("computer.label.updated", json!({"label": "Listening"}));
    r.seen.apps.borrow_mut().pop();
    assert_eq!(r.until_where("front", |f| f["pinned"] == false)["app"], json!("Word"));
}

#[test]
fn downloads_and_lists_are_passed_on() {
    let mut r = engine("lists");
    r.ready(json!({"provider": ""}));
    for (ask, call) in [
        (json!({"do": "pull", "name": "lfm3"}), "pull lfm3"),
        (json!({"do": "pull", "name": ""}), "cancel_pull"),
        (
            json!({"do": "speech", "op": "install", "id": "parakeet:v3"}),
            "install_speech parakeet:v3",
        ),
        (json!({"do": "list", "what": "notes"}), "list_notes"),
        (json!({"do": "note", "app": "Word", "text": "hi"}), "set_note Word: hi"),
        (json!({"do": "report"}), "report"),
    ] {
        r.app(ask);
        assert_eq!(r.calls(), [call]);
    }
    r.service(Event::Pull {
        name: "lfm3".into(),
        progress: Progress { done: 0.5, end: None },
    });
    let p = r.until("pull");
    assert_eq!(
        (p["state"].clone(), p["progress"].clone()),
        (json!("running"), json!(0.5))
    );
    r.service(Event::Speech {
        id: "parakeet:v3".into(),
        progress: Progress {
            done: 1.0,
            end: Some(Err("No space left.".into())),
        },
    });
    let s = r.until("speech");
    assert_eq!(
        (s["state"].clone(), s["error"].clone()),
        (json!("error"), json!("No space left."))
    );
    r.app(json!({"do": "list", "what": "mics"}));
    assert_eq!(r.until("list")["items"][0]["name"], json!("Laptop microphone"));
    r.app(json!({"do": "list", "what": "apps"}));
    assert_eq!(r.until("list")["items"][1]["exe"], json!("notepad"));
    r.service(Event::Notes(vec![services::Notes {
        app: "Word".into(),
        lines: vec!["hi".into()],
    }]));
    assert_eq!(r.until("list")["items"][0]["lines"], json!(["hi"]));
    r.service(Event::Report("brain: fine".into()));
    assert!(r.until("report")["text"].as_str().unwrap().contains("brain: fine"));
}

#[test]
fn a_locked_screen_is_said_once_and_simple_commands_still_run() {
    let mut r = engine("blind");
    r.ready(json!({}));
    *r.seen.fakes.borrow()[0].0.broken.borrow_mut() = Some("capture: the screen is locked".into());
    r.app(json!({"do": "ask", "text": "mute"}));
    let n = r.until("notice");
    assert_eq!(n["short"], json!("I cannot see the screen"));
    assert!(n["full"].as_str().unwrap().starts_with("The screen is locked."), "{n}");
    assert!(r.names().contains(&"input.text.append".to_string()));
    r.app(json!({"do": "ask", "text": "mute"}));
    r.wait(50);
    assert!(!r.told().iter().any(|l| l["ev"] == "notice"));
}

#[test]
fn inserted_text_is_one_clean_line() {
    let mut r = engine("insert");
    r.ready(json!({}));
    r.app(json!({"do": "insert", "text": "Hello,\r\n\u{202e}world\u{200b}  !"}));
    let sent = r.sent();
    let insert = sent.iter().find(|(n, _)| n == "answer.insert").unwrap();
    assert_eq!(insert.1, json!({"text": "Hello, world !"}));
    r.app(json!({"do": "insert", "text": " \n "}));
    assert!(!r.names().contains(&"answer.insert".to_string()));
}

#[test]
fn it_ends_when_the_app_is_gone() {
    let r = engine("gone");
    r.tx.send(Input::Gone).unwrap();
    let Run { e, rx, seen, .. } = r;
    e.run(rx);
    assert_eq!(seen.calls.borrow().last().unwrap(), "shutdown");
    assert_eq!(seen.told.borrow()[0]["ev"], json!("ready"));
}

#[test]
fn the_welcome_preview_runs_before_the_first_yes_and_sees_nothing() {
    let mut r = engine("practice");
    r.app(json!({"do": "configure", "settings": {"provider": LOCAL}}));
    r.app(json!({"do": "ask", "text": "scroll down", "replay": true}));
    r.service(Event::OllamaUp);
    r.brain_up();
    r.until_where("brain", |l| l["state"] == "connected");
    let sent = r.names();
    assert!(sent.contains(&"input.text.append".to_string()), "{sent:?}");
    assert!(!sent.contains(&"client.state".to_string()), "{sent:?}");
    assert!(!sent.contains(&"ax.elements".to_string()), "{sent:?}");
    assert!(r.calls().iter().all(|c| !c.starts_with("grab")), "{:?}", r.calls());
    // A real request still asks first.
    r.app(json!({"do": "ask", "text": "scroll down"}));
    r.until("consent");
    assert!(!r.names().contains(&"input.text.append".to_string()));
}

#[test]
fn a_preview_for_a_hosted_planner_asks_first() {
    let mut r = engine("practice-hosted");
    *r.seen.created.borrow_mut() = Some(json!({"session": "s", "brain": "b", "provider": "openrouter:x/y",
        "decider": "local", "stt": "off", "voice_local": true}));
    r.app(json!({"do": "configure", "settings": {"provider": "openrouter:x/y"}}));
    r.app(json!({"do": "ask", "text": "scroll down", "replay": true}));
    r.brain_up();
    r.until("consent");
    assert!(!r.names().contains(&"input.text.append".to_string()));
}
