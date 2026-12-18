//! A session of an app client (`ClientConfig::follow`): no bound target, so
//! it works in the app the user is in, then in the one it opens or clicks.
//! Scripted brain, fake OS.

use std::time::{Duration, Instant};

use freefall_client_core::backend::{AppRef, AxAction, Focus, OpenKind, Opened, Show};
use freefall_client_core::fakes::{self, FakeApp, FakeHandles, app};
use freefall_client_core::lines::{SystemAction, WindowMove};
use freefall_client_core::media;
use freefall_client_core::overlay::Drawing;
use freefall_client_core::privacy::{AxNode, TargetBinding};
use freefall_client_core::protocol::*;
use freefall_client_core::safety::ConfirmPolicy;
use freefall_client_core::session::Happened;
use freefall_client_core::transport::{Incoming, MemTransport, Transport, mem_pair};
use freefall_client_core::{Client, ClientConfig};
use serde_json::{Value, json};

const T: Duration = Duration::from_millis(200);

struct Brain(MemTransport);

impl Brain {
    fn say(&mut self, kind: &str, data: Value) {
        let env = json!({"type": kind, "id": "evt_b", "session": "s_1", "ts": 1.0, "data": data});
        self.0.send_text(env.to_string()).unwrap();
    }
    fn next(&mut self) -> Option<(String, Value)> {
        Some(match self.0.recv(Duration::from_millis(30)).unwrap()? {
            Incoming::Text(t) => {
                let v: Value = serde_json::from_str(&t).unwrap();
                (v["type"].as_str().unwrap().to_string(), v["data"].clone())
            }
            Incoming::Binary(b) => {
                let (kind, _, seq, data) = media::decode(&b).unwrap();
                (
                    "media".into(),
                    json!({"kind": kind as u8, "seq": seq, "bytes": data.len()}),
                )
            }
            Incoming::Closed => panic!("closed"),
        })
    }
    /// The next event of this kind, skipping others.
    fn find(&mut self, kind: &str) -> Value {
        while let Some((k, d)) = self.next() {
            if k == kind {
                return d;
            }
        }
        panic!("no {kind}");
    }
    fn all(&mut self) -> Vec<(String, Value)> {
        std::iter::from_fn(|| self.next()).collect()
    }
}

struct Run {
    c: Client<MemTransport>,
    brain: Brain,
    h: FakeHandles,
    x: FakeApp,
    create: Value,
}

fn run(mode: Mode, apps: &[AppRef], set: impl FnOnce(&mut ClientConfig)) -> Run {
    let (client_end, brain_end) = mem_pair();
    let (backends, h, x) = fakes::app_backends(apps);
    let mut cfg = ClientConfig::new("freefall-windows/0.1");
    cfg.mode = mode;
    cfg.follow = true;
    cfg.observe = true;
    cfg.draw = true;
    cfg.draw_visible = true;
    cfg.confirm = ConfirmPolicy::Ask;
    cfg.drive_consent = mode == Mode::Drive;
    set(&mut cfg);
    let mut brain = Brain(brain_end);
    brain.say("session.created", json!({"session": "s_1", "brain": "freefall/0.2"}));
    let mut c = Client::new(cfg, client_end, backends);
    c.start(Duration::from_secs(1)).unwrap();
    let create = brain.find("session.create");
    c.follow_front();
    assert!(c.capture_once().unwrap());
    Run { c, brain, h, x, create }
}

impl Run {
    /// Send lines and pump until their results are there.
    fn lines(&mut self, cmds: Value) -> Vec<Value> {
        self.brain.say("computer.commands", json!({ "cmds": cmds }));
        let start = Instant::now();
        loop {
            self.c.pump(Duration::from_millis(5)).unwrap();
            for (kind, data) in self.brain.all() {
                if kind == "computer.command.results" {
                    return data["results"].as_array().unwrap().clone();
                }
            }
            assert!(start.elapsed() < Duration::from_secs(5), "no result");
        }
    }
    fn line(&mut self, line: &str) -> Value {
        let seq = self.h.grabs.borrow().to_owned();
        self.lines(json!([{"cmd_id": "c", "line": line, "frame_seq": seq}]))
            .remove(0)
    }
    fn working(&self) -> Option<&str> {
        self.c.working().map(|w| w.name.as_str())
    }
}

fn button(title: &str, of: TargetBinding) -> AxNode {
    AxNode {
        role: "button".into(),
        title: Some(title.into()),
        enabled: true,
        owner: Some(of),
        rect: [600, 300, 80, 30],
        ..Default::default()
    }
}

fn field(title: &str, of: TargetBinding) -> AxNode {
    AxNode {
        role: "field".into(),
        rect: [300, 300, 200, 30],
        ..button(title, of)
    }
}

#[test]
fn the_session_says_what_the_client_can_do() {
    let r = run(Mode::Background, &[app("Notepad", 1)], |_| {});
    assert_eq!(
        r.create["capabilities"],
        json!([
            "ax.query",
            "ax.elements",
            "ax.follow",
            "open",
            "system",
            "text.read",
            "draw",
            "draw.visible"
        ])
    );
    assert_eq!(
        (r.create["capture"].clone(), r.create.get("target_app")),
        (json!("screen"), None)
    );
    assert_eq!(r.create["platform"], json!("windows"));
}

#[test]
fn elements_come_from_the_app_in_front_and_name_it() {
    let notepad = app("Notepad", 1);
    let mut r = run(Mode::Background, std::slice::from_ref(&notepad), |_| {});
    let table = r.brain.find("ax.elements");
    assert_eq!(
        (table["app"].clone(), table["table"].clone()),
        (json!("Notepad"), json!("t1"))
    );
    assert_eq!(r.h.ax_reads.borrow().as_slice(), [notepad.binding]);
    assert!(
        r.h.plans.borrow()[0].keep.is_none(),
        "the whole screen while it is in front"
    );

    // Another app in front: at the next request it is the one worked in.
    let word = app("Word", 2);
    r.x.desktop.apps.borrow_mut().insert(0, word.clone());
    r.h.alive.borrow_mut().insert(2, 20);
    r.c.follow_front();
    assert!(r.c.capture_once().unwrap());
    let table = r.brain.find("ax.elements");
    assert_eq!(
        (table["app"].clone(), table["table"].clone()),
        (json!("Word"), json!("t2"))
    );
    assert_eq!(table.get("unchanged"), None, "the same rows of another app are news");
}

#[test]
fn background_works_in_the_app_it_opened_while_the_users_stays_in_front() {
    let (mine, notepad) = (app("Word", 1), app("Notepad", 2));
    let mut r = run(Mode::Background, &[mine.clone(), notepad.clone()], |_| {});
    r.x.launcher.knows.lock().unwrap().insert(
        "Notepad".into(),
        Opened {
            kind: OpenKind::App,
            app: Some("Notepad".into()),
            target: Some(notepad.binding),
        },
    );
    let res = r.line(r#"open "Notepad""#);
    assert_eq!(
        res["observed"],
        json!({"via": "open", "open": "app", "opened_app": "Notepad"})
    );
    assert_eq!(
        r.x.launcher.opened.lock().unwrap().as_slice(),
        [("Notepad".to_string(), Show::Behind)]
    );
    assert_eq!(r.working(), Some("Notepad"));
    // The next frame shows only Notepad, which is behind Word.
    assert!(r.c.capture_once().unwrap());
    let plan = r.h.plans.borrow().last().unwrap().clone();
    assert_eq!(
        (plan.of, plan.region),
        (Some(notepad.binding), [92.0, 92.0, 816.0, 516.0])
    );
    assert_eq!(r.line(r#"type "hello""#)["ok"], json!(true));
    assert!(r.h.posted.borrow().iter().all(|(m, _)| *m == Mode::Background));
    // A click on that frame is for Notepad, whatever covers the point.
    assert_eq!(r.line("click 10 10")["ok"], json!(true));
    assert_eq!(r.working(), Some("Notepad"));
}

#[test]
fn opening_never_blocks_a_stop() {
    let mut r = run(Mode::Background, &[app("Word", 1)], |_| {});
    let mut slow = r.x.launcher.clone();
    slow.takes = Duration::from_secs(30);
    // The session's own opener is fast; one that hangs is what we need here.
    let (client_end, brain_end) = mem_pair();
    let (mut b, _, _) = fakes::app_backends(&[app("Word", 1)]);
    slow.knows.lock().unwrap().insert(
        "Slow".into(),
        Opened {
            kind: OpenKind::App,
            app: None,
            target: None,
        },
    );
    b.extras.launcher = Some(freefall_client_core::opener::Opener::new(move || Ok(Box::new(slow))));
    r.c = Client::new(r.c.cfg.clone(), client_end, b);
    r.brain = Brain(brain_end);
    r.brain.say(
        "computer.commands",
        json!({"cmds": [{"cmd_id": "c1", "line": "open \"Slow\""}]}),
    );
    let start = Instant::now();
    for _ in 0..4 {
        r.c.pump(Duration::from_millis(100)).unwrap();
    }
    assert!(r.c.busy());
    r.c.stop().unwrap();
    assert!(start.elapsed() < Duration::from_secs(2));
    let nack = r.brain.find("computer.input.nack");
    assert_eq!(
        (nack["scope"].clone(), nack["cmd_ids"].clone()),
        (json!("escape"), json!(["c1"]))
    );
    assert!(!r.c.busy() && !r.c.capture_once().unwrap());
    r.c.reset();
    assert!(r.c.capture_once().unwrap(), "the next request starts again");
}

#[test]
fn a_click_moves_the_work_to_the_app_under_it_unless_one_is_pinned() {
    let (word, paint) = (app("Word", 1), app("Paint", 2));
    let mut r = run(Mode::Background, &[word.clone(), paint.clone()], |_| {});
    *r.x.desktop.under.borrow_mut() = Some(paint.clone());
    assert_eq!(r.line("click 10 10")["ok"], json!(true));
    assert_eq!(r.working(), Some("Paint"));
    r.c.work_in(Some(word), true);
    assert_eq!(r.line("click 10 10")["error"], json!("off_target_window"));
    assert_eq!(r.working(), Some("Word"));
    r.c.follow_front();
    assert_eq!(r.working(), Some("Word"), "pinned until the user unpins it");
}

#[test]
fn a_closed_app_is_named_and_let_go() {
    let word = app("Word", 1);
    let mut r = run(Mode::Background, &[word], |_| {});
    r.h.alive.borrow_mut().clear();
    assert_eq!(r.line("press ctrl+s")["error"], json!("no_target_app: Word was closed"));
    assert_eq!(r.working(), None);
    assert_eq!(r.line("press ctrl+s")["error"], json!("no_target_app"));
}

#[test]
fn elements_of_the_app_in_front_may_take_the_focus() {
    let (word, paint) = (app("Word", 1), app("Paint", 2));
    let mut r = run(Mode::Background, &[word.clone(), paint.clone()], |_| {});
    r.h.tree.borrow_mut().push(field("Name", word.binding));
    assert!(r.c.capture_once().unwrap());
    let seq = *r.h.grabs.borrow();
    let press = |r: &mut Run| {
        r.lines(json!([{"cmd_id": "c", "line": "press #1", "frame_seq": seq, "element": {"table": "t2", "n": 1}}]))
            .remove(0)
    };
    assert_eq!(press(&mut r)["observed"]["via"], json!("ax-press"));
    // Behind another window it would pull Word to the front: refused.
    r.x.desktop.apps.borrow_mut().reverse();
    let error = press(&mut r)["error"].as_str().unwrap().to_string();
    assert!(error.starts_with("background_focus"), "{error}");
}

#[test]
fn an_element_without_a_press_action_is_clicked_at_its_centre() {
    let word = app("Word", 1);
    let mut r = run(Mode::Background, std::slice::from_ref(&word), |_| {});
    r.h.tree.borrow_mut().push(button("Odd", word.binding));
    assert!(r.c.capture_once().unwrap());
    let mut send = |ax_only: Value| {
        r.h.seen.borrow_mut().refuse = Some("bad_command: element has no press action".into());
        r.lines(json!([{"cmd_id": "c", "line": "press #1", "element": {"table": "t2", "n": 1}, "ax_only": ax_only}]))
            .remove(0)
    };
    assert_eq!(send(json!(true))["error"], json!("ax_focus_failed"));
    assert_eq!(send(Value::Null)["observed"]["via"], json!("pid-events"));
    let posted = r.h.posted.borrow();
    assert_eq!(posted[0].1.to_string(), "mouse_move 640.5 315.5");
    assert!(r.h.acted.borrow().is_empty());
}

#[test]
fn questions_wait_for_the_user_and_a_stop_is_a_no() {
    let mut r = run(Mode::Background, &[app("Word", 1)], |_| {});
    let ask = json!({"confirm_id": "k1", "cmd_id": "c", "summary": "press return (send)", "countdown_s": 60});
    r.brain.say("confirm.request", ask.clone());
    r.c.pump(T).unwrap();
    assert!(r.c.busy());
    assert!(
        r.c.take_happened()
            .iter()
            .any(|h| matches!(h, Happened::Confirm(q) if q.confirm_id == "k1"))
    );
    assert!(!r.c.reply_confirm("other", true).unwrap());
    assert!(r.c.reply_confirm("k1", true).unwrap());
    assert_eq!(
        r.brain.find("confirm.reply"),
        json!({"confirm_id": "k1", "approved": true})
    );
    assert!(!r.c.reply_confirm("k1", false).unwrap(), "answered once");
    r.brain.say("confirm.request", ask);
    r.c.pump(T).unwrap();
    r.c.stop().unwrap();
    assert_eq!(
        r.brain.find("confirm.reply"),
        json!({"confirm_id": "k1", "approved": false})
    );
}

#[test]
fn what_ends_the_session_needs_the_users_yes() {
    let mut r = run(Mode::Background, &[app("Word", 1)], |c| c.confirmations = Some(false));
    let refused = r.line("system restart");
    assert_eq!(refused["error"], json!("bad_command: this needs the user's yes first"));
    // Confirmations are off: closing a window runs, restarting still asks.
    assert_eq!(
        r.line("system window close")["observed"],
        json!({"via": "system", "text": "Done"})
    );
    r.brain.say(
        "confirm.request",
        json!({"confirm_id": "k", "cmd_id": "c", "summary": "restart", "countdown_s": 60}),
    );
    r.c.pump(T).unwrap();
    r.c.reply_confirm("k", true).unwrap();
    assert_eq!(r.line("system restart")["ok"], json!(true));
    let ran = r.x.system.ran.borrow();
    let word = app("Word", 1).binding;
    assert_eq!(
        ran.as_slice(),
        [
            (SystemAction::Window(WindowMove::Close), Some(word)),
            (SystemAction::Restart, None)
        ]
    );
}

#[test]
fn timers_run_in_the_app_and_dry_runs_run_nothing() {
    let mut r = run(Mode::Background, &[app("Word", 1)], |_| {});
    let set = r.line(r#"system timer 600 "tea""#);
    assert_eq!(set["observed"]["text"], json!("Timer set for 10 minutes"));
    assert!(r.c.take_happened().contains(&Happened::Timer {
        seconds: 600,
        label: "tea".into()
    }));
    let mut r = run(Mode::DryRun, &[app("Word", 1)], |_| {});
    assert_eq!(
        r.line("system shutdown")["observed"],
        json!({"via": "dry-run", "planned": ["system shutdown"]})
    );
    assert_eq!(
        r.line(r#"open "Nope""#)["error"],
        json!("open_not_found: No app or folder named \"Nope\"")
    );
    assert!(r.x.system.ran.borrow().is_empty() && r.x.launcher.opened.lock().unwrap().is_empty());
}

#[test]
fn drawings_and_points_reach_the_app_in_every_mode() {
    let word = app("Word", 1);
    for mode in [Mode::Guide, Mode::DryRun, Mode::Background] {
        let mut r = run(mode, std::slice::from_ref(&word), |_| {});
        r.h.tree.borrow_mut().push(button("Save", word.binding));
        assert!(r.c.capture_once().unwrap());
        assert_eq!(r.line(r#"box 10 10 20 20 "Here""#)["observed"]["via"], json!("overlay"));
        assert_eq!(r.line(r#"point 10 10 "There""#)["observed"]["via"], json!("overlay"));
        let on = r.lines(json!([{"cmd_id": "c", "line": "arrow #1", "element": {"table": "t2", "n": 1}}]));
        assert_eq!(on[0]["observed"]["via"], json!("overlay"), "{}", on[0]);
        let seen = r.c.take_happened();
        assert_eq!(
            seen.iter()
                .filter(|h| matches!(h, Happened::Draw(Drawing::Add(_))))
                .count(),
            2
        );
        assert!(
            seen.iter()
                .any(|h| matches!(h, Happened::Point { label, .. } if label == "There"))
        );
        // Never over a password field.
        r.h.seen.borrow_mut().secure = vec![[0.0, 0.0, 50.0, 50.0]];
        let refused = r.line("box 10 10 20 20")["error"].as_str().unwrap().to_string();
        assert!(refused.starts_with("draw_secure_field"), "{refused}");
        assert!(r.h.posted.borrow().is_empty());
    }
}

#[test]
fn password_fields_are_blacked_out_even_when_they_are_new() {
    let word = app("Word", 1);
    let mut r = run(Mode::Background, std::slice::from_ref(&word), |_| {});
    let secret = [10.0, 20.0, 100.0, 20.0];
    *r.h.grabs.borrow_mut() = 0;
    r.h.seen.borrow_mut().focus = Ok(Some(Focus {
        secure: true,
        rect: secret,
        ..Default::default()
    }));
    assert!(r.c.capture(false).unwrap());
    assert_eq!(r.h.plans.borrow().last().unwrap().hide, [secret]);
    let state = {
        r.c.sync_state().unwrap();
        r.brain.find("client.state")
    };
    assert_eq!(state.get("ax_focus"), None, "a password field is never described");
}

#[test]
fn frames_stop_while_a_password_could_show_to_a_hosted_model() {
    for (hosted, sent) in [(true, false), (false, true)] {
        let mut r = run(Mode::Background, &[app("Word", 1)], |c| c.hosted = hosted);
        r.h.seen.borrow_mut().focus = Err("Windows does not say what has the focus".into());
        assert_eq!(r.c.capture_once().unwrap(), sent, "hosted: {hosted}");
    }
}

#[test]
fn state_says_where_input_goes_and_what_has_the_focus() {
    let (word, paint) = (app("Word", 1), app("Paint", 2));
    let mut r = run(Mode::Background, &[word.clone(), paint.clone()], |_| {});
    let focus = |owner| Focus {
        role: "button".into(),
        title: "Send".into(),
        owner: Some(owner),
        ..Default::default()
    };
    r.h.seen.borrow_mut().focus = Ok(Some(focus(word.binding)));
    r.c.sync_state().unwrap();
    let s = r.brain.find("client.state");
    assert_eq!(s["frontmost_app"], json!("Word"));
    assert_eq!(s["ax_focus"], json!({"role": "button", "title": "Send"}));
    r.c.sync_state().unwrap();
    assert!(r.brain.all().is_empty(), "only news is sent");
    // The focus of another app says nothing about the app worked in.
    r.h.seen.borrow_mut().focus = Ok(Some(focus(paint.binding)));
    r.c.sync_state().unwrap();
    assert_eq!(r.brain.find("client.state").get("ax_focus"), None);
}

#[test]
fn text_is_read_from_the_app_worked_in_only_when_asked() {
    let mut r = run(Mode::Background, &[app("Word", 1)], |_| {});
    let mut ask = |what: &str, max: u32| {
        r.brain
            .say("text.query", json!({"query_id": "q", "what": what, "max": max}));
        r.c.pump(T).unwrap();
        r.brain.find("text.result")
    };
    assert_eq!(
        ask("selection", 100),
        json!({"query_id": "q", "app": "Word", "text": null, "truncated": false})
    );
    r.h.seen.borrow_mut().document = Some("naïve text".into());
    assert_eq!(
        {
            r.brain
                .say("text.query", json!({"query_id": "q", "what": "document", "max": 5}));
            r.c.pump(T).unwrap();
            r.brain.find("text.result")
        },
        json!({"query_id": "q", "app": "Word", "text": "naïve", "truncated": true})
    );
}

#[test]
fn voice_goes_up_and_ends_with_the_pointer() {
    let mut r = run(Mode::Background, &[app("Word", 1)], |_| {});
    *r.x.desktop.pointer.borrow_mut() = [12.0, 34.0];
    r.brain.all();
    r.c.send_audio(&[0; 1920]).unwrap();
    r.c.end_audio().unwrap();
    assert_eq!(r.brain.next().unwrap().1, json!({"kind": 2, "seq": 0, "bytes": 1920}));
    assert_eq!(
        r.brain.next().unwrap(),
        (
            "input.audio.end".to_string(),
            json!({"pointer": {"x": 12.0, "y": 34.0}})
        )
    );
}

#[test]
fn pictures_go_to_the_clipboard_only_when_they_are_pictures() {
    let mut r = run(Mode::Background, &[app("Word", 1)], |_| {});
    let mut copy = |png: &str| {
        r.lines(json!([{"cmd_id": "c", "line": "copy 1 1 20 20", "image": {"png": png}}]))
            .remove(0)
    };
    assert_eq!(
        copy("bm90IGEgcG5n")["error"],
        json!("bad_command: the picture is damaged")
    );
    assert_eq!(copy("iVBORw0KGgo=")["ok"], json!(true));
    assert_eq!(r.x.desktop.copied.borrow().len(), 1);
}

#[test]
fn drive_follows_what_is_in_front() {
    let (word, paint) = (app("Word", 1), app("Paint", 2));
    let mut r = run(Mode::Drive, &[word.clone(), paint.clone()], |_| {});
    r.x.desktop.apps.borrow_mut().reverse();
    assert_eq!(r.line("click 10 10")["observed"]["via"], json!("hid-events"));
    assert_eq!(r.working(), Some("Paint"));
    r.x.launcher.knows.lock().unwrap().insert(
        "Word".into(),
        Opened {
            kind: OpenKind::App,
            app: Some("Word".into()),
            target: Some(word.binding),
        },
    );
    r.line(r#"open "Word""#);
    assert_eq!(
        r.x.launcher.opened.lock().unwrap().as_slice(),
        [("Word".to_string(), Show::Must)]
    );
}

#[test]
fn an_unknown_event_does_not_end_the_session() {
    let mut r = run(Mode::Background, &[app("Word", 1)], |_| {});
    r.brain.say("from.the.future", json!({}));
    assert_eq!(r.c.pump(T).unwrap(), None);
    r.brain.say("say", json!({"text": "hi"}));
    assert!(matches!(r.c.pump(T).unwrap(), Some(BrainEvent::Say(_))));
    let typed = AxAction::Insert("x".into());
    assert_ne!(typed, AxAction::Press);
}
