//! The engine: one loop that takes what the app, the keys, the microphone,
//! the services and the brain bring, and tells the app what to show. The
//! messages are in clients/windows/APP.md.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::board::Board;
use super::ear::{Ear, Heard, Talk};
use super::pick;
use super::services::{self, BrainSpec, Problem, Progress, Services, SpeechState};
use super::settings::Settings;
use super::store::{self, History, Memory, Record};
use super::words::{self, Kind, Notice};
use crate::backend::{AppRef, Backends, Desktop};
use crate::disclosure;
use crate::lines;
use crate::overlay::Drawing;
use crate::privacy::{CaptureScope, TargetBinding};
use crate::protocol::{BrainEvent, CommandResult, ConfirmRequest, ErrorEvent, Mode, SessionCreated, TaskUpdated};
use crate::safety::{ConfirmPolicy, UserEventKind};
use crate::session::{Client, ClientConfig, Happened, UserMonitor};
use crate::transport::Transport;

/// What the engine needs of the computer. The Windows client implements it;
/// the tests use fakes.
pub trait Host {
    type Link: Transport;
    fn version(&self) -> String;
    /// One line to the app.
    fn tell(&mut self, line: Value);
    /// Open the socket to the brain.
    fn connect(&mut self, url: &str) -> Result<Self::Link, String>;
    /// Capture, accessibility, input and the rest, for one session. `bound`:
    /// the only app of a Private session.
    fn backends(&mut self, mode: Mode, bound: Option<&AppRef>) -> Result<Backends, String>;
    /// The open app whose executable is `exe`, for Private mode.
    fn find_app(&mut self, exe: &str) -> Option<AppRef>;
    fn desktop(&mut self) -> &mut dyn Desktop;
    fn services(&mut self) -> &mut dyn Services;
    fn ear(&self) -> &Ear;
    /// The voice of a hosted Live model; empty: silence now.
    fn play(&mut self, pcm: &[u8]);
    /// Set the talk, open and stop keys; "" is none.
    fn set_keys(&mut self, talk: &str, open: &str, stop: &str) -> Result<(), String>;
    /// What the user does with mouse and keyboard. Called once.
    fn monitor(&mut self) -> UserMonitor;
    /// The memory of this computer; None: not known.
    fn memory(&self) -> Option<pick::Memory> {
        None
    }
}

/// Everything that reaches the engine from outside the brain.
#[derive(Debug, Clone, PartialEq)]
pub enum Input {
    /// One line from the app.
    App(Value),
    /// The app closed its end.
    Gone,
    /// The open key was pressed.
    OpenKey,
    /// The extra stop key was pressed.
    StopKey,
    Heard(Heard),
    Service(services::Event),
}

/// How far the way to a working session is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Link {
    Off,
    /// Ollama is being started or asked.
    Ollama,
    /// Which models are installed, to pick one.
    Models,
    /// The brain is starting.
    Brain,
    Up,
}

/// What the user asked for, until the brain has it.
#[derive(Debug, Clone, PartialEq)]
enum Request {
    Text { text: String, replay: bool },
    Voice(Vec<u8>),
    Insert(String),
}

struct Question {
    id: String,
    shown: Instant,
    until: Instant,
}

/// A push to talk under way.
struct Talking {
    pcm: Vec<u8>,
    since: Instant,
    /// Audio went to the brain, so it must get an end too.
    streamed: bool,
    failed: Option<String>,
}

struct Running {
    title: String,
    started: Instant,
    at: f64,
    origin: String,
    /// What the last step did, for tasks that end without a summary.
    last: String,
    failed: bool,
}

struct Timer {
    until: Instant,
    seconds: u32,
    label: String,
}

#[derive(Default)]
struct Retry {
    tries: usize,
    at: Option<Instant>,
}

/// Seconds before each try to reach the brain again.
const RETRY: [f64; 5] = [0.5, 1.0, 2.0, 4.0, 8.0];
/// Frames after a line ran: the app needs a moment to show what it did.
const SHOTS_MS: [u64; 3] = [150, 700, 2_000];
/// A frame this often while a task runs and nothing else asks for one.
const HEARTBEAT: Duration = Duration::from_secs(5);
/// While hands-free hears someone, so a request starts from a fresh picture.
const LIVE_SHOT: Duration = Duration::from_millis(1_200);
/// Microphone level that may be speech.
const SPEECH_LEVEL: f32 = 0.18;
/// Audio kept back at the start of a push to talk: a shortcut that only
/// begins like the talk keys never reaches the brain.
const HOLD_BACK: Duration = Duration::from_millis(400);
/// Yes counts only after the question was on screen this long.
const THINK_FIRST: Duration = Duration::from_millis(500);
/// What a preview says last may come after its task ended.
const REHEARSED: Duration = Duration::from_millis(300);
/// How long the companion shows how to say what was heard without the name.
const HINT: Duration = Duration::from_secs(7);
/// Hands-free stays deaf this long after a spoken reply.
const ECHO: Duration = Duration::from_millis(400);
/// `type` lines end where the Mac's do.
const MAX_INSERT: usize = 1_000;
/// Audio the brain gets in one message.
const AUDIO_PART: usize = 9_600;

pub struct Engine<H: Host> {
    h: H,
    s: Settings,
    configured: bool,
    memory: Memory,
    history: History,
    link: Link,
    /// The app wants a connection: it comes back by itself when it drops.
    wanted: bool,
    run: u64,
    spec: Option<BrainSpec>,
    /// Where the running brain answers, and the token it proves.
    brain: Option<(String, Option<String>)>,
    /// The planner in use.
    provider: String,
    created: Option<SessionCreated>,
    /// Who receives data now.
    recipients: Vec<String>,
    asked_consent: bool,
    client: Option<Client<H::Link>>,
    monitor: Rc<RefCell<UserMonitor>>,
    /// Esc presses the monitor saw.
    escapes: Rc<RefCell<u32>>,
    waiting: VecDeque<Request>,
    retry: Retry,
    label: String,
    activity: (String, String),
    talking: Option<Talking>,
    /// The user wants hands-free.
    live: bool,
    live_on: bool,
    /// Hands-free takes a request without its name right now.
    live_open: bool,
    /// What it heard without the name, and when.
    live_missed: Option<(String, Instant)>,
    deaf_until: Option<Instant>,
    speaking: bool,
    questions: VecDeque<ConfirmRequest>,
    question: Option<Question>,
    board: Board,
    tasks: HashMap<String, Running>,
    active: Option<String>,
    remembered: HashSet<String>,
    replaying: bool,
    /// The open session only says what it would do: previews run in it,
    /// whatever mode the user picked.
    rehearsal: bool,
    /// When the preview ended or was refused.
    rehearsed: Option<Instant>,
    timers: Vec<Timer>,
    shots: VecDeque<Instant>,
    last_shot: Instant,
    pin: Option<TargetBinding>,
    front: Option<(TargetBinding, bool)>,
    next_look: Instant,
    blind_said: bool,
    models_said: Option<String>,
    /// The stop in effect was shown.
    halted: bool,
    quitting: bool,
}

impl<H: Host> Engine<H> {
    /// `data`: the folder for memory and history.
    pub fn new(mut h: H, data: PathBuf) -> Self {
        let escapes = Rc::new(RefCell::new(0));
        let (mut raw, seen) = (h.monitor(), escapes.clone());
        let monitor: UserMonitor = Box::new(move || {
            let events = raw();
            let pressed = events
                .iter()
                .filter(|e| e.tag != crate::safety::EVENT_TAG && e.kind == UserEventKind::KeyDown { escape: true });
            *seen.borrow_mut() += pressed.count() as u32;
            events
        });
        Engine {
            h,
            s: Settings::default(),
            configured: false,
            memory: Memory::open(&data),
            history: History::open(&data),
            link: Link::Off,
            wanted: false,
            run: 0,
            spec: None,
            brain: None,
            provider: String::new(),
            created: None,
            recipients: Vec::new(),
            asked_consent: false,
            client: None,
            monitor: Rc::new(RefCell::new(monitor)),
            escapes,
            waiting: VecDeque::new(),
            retry: Retry::default(),
            label: String::new(),
            activity: ("idle".into(), String::new()),
            talking: None,
            live: false,
            live_on: false,
            live_open: true,
            live_missed: None,
            deaf_until: None,
            speaking: false,
            questions: VecDeque::new(),
            question: None,
            board: Board::default(),
            tasks: HashMap::new(),
            active: None,
            remembered: HashSet::new(),
            replaying: false,
            rehearsal: false,
            rehearsed: None,
            timers: Vec::new(),
            shots: VecDeque::new(),
            last_shot: Instant::now(),
            pin: None,
            front: None,
            next_look: Instant::now(),
            blind_said: false,
            models_said: None,
            halted: false,
            quitting: false,
        }
    }

    /// Run until the app quits or closes its end.
    pub fn run(mut self, inbox: Receiver<Input>) {
        let ready = json!({ "version": self.h.version(), "pid": std::process::id() });
        self.tell("ready", ready);
        while !self.quitting {
            self.turn(&inbox);
        }
        self.close_session();
        self.h.services().shutdown();
    }

    /// One round: what came in, what the brain says, what is due.
    pub fn turn(&mut self, inbox: &Receiver<Input>) {
        let wait = if self.busy() || self.client.is_none() && self.retry.at.is_some() {
            Duration::from_millis(1)
        } else {
            Duration::from_millis(40)
        };
        match inbox.recv_timeout(wait) {
            Ok(first) => {
                self.input(first);
                while !self.quitting
                    && let Ok(next) = inbox.try_recv()
                {
                    self.input(next);
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => self.quitting = true,
        }
        if self.quitting {
            return;
        }
        self.pump();
        self.due(Instant::now());
        self.show_activity();
    }

    fn busy(&self) -> bool {
        self.talking.is_some()
            || self.active.is_some()
            || !self.shots.is_empty()
            || self.client.as_ref().is_some_and(|c| c.busy())
            || matches!(self.label.as_str(), "Thinking" | "Working")
    }

    fn tell(&mut self, ev: &str, mut fields: Value) {
        fields["ev"] = json!(ev);
        self.h.tell(fields);
    }

    fn notice(&mut self, n: &Notice) {
        self.tell(
            "notice",
            json!({ "kind": n.kind.as_str(), "short": n.short, "full": n.full, "action": n.action }),
        );
        if n.kind != Kind::Info {
            self.flash("error", &n.short);
        }
    }

    fn problem(&mut self, p: &Problem) {
        self.notice(&Notice::new(Kind::Error, &p.short, p.full.clone(), p.action));
    }

    // ------------------------------------------------------------ activity

    /// What the companion shows follows from what happens now.
    fn show_activity(&mut self) {
        let calls = self.live_words();
        let (state, text) = if self.talking.is_some() {
            ("listening", "")
        } else if self.question.is_some() {
            ("waiting", "Waiting for your answer")
        } else {
            match self.label.as_str() {
                "Thinking" => ("thinking", ""),
                "Working" => ("working", ""),
                "Waiting for you" => ("waiting", ""),
                _ if self.asked_consent && !self.waiting.is_empty() => ("waiting", "Waiting for your OK"),
                _ if !self.waiting.is_empty() => ("thinking", self.starting()),
                _ if self.live_on && !self.speaking => ("listening", calls.as_str()),
                _ => ("idle", ""),
            }
        };
        self.set_activity(state, text);
    }

    /// What hands-free waits for: its name, when it needs it. Else people speak
    /// and nothing happens. Empty: whatever is said now counts.
    fn live_words(&mut self) -> String {
        if self.live_missed.as_ref().is_some_and(|(_, at)| at.elapsed() >= HINT) {
            self.live_missed = None;
        }
        match &self.live_missed {
            Some((said, _)) if said.chars().count() <= 26 => format!("Say “Freefall, {said}”"),
            Some(_) => "Say “Freefall” first".into(),
            None if !self.live_open => "Say “Freefall …”".into(),
            None => String::new(),
        }
    }

    fn starting(&self) -> &'static str {
        match self.link {
            Link::Ollama | Link::Models => "Starting Ollama",
            Link::Brain | Link::Off => "Starting up",
            Link::Up => "",
        }
    }

    fn set_activity(&mut self, state: &str, text: &str) {
        if self.activity.0 != state || self.activity.1 != text {
            self.activity = (state.into(), text.into());
            self.tell("activity", json!({ "state": state, "text": text }));
        }
    }

    /// `done` or `error`: the app takes it back by itself.
    fn flash(&mut self, state: &str, text: &str) {
        self.tell(
            "activity",
            json!({ "state": state, "text": words::fit(text, words::SHORT) }),
        );
        self.activity = ("idle".into(), String::new());
    }

    // ------------------------------------------------------------ input

    fn input(&mut self, i: Input) {
        match i {
            Input::Gone => self.quitting = true,
            Input::App(v) => self.told(&v),
            Input::OpenKey => self.tell("key", json!({ "name": "open" })),
            Input::StopKey => self.stop(),
            Input::Heard(h) => self.heard(h),
            Input::Service(e) => self.service(e),
        }
    }

    fn told(&mut self, v: &Value) {
        let text = |k: &str| v.get(k).and_then(Value::as_str).unwrap_or_default().to_string();
        let yes = |k: &str| v.get(k).and_then(Value::as_bool).unwrap_or(false);
        match text("do").as_str() {
            "configure" => self.configure(Settings::read(v.get("settings").unwrap_or(&Value::Null))),
            "connect" => {
                self.wanted = true;
                self.retry = Retry::default();
                self.connect();
            }
            "ask" => self.ask(Request::Text {
                text: text("text").trim().to_string(),
                replay: yes("replay"),
            }),
            "talk" => {
                let t = if yes("on") { Talk::Down } else { Talk::Up };
                self.h.ear().talk(t);
            }
            "stop" => self.stop(),
            "confirm" => self.answer(&text("id"), yes("approved")),
            "consent" => self.consent(strings(v.get("accept"))),
            "insert" => {
                if let Some(text) = for_insert(&text("text")) {
                    self.ask(Request::Insert(text));
                }
            }
            "live" => self.set_live(yes("on")),
            "speaking" => {
                self.speaking = yes("on");
                self.deaf_until = (!self.speaking).then(|| Instant::now() + ECHO);
            }
            "target" => self.target(v),
            "draw_event" => self.draw_event(&text("kind"), v.get("ids")),
            "list" => self.list(&text("what")),
            "clear" => self.clear(&text("what")),
            "note" => {
                let (app, note) = (text("app"), text("text"));
                self.h.services().set_note(&app, &note);
            }
            "speech" => {
                let (op, id) = (text("op"), text("id"));
                let s = self.h.services();
                match op.as_str() {
                    "install" => s.install_speech(&id),
                    "remove" => s.remove_speech(&id),
                    "cancel" => s.cancel_speech(),
                    _ => {}
                }
            }
            "pull" => {
                let name = text("name");
                match name.trim() {
                    "" => self.h.services().cancel_pull(),
                    name => self.h.services().pull(name),
                }
            }
            "keys_changed" => {
                // Only a hosted planner, safety check or voice reads a key.
                let hosted = self.spec.as_ref().is_some_and(|s| {
                    [&s.provider, &s.stt, &s.live]
                        .iter()
                        .any(|spec| disclosure::recipient(spec, &|_| None).is_some())
                });
                if hosted {
                    self.restart_brain();
                }
            }
            "report" => self.h.services().report(),
            "quit" => self.quitting = true,
            _ => {} // newer than this engine
        }
    }

    // ------------------------------------------------------------ settings

    fn configure(&mut self, new: Settings) {
        let first = !std::mem::replace(&mut self.configured, true);
        let old = std::mem::replace(&mut self.s, new);
        let change = old.change(&self.s);
        if first || change.keys {
            let (talk, open, stop) = (
                self.s.talk_key.clone(),
                self.s.open_key.clone(),
                self.s.stop_key.clone(),
            );
            if let Err(why) = self.h.set_keys(&talk, &open, &stop) {
                self.notice(&Notice::new(Kind::Warn, "A shortcut does not work", why, ""));
            }
        }
        if let Some(c) = self.client.as_mut() {
            c.ignore_pointer(self.s.assistive);
        }
        if !first && change.memory {
            self.send_memory();
        }
        self.allow_ear();
        if first {
            return;
        }
        if change.brain {
            self.restart_brain();
        } else if change.session && self.link == Link::Up {
            self.close_session();
            self.open_session();
        }
        if (old.live_provider != self.s.live_provider || old.live_nameless != self.s.live_nameless) && self.live {
            self.set_live(false);
            self.set_live(true);
        }
    }

    fn restart_brain(&mut self) {
        self.close_session();
        if self.brain.take().is_some() || self.link == Link::Brain {
            self.h.services().stop_brain();
        }
        self.run += 1; // events of the old one are late
        self.spec = None;
        self.link = Link::Off;
        self.retry = Retry::default();
        self.tell_brain("off", "");
        if self.wanted {
            self.connect();
        }
    }

    /// Everyone who would receive data now was accepted.
    fn consented(&self) -> bool {
        self.s
            .consent
            .as_ref()
            .is_some_and(|ok| self.recipients.iter().all(|r| ok.contains(r)))
    }

    fn allow_ear(&mut self) {
        let may = self.consented();
        self.h.ear().allow(may);
        if may {
            let id = self.s.microphone.clone();
            self.h.ear().device(&id); // ready for the first press
        }
    }

    fn ask_consent(&mut self) {
        let before = self.s.consent.clone().unwrap_or_default();
        let new: Vec<&String> = self.recipients.iter().filter(|r| !before.contains(r)).collect();
        let text = if self.recipients.is_empty() {
            "Freefall reads the app you ask about and listens while you hold the talk keys. All of it stays on \
             this computer: the model, the safety check and speech recognition run here."
                .to_string()
        } else {
            format!(
                "With these settings, what Freefall sees and hears goes to {}. Everything else stays on this computer.",
                self.recipients.join(", ")
            )
        };
        let line = json!({ "recipients": self.recipients, "new": new, "text": text });
        self.asked_consent = true;
        self.tell("consent", line);
    }

    fn consent(&mut self, accepted: Vec<String>) {
        let mut all = self.s.consent.take().unwrap_or_default();
        all.extend(accepted.into_iter().filter(|n| !all.contains(n)).collect::<Vec<_>>());
        self.s.consent = Some(all);
        self.asked_consent = false;
        self.allow_ear();
        if !self.consented() {
            return; // somebody new was added meanwhile
        }
        if let Some(c) = self.client.as_mut() {
            c.cfg.sees = true;
        }
        if self.link == Link::Up {
            self.flush();
        } else if !self.waiting.is_empty() || self.live {
            self.wanted = true;
            self.connect();
        }
    }

    // ------------------------------------------------------------ connection

    fn tell_brain(&mut self, state: &str, note: &str) {
        let c = self.created.clone();
        let spec = |f: fn(&SessionCreated) -> Option<String>| c.as_ref().and_then(f).unwrap_or_default();
        let provider = Some(spec(|c| c.provider.clone()))
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| self.provider.clone());
        let line = json!({
            "state": state, "note": note, "provider": provider,
            "stt": spec(|c| c.stt.clone()), "decider": spec(|c| c.decider.clone()),
            "recipients": self.recipients,
            "voice_local": c.as_ref().is_none_or(|c| c.voice_local.unwrap_or(false))
                || !c.as_ref().and_then(|c| c.stt.as_deref()).is_some_and(|s| disclosure::recipient(s, &|_| None).is_some()),
        });
        self.tell("brain", line);
    }

    /// Go from wherever it is to an open session, one step at a time.
    fn connect(&mut self) {
        if !self.configured || self.link != Link::Off {
            return;
        }
        self.retry.at = None;
        if self.brain.is_some() {
            return self.open_session();
        }
        self.tell_brain("starting", "");
        let planner = self.s.provider.clone();
        if planner.is_empty() || is_ollama(&planner) {
            self.link = Link::Ollama;
            let (dir, start) = (self.s.ollama_dir.clone(), self.s.start_ollama);
            self.h.services().ensure_ollama(&dir, start);
        } else {
            self.start_brain(planner);
        }
    }

    fn start_brain(&mut self, provider: String) {
        self.link = Link::Brain;
        self.provider = provider.clone();
        let spec = BrainSpec {
            url: self.s.brain_url.clone(),
            start: self.s.start_brain,
            provider,
            stt: self.s.stt.clone(),
            stt_language: self.s.stt_language.clone(),
            live: self.s.live_provider.clone(),
        };
        self.run += 1;
        self.spec = Some(spec.clone());
        let run = self.run;
        self.h.services().start_brain(run, &spec);
    }

    /// No local model can plan now. Opening apps, the computer's own commands
    /// and everything else that needs no model still work, so the brain
    /// starts anyway and says so once.
    fn without_model(&mut self, p: Problem) {
        if self.models_said.as_deref() != Some(p.full.as_str()) {
            self.models_said = Some(p.full.clone());
            self.problem(&p);
        }
        let named = Some(self.s.provider.clone()).filter(|p| !p.is_empty());
        self.start_brain(named.unwrap_or_else(|| format!("ollama:{}", pick::SMALLEST)));
    }

    fn open_session(&mut self) {
        let Some((url, token)) = self.brain.clone() else {
            return;
        };
        let bound = if self.s.private {
            let exe = self.s.private_app.clone();
            match self.h.find_app(&exe) {
                Some(app) => Some(app),
                None => {
                    self.link = Link::Off;
                    self.waiting.clear();
                    let (short, full) = if exe.is_empty() {
                        (
                            "Pick the app to share".to_string(),
                            "Private mode shares one app. Pick it in Settings > Privacy.".to_string(),
                        )
                    } else {
                        (
                            format!("Open {exe} first"),
                            format!(
                                "Private mode shares only {exe}, and it has no window open. Open it, then ask \
                                 again, or share the whole screen in Settings > Privacy."
                            ),
                        )
                    };
                    self.tell_brain("off", &short);
                    return self.notice(&Notice::new(Kind::Warn, &short, full, "privacy"));
                }
            }
        } else {
            None
        };
        let mode = self.mode();
        let opened = self.h.backends(mode, bound.as_ref()).and_then(|b| {
            let link = self.h.connect(&url)?;
            let mut cfg = ClientConfig::new("freefall-windows");
            cfg.client_name = format!("freefall-windows/{}", self.h.version());
            cfg.mode = mode;
            cfg.owner_token = token;
            cfg.follow = true;
            cfg.raise = self.s.raise_apps;
            cfg.observe = true;
            cfg.confirm = ConfirmPolicy::Ask;
            cfg.confirmations = Some(self.s.confirmations);
            cfg.drive_consent = self.s.drive_allowed;
            cfg.draw = self.s.draw;
            cfg.draw_visible = self.s.draw_visible;
            cfg.live = true;
            if let Some(app) = &bound {
                let displays = b.capture.displays();
                cfg.scope = CaptureScope::Private {
                    display: crate::privacy::private_display(app.binding, &displays, &b.capture.windows())
                        .or(displays.first().map(|d| d.id))
                        .ok_or("No screen is connected.")?,
                    binding: app.binding,
                    name: app.name.clone(),
                };
            }
            let mut c = Client::new(cfg, link, b);
            let monitor = self.monitor.clone();
            c.set_user_monitor(Box::new(move || (monitor.borrow_mut())()));
            c.ignore_pointer(self.s.assistive);
            let created = c.start(Duration::from_secs(8))?;
            Ok((c, created))
        });
        match opened {
            Ok((c, created)) => self.up(c, created),
            Err(e) => self.lost(&e),
        }
    }

    fn up(&mut self, mut c: Client<H::Link>, created: SessionCreated) {
        self.recipients = disclosure::recipients(&created, &|_| None);
        if self.live
            && let Some(to) = disclosure::recipient(&self.s.live_provider, &|_| None)
        {
            self.add_recipient(to);
        }
        c.cfg.hosted = !self.recipients.is_empty();
        c.cfg.sees = self.consented();
        self.client = Some(c);
        self.created = Some(created);
        self.link = Link::Up;
        self.blind_said = false;
        self.remembered.clear();
        match self.pin {
            Some(pin) => self.pin_app(Some(pin)),
            None => {
                self.with_client(|c| {
                    c.follow_front();
                    Ok(())
                });
            }
        }
        let back = std::mem::take(&mut self.retry).tries > 0;
        self.tell_brain("connected", "");
        if back {
            self.notice(&Notice::new(
                Kind::Info,
                "Back online",
                "Freefall is connected again. A task that was running when the connection dropped was stopped; \
                 ask again to run it.",
                "",
            ));
        }
        self.allow_ear();
        self.send_memory();
        if is_ollama(&self.provider) {
            let model = self.provider["ollama:".len()..].to_string();
            self.h.services().warm(&model);
        }
        if self.consented() || self.only_practice() {
            self.flush();
        } else if !self.waiting.is_empty() || self.live {
            self.ask_consent();
        }
    }

    /// What waits are previews, and nobody but this computer would hear of
    /// them: they may run before the user agreed to share the screen, on a
    /// plain picture (`ClientConfig::sees`).
    fn only_practice(&self) -> bool {
        self.s.consent.is_none()
            && self.recipients.is_empty()
            && !self.live
            && !self.waiting.is_empty()
            && self.waiting.iter().all(is_practice)
    }

    fn add_recipient(&mut self, to: String) {
        if !self.recipients.contains(&to) {
            self.recipients.push(to);
        }
    }

    /// The mode of the open session.
    fn mode(&self) -> Mode {
        if self.rehearsal { Mode::DryRun } else { self.s.mode }
    }

    /// A session has one mode from its start to its end.
    fn reopen(&mut self, rehearsal: bool) {
        self.rehearsal = rehearsal;
        self.rehearsed = None;
        self.close_session();
        self.open_session();
    }

    /// What waited for the session goes out, in order.
    fn flush(&mut self) {
        while self.link == Link::Up
            && let Some(preview) = self.waiting.front().map(is_practice)
        {
            let rehearsal = preview && self.s.mode != Mode::DryRun;
            if rehearsal != self.rehearsal {
                return self.reopen(rehearsal); // and it comes back here
            }
            if let Some(r) = self.waiting.pop_front() {
                self.send(r);
            }
        }
        if self.live && !self.live_on && self.link == Link::Up {
            self.start_live();
        }
    }

    /// The session ended, or the brain cannot be reached.
    fn lost(&mut self, why: &str) {
        let was_up = self.client.is_some();
        self.close_session();
        self.link = Link::Off;
        if was_up || self.retry.tries > 0 || !self.waiting.is_empty() || self.wanted {
            self.try_again(why);
        } else {
            self.tell_brain("unreachable", why);
        }
    }

    fn try_again(&mut self, why: &str) {
        let Some(wait) = RETRY.get(self.retry.tries).copied() else {
            self.retry = Retry::default();
            self.waiting.clear();
            self.tell_brain("unreachable", why);
            return self.notice(&Notice::new(
                Kind::Error,
                "Freefall could not start",
                format!("{} Ask again to try once more.", sentence(why)),
                "retry",
            ));
        };
        self.retry.tries += 1;
        self.retry.at = Some(Instant::now() + Duration::from_secs_f64(wait));
        self.tell_brain("retrying", why);
        if self.retry.tries == 2 {
            self.notice(&Notice::new(
                Kind::Warn,
                "Connecting again",
                format!(
                    "{} Freefall is trying again by itself. Nothing runs until it is back.",
                    sentence(why)
                ),
                "",
            ));
        }
    }

    /// End the session and everything that belongs to it.
    fn close_session(&mut self) {
        if let Some(mut c) = self.client.take() {
            c.release_input();
        }
        self.created = None;
        self.label.clear();
        self.shots.clear();
        self.questions.clear();
        self.end_question(false);
        self.live_on = false;
        self.h.play(&[]);
        for out in self.board.clear() {
            self.tell("draw", out);
        }
        let open: Vec<String> = self.tasks.keys().cloned().collect();
        for id in open {
            self.end_task(&id, false, "Stopped: the connection closed");
        }
        self.active = None;
        if self.link == Link::Up {
            self.link = Link::Off;
        }
    }

    // ------------------------------------------------------------ services

    fn service(&mut self, e: services::Event) {
        use services::Event;
        match e {
            Event::BrainUp { run, url, token } if run == self.run => {
                self.brain = Some((url, token));
                self.link = Link::Off;
                self.open_session();
            }
            Event::BrainDown { run, problem } if run == self.run => {
                let starting = self.link == Link::Brain;
                self.brain = None;
                self.spec = None;
                self.lost(&problem.full);
                // A start that failed has a reason the user can act on; say
                // it at once instead of after every try.
                if starting && self.retry.tries <= 1 {
                    self.problem(&problem);
                }
            }
            Event::BrainUp { .. } | Event::BrainDown { .. } => {} // an earlier one
            Event::OllamaUp => match self.link {
                Link::Ollama if self.s.provider.is_empty() => {
                    self.link = Link::Models;
                    self.h.services().list_models();
                }
                Link::Ollama => {
                    let planner = self.s.provider.clone();
                    self.start_brain(planner);
                }
                _ => {}
            },
            Event::OllamaDown { problem } => match self.link {
                Link::Ollama | Link::Models => self.without_model(problem),
                _ if is_ollama(&self.provider) => self.problem(&problem),
                _ => {}
            },
            Event::Models(list) => {
                let items: Vec<Value> = list
                    .iter()
                    .flatten()
                    .map(|m| json!({ "name": m.name, "size": m.bytes, "vision": m.vision, "loaded": m.loaded }))
                    .collect();
                let note = if list.is_none() { "Ollama is not running." } else { "" };
                self.tell("list", json!({ "what": "models", "items": items, "note": note }));
                if self.link == Link::Models {
                    match pick::local(&list.unwrap_or_default(), self.h.memory()) {
                        Some(planner) => self.start_brain(planner),
                        None => self.without_model(Problem::new(
                            "No model yet",
                            "Freefall needs a model on this computer to plan bigger tasks. Download the suggested \
                             one in Settings > Model; it is free. Opening apps, volume, windows and other simple \
                             commands work already.",
                            "model",
                        )),
                    }
                }
            }
            Event::Warm { result, .. } => {
                if let Err(p) = result {
                    self.problem(&p);
                }
            }
            Event::Pull { name, progress } => {
                let done = matches!(progress.end, Some(Ok(())));
                let line = progress_line(&progress);
                self.tell("pull", with(line, "name", json!(name)));
                if done {
                    self.h.services().list_models();
                    // The first model: from now on it plans.
                    if self.s.provider.is_empty() && self.wanted {
                        self.models_said = None;
                        self.restart_brain();
                    }
                }
            }
            Event::SpeechModels(list) => {
                let items: Vec<Value> = list
                    .iter()
                    .map(|m| {
                        json!({ "id": m.id, "name": m.name, "size_mb": m.size_mb, "note": m.note,
                                "state": speech_state(m.state) })
                    })
                    .collect();
                self.tell("list", json!({ "what": "speech", "items": items, "note": "" }));
            }
            Event::Speech { id, progress } => {
                let done = matches!(progress.end, Some(Ok(())));
                let mut line = progress_line(&progress);
                if line["state"] == "running" {
                    line["state"] = json!("installing");
                } else if done {
                    line["state"] = json!("ready");
                }
                self.tell("speech", with(line, "id", json!(id)));
                if progress.end.is_some() {
                    self.h.services().list_speech();
                }
                if done && self.s.stt.is_empty() && self.brain.is_some() {
                    self.restart_brain(); // it picks the model up when it starts
                }
            }
            Event::Notes(list) => {
                let items: Vec<Value> = list.iter().map(|n| json!({ "app": n.app, "lines": n.lines })).collect();
                self.tell("list", json!({ "what": "notes", "items": items }));
            }
            Event::Report(text) => {
                let own = format!(
                    "Mode: {}. Screen: {}. Session: {}. Hands-free: {}.\n",
                    self.s.mode.as_str(),
                    if self.s.private { "one app" } else { "whole screen" },
                    if self.link == Link::Up { "open" } else { "closed" },
                    if self.live_on { "on" } else { "off" },
                );
                self.tell("report", json!({ "text": own + &text }));
            }
        }
    }

    // ------------------------------------------------------------ requests

    fn ask(&mut self, r: Request) {
        if matches!(&r, Request::Text { text, .. } if text.is_empty()) {
            return;
        }
        // A preview in the welcome window, before the question: where it goes
        // is known once the session is open (`only_practice`).
        let practice = is_practice(&r) && self.s.consent.is_none();
        self.waiting.push_back(r);
        if !self.consented() && (!practice || self.link == Link::Up && !self.only_practice()) {
            return self.ask_consent();
        }
        if self.link == Link::Up {
            return self.flush();
        }
        self.wanted = true;
        if self.retry.at.is_some() {
            // Asked while it waits to try again: try now.
            self.retry.at = None;
        }
        self.connect();
    }

    /// Hand a request to the brain, with a picture of now before it.
    fn send(&mut self, r: Request) {
        self.replaying = matches!(r, Request::Text { replay: true, .. });
        if !self.begin() {
            return;
        }
        let sent = self.with_client(|c| match &r {
            Request::Text { text, replay: false } => c.send_text(text),
            Request::Text { text, replay: true } => c.send_replay(text),
            Request::Insert(text) => c.insert_answer(text),
            Request::Voice(pcm) => {
                for part in pcm.chunks(AUDIO_PART) {
                    c.send_audio(part)?;
                }
                c.end_audio()
            }
        });
        if sent.is_none() {
            return;
        }
        self.after_request();
    }

    /// A new request: whatever was stopped may run again, in the app the user
    /// is in, and the brain gets a picture of now.
    fn begin(&mut self) -> bool {
        let drive = self.mode() == Mode::Drive;
        self.halted = false;
        self.with_client(|c| {
            c.reset();
            c.asked_now();
            c.follow_front();
            if drive {
                // The user typed in the panel: real keys must not go there.
                let _ = c.bring_forward();
            }
            c.capture(false)?;
            c.sync_state()
        })
        .is_some()
    }

    /// The elements follow the first picture, for requests the model plans.
    fn after_request(&mut self) {
        self.label = "Thinking".into();
        self.shots = VecDeque::from([Instant::now()]);
        self.say_blind();
        let over = self.client.as_ref().and_then(|c| c.capture_over()).map(str::to_string);
        if over.is_some() {
            // Private mode: the shared app closed. The next request finds it again.
            self.close_session();
            self.notice(&Notice::new(
                Kind::Warn,
                "The shared app was closed",
                "Private mode shares one app, and that app is gone. Open it and ask again.",
                "privacy",
            ));
        }
    }

    /// The screen cannot be seen: said once, until it can again.
    fn say_blind(&mut self) {
        let why = self.client.as_ref().and_then(|c| c.blind()).map(str::to_string);
        match why {
            Some(why) if !self.blind_said => {
                self.blind_said = true;
                let full = format!(
                    "{} Simple commands still work, but Freefall cannot look at the screen.",
                    sentence(
                        ["capture: ", "capture_paused: "]
                            .iter()
                            .find_map(|code| why.strip_prefix(code))
                            .unwrap_or(&why)
                    )
                );
                self.notice(&Notice::new(Kind::Warn, "I cannot see the screen", full, ""));
            }
            None => self.blind_said = false,
            _ => {}
        }
    }

    /// Run something on the session; a broken connection ends it.
    fn with_client<T>(&mut self, f: impl FnOnce(&mut Client<H::Link>) -> Result<T, String>) -> Option<T> {
        match f(self.client.as_mut()?) {
            Ok(v) => Some(v),
            Err(e) => {
                self.lost(&e);
                None
            }
        }
    }

    fn stop(&mut self) {
        self.waiting.clear();
        self.h.play(&[]);
        if let Some(t) = self.talking.take()
            && t.streamed
        {
            self.with_client(|c| c.end_audio());
        }
        self.with_client(|c| c.stop());
        self.stopped();
    }

    /// Esc twice, the stop button or the stop key: everything is over.
    fn stopped(&mut self) {
        self.halted = true;
        self.label.clear();
        self.shots.clear();
        self.questions.clear();
        self.end_question(false);
        self.tell("home", json!({}));
        self.flash("idle", "Stopped");
        if self.live {
            self.live = false;
            self.end_live("Stopped");
        }
    }

    // ------------------------------------------------------------ voice

    fn heard(&mut self, h: Heard) {
        match h {
            Heard::Devices(list) => {
                let items: Vec<Value> = list
                    .iter()
                    .map(|d| json!({ "id": d.id, "name": d.name, "default": d.default }))
                    .collect();
                self.tell("list", json!({ "what": "mics", "items": items }));
            }
            Heard::Level(v) => {
                self.tell("level", json!({ "v": (v * 100.0).round() / 100.0 }));
                if self.live_on && v >= SPEECH_LEVEL && !self.deaf() && self.last_shot.elapsed() >= LIVE_SHOT {
                    self.shots.push_back(Instant::now());
                }
            }
            Heard::Open => {
                if !self.consented() {
                    return self.ask_consent();
                }
                self.h.play(&[]); // the user speaks: silence
                self.talking = Some(Talking {
                    pcm: Vec::new(),
                    since: Instant::now(),
                    streamed: false,
                    failed: None,
                });
                if self.link != Link::Up {
                    self.wanted = true;
                    self.connect();
                } else if is_ollama(&self.provider) {
                    // In memory by the time the words are.
                    let model = self.provider["ollama:".len()..].to_string();
                    self.h.services().warm(&model);
                }
            }
            Heard::Audio(pcm) if self.talking.is_some() => self.talk(&pcm),
            Heard::Audio(pcm) => {
                if self.live_on && !self.deaf() {
                    self.with_client(|c| c.send_audio(&pcm));
                }
            }
            Heard::Cancelled => {
                if let Some(t) = self.talking.take()
                    && t.streamed
                {
                    // Too late to take it back: what was said is a request.
                    self.finish_talk(t);
                }
            }
            Heard::Done => {
                if let Some(t) = self.talking.take() {
                    self.finish_talk(t);
                }
            }
            Heard::Muted(why) => {
                self.notice(&Notice::new(Kind::Warn, "The microphone is silent", why, "voice"));
            }
            Heard::Failed(why) => self.mic_failed(why),
        }
    }

    fn deaf(&self) -> bool {
        self.speaking || self.deaf_until.is_some_and(|t| Instant::now() < t)
    }

    fn talk(&mut self, pcm: &[u8]) {
        let Some(t) = self.talking.as_mut() else { return };
        t.pcm.extend_from_slice(pcm);
        // With a session the words go up while they are spoken, so most of
        // them are transcribed by the time the keys go up.
        if self.link == Link::Up && t.since.elapsed() >= HOLD_BACK {
            let part = std::mem::take(&mut t.pcm);
            t.streamed = true;
            self.with_client(|c| {
                for part in part.chunks(AUDIO_PART) {
                    c.send_audio(part)?;
                }
                Ok(())
            });
        }
    }

    fn finish_talk(&mut self, t: Talking) {
        if let Some(why) = t.failed.filter(|_| t.pcm.is_empty() && !t.streamed) {
            return self.notice(&Notice::new(Kind::Error, "The microphone does not work", why, "voice"));
        }
        if !t.streamed {
            return self.ask(Request::Voice(t.pcm));
        }
        if !self.begin() {
            return;
        }
        let sent = self.with_client(|c| {
            for part in t.pcm.chunks(AUDIO_PART) {
                c.send_audio(part)?;
            }
            c.end_audio()
        });
        if sent.is_some() {
            self.after_request();
        }
    }

    fn mic_failed(&mut self, why: String) {
        if let Some(t) = self.talking.as_mut() {
            let nothing = t.pcm.is_empty() && !t.streamed;
            t.failed = Some(why.clone());
            if !nothing {
                return; // what was said before it failed still counts
            }
            self.talking = None;
        }
        if self.live {
            self.live = false;
            self.end_live(&why);
        }
        self.notice(&Notice::new(Kind::Error, "The microphone does not work", why, "voice"));
    }

    // ------------------------------------------------------------ hands-free

    fn set_live(&mut self, on: bool) {
        if on == self.live {
            return;
        }
        self.live = on;
        if !on {
            return self.end_live("");
        }
        if let Some(to) = disclosure::recipient(&self.s.live_provider, &|_| None) {
            self.add_recipient(to);
        }
        if !self.consented() {
            self.tell("live", json!({ "on": false, "detail": "", "error": "" }));
            return self.ask_consent();
        }
        self.tell("live", json!({ "on": true, "detail": "Starting", "error": "" }));
        if self.link == Link::Up {
            self.start_live();
        } else {
            self.wanted = true;
            self.connect();
        }
    }

    fn start_live(&mut self) {
        let (provider, speak, nameless) = (self.s.live_provider.clone(), self.s.speak, self.s.live_nameless);
        if self.begin() && self.with_client(|c| c.start_live(&provider, speak, nameless)).is_some() {
            self.live_on = true;
            self.live_open = true;
            self.live_missed = None;
            self.h.ear().stream();
        }
    }

    fn end_live(&mut self, why: &str) {
        self.h.ear().close();
        if std::mem::take(&mut self.live_on) {
            self.with_client(|c| c.stop_live());
        }
        self.h.play(&[]);
        self.tell("level", json!({ "v": 0 }));
        self.tell("live", json!({ "on": false, "detail": "", "error": why }));
    }

    // ------------------------------------------------------------ the brain

    fn pump(&mut self) {
        let mut wait = if self.busy() {
            Duration::from_millis(12)
        } else {
            Duration::ZERO
        };
        // At most so many, so a flood never keeps the app waiting.
        for _ in 0..100 {
            let Some(c) = self.client.as_mut() else { break };
            let event = match c.pump(wait) {
                Ok(e) => e,
                Err(e) => return self.lost(&e),
            };
            wait = Duration::ZERO;
            self.drain();
            match event {
                Some(e) => self.brain_event(e),
                None => break,
            }
        }
        match self.client.as_mut() {
            Some(c) => {
                if let Err(e) = c.poll_user() {
                    return self.lost(&e);
                }
                let stopped = c.stopped();
                self.drain();
                if stopped && !self.halted {
                    self.stopped(); // Esc twice
                }
            }
            None => {
                (self.monitor.borrow_mut())(); // nothing to stop: only empty it
            }
        }
        if std::mem::take(&mut *self.escapes.borrow_mut()) > 0 {
            self.escape();
        }
    }

    /// One Esc: quiet, and the drawings go away. (Twice stops everything.)
    fn escape(&mut self) {
        self.h.play(&[]);
        self.tell("key", json!({ "name": "escape" }));
        let ids = self.board.ids();
        let cleared = self.board.clear();
        if !cleared.is_empty() {
            for out in cleared {
                self.tell("draw", out);
            }
            self.with_client(|c| c.draw_event("cleared", &ids, true));
        }
    }

    fn drain(&mut self) {
        let Some(c) = self.client.as_mut() else { return };
        for h in c.take_happened() {
            self.happened(h);
        }
    }

    fn brain_event(&mut self, e: BrainEvent) {
        match e {
            BrainEvent::Label(l) => {
                self.label = l.label;
                let stopped = self.label == "Paused";
                if stopped || matches!(self.label.as_str(), "Listening" | "Idle") {
                    // The task ended, and with it what it asked.
                    self.label.clear();
                    self.shots.clear();
                    self.questions.clear();
                    self.end_question(false);
                    self.tell("home", json!({}));
                    if stopped && !self.halted {
                        self.flash("idle", "Stopped"); // "stop", said or typed
                    }
                }
            }
            BrainEvent::Say(s) => {
                let text = s.text.trim().to_string();
                if !text.is_empty() {
                    self.tell("say", json!({ "text": text }));
                    self.tell("answer", json!({ "text": text, "problem": false }));
                }
            }
            BrainEvent::Error(e) => self.brain_error(&e),
            BrainEvent::TaskUpdated(t) => self.task(&t),
            BrainEvent::LiveState(l) => {
                if l.on {
                    // Only hands-free on this computer says whether it needs its name.
                    self.live_open = l.open.unwrap_or(true);
                    let detail = match l.open {
                        Some(true) => "Listening. Just say what you want.".into(),
                        Some(false) => "Say “Freefall” first, then what you want.".into(),
                        None => l.provider.filter(|p| p != "local").unwrap_or_default(),
                    };
                    self.tell("live", json!({ "on": true, "detail": detail, "error": "" }));
                } else if self.live {
                    self.live = false;
                    self.live_on = false;
                    let why = l.error.unwrap_or_default();
                    self.end_live(&why);
                    if !why.is_empty() {
                        self.notice(&Notice::new(Kind::Error, "Hands-free stopped", why, "voice"));
                    }
                }
            }
            BrainEvent::LiveTranscript(t) => {
                let last = t.is_final.unwrap_or(false);
                if t.ignored.unwrap_or(false) {
                    let said = t.text.trim().trim_end_matches(['.', '!', '?']).to_string();
                    self.live_missed = Some((said, Instant::now()));
                    let line = json!({ "role": t.role, "text": t.text, "final": true, "ignored": true });
                    return self.tell("transcript", line);
                }
                self.live_missed = None;
                if last && t.role == "user" {
                    self.shots.push_back(Instant::now());
                }
                self.tell("transcript", json!({ "role": t.role, "text": t.text, "final": last }));
            }
            _ => {}
        }
    }

    fn brain_error(&mut self, e: &ErrorEvent) {
        let local = disclosure::recipient(&self.provider, &|_| None).is_none();
        let n = words::brain_error(&e.code, &e.message, local);
        self.notice(&n);
        if n.full != n.short {
            self.tell("answer", json!({ "text": n.full, "problem": true }));
        }
        // Nothing follows an error about the request itself.
        if self.active.is_none() {
            self.label.clear();
            self.rehearsed = Some(Instant::now());
        }
    }

    fn task(&mut self, t: &TaskUpdated) {
        let id = t.id();
        let over = matches!(t.state.as_str(), "done" | "stopped");
        if !over {
            let origin = t.origin.clone().unwrap_or_else(|| "user".into());
            let started = !self.tasks.contains_key(&id);
            self.tasks.entry(id.clone()).or_insert_with(|| Running {
                title: t.title.clone(),
                started: Instant::now(),
                at: store::now(),
                origin: origin.clone(),
                last: String::new(),
                failed: false,
            });
            if t.state == "active" {
                self.active = Some(id.clone());
            }
            self.tell_task(&id, &t.state, t.last_note().unwrap_or_default());
            let user = origin == "user" && !self.replaying && t.state == "active";
            if started && user && self.s.memory && self.remembered.insert(id) {
                let _ = self.memory.record(&t.title, store::now());
                self.send_memory();
            }
        } else if self.tasks.contains_key(&id) {
            self.end_task(&id, t.state == "done", t.last_note().unwrap_or_default());
        }
    }

    fn tell_task(&mut self, id: &str, state: &str, note: &str) {
        let Some(r) = self.tasks.get(id) else { return };
        let line = json!({
            "id": id, "title": r.title, "state": state, "origin": r.origin, "note": note,
            "started": r.at, "ms": r.started.elapsed().as_millis() as u64,
        });
        self.tell("task", line);
    }

    fn end_task(&mut self, id: &str, ok: bool, note: &str) {
        let Some(r) = self.tasks.get(id) else { return };
        self.rehearsed = Some(Instant::now());
        // Instant commands note the line they ran; their last step says it better.
        let note = match note.strip_prefix("instant: ") {
            Some(_) => r.last.clone(),
            None if note.is_empty() || note == "done" => r.last.clone(),
            None => note.to_string(),
        };
        let record = Record {
            title: r.title.clone(),
            at: r.at,
            ms: r.started.elapsed().as_millis() as u64,
            ok,
            origin: r.origin.clone(),
            note: words::fit(&note, 300),
            mode: if self.replaying {
                "dry-run"
            } else {
                self.s.mode.as_str()
            }
            .into(),
        };
        self.tell_task(id, if ok { "done" } else { "stopped" }, &note);
        self.tasks.remove(id);
        let _ = self.history.add(record);
        if self.active.as_deref() == Some(id) {
            self.active = None;
            self.label.clear();
        }
        self.list("history");
        if ok {
            let text = if note.is_empty() { "Done".into() } else { note };
            self.flash("done", &text);
        }
    }

    fn send_memory(&mut self) {
        let text = if self.s.memory {
            self.memory.context()
        } else {
            String::new()
        };
        if self.consented() {
            self.with_client(|c| c.send_memory(&text));
        }
    }

    // ------------------------------------------------------------ what the session did

    fn happened(&mut self, h: Happened) {
        match h {
            Happened::Started { cmd_id, line } => {
                if let Some(text) = words::step(&line, false, None) {
                    self.step(&cmd_id, &text, "active");
                }
                self.label = "Working".into();
            }
            Happened::Ran { line, result, at } => self.ran(&line, &result, at),
            Happened::Preview { at, .. } => self.fly(at, "", "preview"),
            Happened::Withdrawn { .. } => self.tell("home", json!({})),
            Happened::Point { at, label } => self.fly(at, &label, "point"),
            Happened::Draw(d) => self.draw(d),
            Happened::Confirm(r) => {
                self.questions.push_back(r);
                self.next_question();
            }
            Happened::Working(app) => {
                let pinned = self.pin.is_some() && app.as_ref().map(|a| a.binding) == self.pin;
                self.tell_front(app, pinned);
            }
            Happened::Timer { seconds, label } => {
                self.timers.push(Timer {
                    until: Instant::now() + Duration::from_secs(seconds as u64),
                    seconds,
                    label,
                });
            }
            Happened::TimerCancelled => self.timers.clear(),
            Happened::FramesHeld(Some(why)) => {
                let full = format!(
                    "{} Freefall sends no picture of the screen while a password could show.",
                    sentence(&why)
                );
                self.notice(&Notice::new(Kind::Warn, "Screen hidden: a password", full, "privacy"));
            }
            Happened::FramesHeld(None) => {}
            Happened::Voice(pcm) => {
                if self.s.speak && !self.deaf() {
                    self.h.play(&pcm);
                }
            }
        }
    }

    fn step(&mut self, id: &str, text: &str, state: &str) {
        let Some(task) = self.active.clone() else { return };
        if let Some(r) = self.tasks.get_mut(&task) {
            r.last = text.to_string();
            r.failed = state == "failed";
        }
        self.tell(
            "step",
            json!({ "task": task, "id": id, "text": text, "state": state, "ms": 0 }),
        );
    }

    fn ran(&mut self, line: &str, result: &CommandResult, at: Option<[f64; 2]>) {
        if result.ok {
            if let Some(text) = words::step(line, true, result.observed.as_ref()) {
                self.step(&result.cmd_id, &text, "done");
            }
            if let Some(at) = at {
                let label = words::step(line, true, result.observed.as_ref()).unwrap_or_default();
                self.fly(at, &label, "act");
            }
        } else if let Some(doing) = words::step(line, false, None) {
            let why = words::refusal(result.error.as_deref().unwrap_or_default());
            self.step(&result.cmd_id, &format!("{doing}: {why}"), "failed");
        }
        // Only what acts can change the screen.
        if result.ok && lines::parse(line).is_ok_and(|l| l.posts_input()) {
            let now = Instant::now();
            self.shots = SHOTS_MS.iter().map(|ms| now + Duration::from_millis(*ms)).collect();
        }
    }

    fn fly(&mut self, [x, y]: [f64; 2], label: &str, why: &str) {
        self.tell("fly", json!({ "x": x, "y": y, "label": label, "why": why }));
    }

    fn draw(&mut self, d: Drawing) {
        let on = match (&d, self.client.as_mut()) {
            (Drawing::Add(s), Some(c)) if s.kind != "answer" || s.placed => {
                c.target().and_then(|t| Some((t, c.window_rect(t)?)))
            }
            _ => None,
        };
        if let Drawing::Add(s) = &d
            && s.kind == "answer"
            && let Some(text) = s.text.clone().filter(|_| !s.placed)
        {
            // The app has its own place for an answer, and reads it aloud. One
            // the model is still writing ends in " …" (server/texts.py).
            let line = match text.strip_suffix(" …") {
                Some(so_far) => json!({ "text": so_far, "problem": false, "partial": true }),
                // "Read this to me": server/texts.py gives that card this name.
                None if s.id.as_deref() == Some("aloud") => json!({ "text": text, "problem": false, "aloud": true }),
                None => json!({ "text": text, "problem": false }),
            };
            return self.tell("answer", line);
        }
        for out in self.board.draw(d, on, Instant::now()) {
            self.tell("draw", out);
        }
    }

    fn draw_event(&mut self, kind: &str, ids: Option<&Value>) {
        let ids = ids.and_then(Value::as_array).cloned().unwrap_or_default();
        let number = |v: &Value| v.as_u64().or_else(|| v.as_str()?.parse().ok());
        let keys: Vec<u64> = ids.iter().filter_map(number).collect();
        let mut names = match kind {
            "cleared" => {
                let names = self.board.ids();
                self.board.clear();
                names
            }
            "dismissed" => self.board.dismissed(&keys),
            "paused" | "resumed" => Vec::new(),
            _ => return,
        };
        names.extend(
            strings(Some(&Value::Array(ids)))
                .into_iter()
                .filter(|s| s.parse::<u64>().is_err()),
        );
        names.truncate(32);
        self.with_client(|c| c.draw_event(kind, &names, true));
    }

    // ------------------------------------------------------------ questions

    fn next_question(&mut self) {
        if self.question.is_some() {
            return;
        }
        let Some(r) = self.questions.pop_front() else { return };
        let now = Instant::now();
        let wait = self
            .s
            .countdown
            .min(Duration::from_secs_f64(r.countdown_s.clamp(1.0, 600.0)));
        self.question = Some(Question {
            id: r.confirm_id.clone(),
            shown: now,
            until: now + wait,
        });
        let app = self.client.as_ref().and_then(|c| c.working()).map(|w| w.name.clone());
        self.tell(
            "confirm",
            json!({
                "id": r.confirm_id, "text": r.summary, "seconds": wait.as_secs_f64(),
                "detail": app.map(|a| format!("In {a}")).unwrap_or_default(),
            }),
        );
    }

    /// The user's answer. A no always counts; a yes only once they could
    /// have read the question.
    fn answer(&mut self, id: &str, yes: bool) {
        match &self.question {
            Some(q) if q.id == id && !(yes && q.shown.elapsed() < THINK_FIRST) => self.end_question(yes),
            _ => {}
        }
    }

    fn end_question(&mut self, yes: bool) {
        let Some(q) = self.question.take() else { return };
        self.with_client(|c| {
            if yes {
                c.asked_now();
            }
            c.reply_confirm(&q.id, yes)
        });
        self.tell("confirm_end", json!({ "id": q.id, "approved": yes }));
        self.next_question();
    }

    // ------------------------------------------------------------ what is due

    fn due(&mut self, now: Instant) {
        if self.question.as_ref().is_some_and(|q| now >= q.until) {
            self.end_question(false); // no answer is a no
        }
        if self.retry.at.is_some_and(|t| now >= t) {
            self.retry.at = None;
            self.connect();
        }
        let over = self.rehearsed.is_some_and(|at| now.duration_since(at) >= REHEARSED);
        if self.rehearsal && over && self.waiting.is_empty() && self.active.is_none() && self.question.is_none() {
            self.reopen(false); // the user's own mode is back before they ask again
        }
        while let Some(i) = self.timers.iter().position(|t| now >= t.until) {
            let t = self.timers.remove(i);
            self.tell("timer", json!({ "label": t.label, "seconds": t.seconds }));
        }
        self.look(now);
        if now < self.next_look {
            return;
        }
        self.next_look = now + Duration::from_millis(if self.board.is_empty() { 700 } else { 150 });
        if !self.board.is_empty() {
            self.follow_drawings(now);
        } else if self.active.is_none() && self.talking.is_none() && self.configured {
            self.look_front();
        }
    }

    /// Frames: when a line ran, and now and then while a task runs.
    fn look(&mut self, now: Instant) {
        if self.client.is_none() || !self.consented() {
            return;
        }
        let mut due = false;
        while self.shots.front().is_some_and(|t| now >= *t) {
            self.shots.pop_front();
            due = true;
        }
        due |= self.active.is_some() && now.duration_since(self.last_shot) >= HEARTBEAT;
        if due {
            self.with_client(|c| {
                c.capture(true)?;
                c.say_state()
            });
            self.last_shot = Instant::now();
            self.drain();
            self.say_blind();
        }
    }

    fn follow_drawings(&mut self, now: Instant) {
        let Some(c) = self.client.as_mut() else { return };
        let (moves, ids) = self.board.follow(now, |t| c.window_rect(t));
        for m in moves {
            self.tell("draw", m);
        }
        if !ids.is_empty() {
            self.with_client(|c| c.draw_event("moved", &ids, false));
        }
    }

    // ------------------------------------------------------------ the app worked in

    /// The app Freefall would work in if the user asked now.
    fn look_front(&mut self) {
        if let Some(pin) = self.pin {
            if self.front != Some((pin, true)) {
                self.pin_app(Some(pin));
            }
            let open = self.h.desktop().apps().iter().any(|a| a.binding == pin);
            if open {
                return;
            }
            self.pin_app(None); // the pinned app closed
        }
        let front = self.h.desktop().front();
        self.tell_front(front, false);
    }

    fn tell_front(&mut self, app: Option<AppRef>, pinned: bool) {
        let now = app.as_ref().map(|a| (a.binding, pinned));
        if now == self.front {
            return;
        }
        self.front = now;
        let line = match app {
            Some(a) => json!({
                "app": a.name, "exe": a.exe, "pid": a.binding.pid, "started": a.binding.start_time, "pinned": pinned,
            }),
            None => json!({ "app": "", "exe": "", "pid": 0, "started": 0, "pinned": false }),
        };
        self.tell("front", line);
    }

    fn target(&mut self, v: &Value) {
        let pid = v.get("pid").and_then(Value::as_u64).unwrap_or(0) as u32;
        let started = v.get("started").and_then(Value::as_f64).unwrap_or(0.0);
        // A number this large may lose its last digits on the way through the
        // app: close enough is the same process.
        let found = self
            .h
            .desktop()
            .apps()
            .into_iter()
            .find(|a| a.binding.pid == pid && (a.binding.start_time as f64 - started).abs() < 10_000.0);
        self.pin_app(found.map(|a| a.binding));
    }

    fn pin_app(&mut self, pin: Option<TargetBinding>) {
        let app = pin.and_then(|p| self.h.desktop().apps().into_iter().find(|a| a.binding == p));
        self.pin = app.as_ref().map(|a| a.binding);
        if let Some(c) = self.client.as_mut() {
            c.work_in(app.clone(), app.is_some());
            if app.is_none() {
                c.follow_front();
            }
            c.take_happened().into_iter().for_each(drop);
        }
        match app {
            Some(a) => self.tell_front(Some(a), true),
            None => {
                let front = self.h.desktop().front();
                self.tell_front(front, false);
            }
        }
    }

    // ------------------------------------------------------------ lists

    fn list(&mut self, what: &str) {
        let items: Vec<Value> = match what {
            "apps" => {
                let apps = self.h.desktop().apps();
                apps.iter()
                    .map(|a| {
                        json!({ "app": a.name, "exe": a.exe, "pid": a.binding.pid,
                                "started": a.binding.start_time, "title": a.title })
                    })
                    .collect()
            }
            "mics" => return self.h.ear().devices(),
            "models" => return self.h.services().list_models(),
            "speech" => return self.h.services().list_speech(),
            "notes" => return self.h.services().list_notes(),
            "memory" => {
                let item =
                    |kind: &'static str| move |e: &store::Entry| json!({ "kind": kind, "text": e.text, "at": e.at });
                let preferences = self.memory.preferences().iter().map(item("preference"));
                preferences
                    .chain(self.memory.tasks().iter().map(item("task")))
                    .collect()
            }
            "history" => self
                .history
                .records()
                .iter()
                .map(|r| {
                    json!({ "title": r.title, "at": r.at, "ms": r.ms, "ok": r.ok, "origin": r.origin,
                            "note": r.note, "mode": r.mode })
                })
                .collect(),
            _ => return,
        };
        self.tell("list", json!({ "what": what, "items": items }));
    }

    fn clear(&mut self, what: &str) {
        let cleared = match what {
            "memory" => self.memory.clear(),
            "history" => self.history.clear(),
            _ => return,
        };
        if let Err(e) = cleared {
            self.notice(&Notice::new(Kind::Error, "Could not clear it", e, ""));
        }
        if what == "memory" {
            self.send_memory();
        }
        self.list(what);
    }
}

fn is_ollama(spec: &str) -> bool {
    spec.starts_with("ollama:")
}

fn strings(v: Option<&Value>) -> Vec<String> {
    v.and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(str::to_string)
        .collect()
}

fn with(mut v: Value, key: &str, value: Value) -> Value {
    v[key] = value;
    v
}

/// A reason as the start of a longer message: a capital first and a full stop.
fn sentence(why: &str) -> String {
    let why = why.trim();
    let mut c = why.chars();
    let Some(first) = c.next() else { return String::new() };
    let mut out: String = first.to_uppercase().collect();
    out.push_str(c.as_str());
    if !out.ends_with(['.', '!', '?']) {
        out.push('.');
    }
    out
}

fn is_practice(r: &Request) -> bool {
    matches!(r, Request::Text { replay: true, .. })
}

fn progress_line(p: &Progress) -> Value {
    let (state, error) = match &p.end {
        None => ("running", String::new()),
        Some(Ok(())) => ("done", String::new()),
        // The user stopped it, or asked for another one: not an error.
        Some(Err(e)) if e == services::CANCELLED => ("cancelled", String::new()),
        Some(Err(e)) => ("error", e.clone()),
    };
    json!({ "state": state, "progress": p.done.clamp(0.0, 1.0), "error": error })
}

fn speech_state(s: SpeechState) -> &'static str {
    match s {
        SpeechState::Missing => "missing",
        SpeechState::Installing => "installing",
        SpeechState::Ready => "ready",
        SpeechState::Error => "error",
    }
}

/// What Insert types: one line, so it never presses Enter (which sends in
/// chat apps), without control and invisible formatting characters.
fn for_insert(text: &str) -> Option<String> {
    let visible = |c: &char| {
        !c.is_control()
            && !matches!(*c as u32, 0xAD | 0x61C | 0x180E | 0x200B..=0x200F | 0x202A..=0x202E | 0x2060..=0x206F | 0xFEFF)
    };
    let words: Vec<String> = text
        .split_whitespace()
        .map(|w| w.chars().filter(visible).collect::<String>())
        .filter(|w| !w.is_empty())
        .collect();
    let line: String = words.join(" ").chars().take(MAX_INSERT).collect();
    (!line.is_empty()).then_some(line)
}
