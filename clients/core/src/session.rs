//! One client session with the brain: send frames and element tables, run the
//! brain's commands through the mode gate, answer confirmations and queries.
//!
//! Defaults are the safe ones: dry-run mode (plan, post nothing), full-screen
//! capture unless the user picks Private mode, confirmations denied by a
//! client without UI, Esc twice stops everything.
//!
//! An app client adds `follow`: without a bound target it works in the app
//! the user was in when they asked, then in the one it opened or clicked. It
//! reads that app's elements, and in Background mode its keys go there while
//! the user keeps the window in front.

use std::collections::{HashSet, VecDeque};
use std::time::{Duration, Instant};

use serde::Serialize;
use serde_json::{Value, json};

use crate::backend::{AppRef, AxAction, Backends, Frame, Show};
use crate::lines::{self, Line, SystemAction};
use crate::media::{self, MediaKind};
use crate::opener::Outcome;
use crate::overlay::{self, Drawing};
use crate::owner;
use crate::plan::{self, Mapping};
use crate::privacy::{self, CaptureScope, FrameGuard, TargetBinding};
use crate::protocol::*;
use crate::safety::{self, ConfirmPolicy, Decision, InputArbiter, UserEvent};
use crate::transport::{Incoming, Transport};

#[derive(Debug, Clone)]
pub struct ClientConfig {
    /// `client` in session.create, e.g. "freefall-windows/0.2".
    pub client_name: String,
    pub mode: Mode,
    pub scope: CaptureScope,
    pub drive_consent: bool,
    pub confirm: ConfirmPolicy,
    /// `platform` in session.create (macos, windows, linux): the brain plans
    /// ctrl shortcuts on Windows and Linux. From the client name by default.
    pub platform: Option<String>,
    /// The token the launcher started the brain with. Set: `start` sends
    /// the owner proof and fails unless the brain proves the same token, so
    /// nothing is captured for a program that only holds the port.
    pub owner_token: Option<String>,
    /// Full screen: work in the app the user is in, then in the one opened or
    /// clicked (needs `Extras::desktop`). Off: only a bound target is acted in.
    pub follow: bool,
    /// Background: an app that is opened comes to the front, unless the user
    /// goes on working elsewhere. Off: it opens behind their window.
    pub raise: bool,
    /// Ask before sensitive steps. None leaves it to the brain's settings.
    pub confirmations: Option<bool>,
    /// The client draws an overlay; `draw_visible`: frames show it.
    pub draw: bool,
    pub draw_visible: bool,
    /// The client can stream the microphone for hands-free.
    pub live: bool,
    /// A hosted service gets the frames: send none while it cannot be told
    /// whether a password shows.
    pub hosted: bool,
    /// Keep what happens for an app to show (`take_happened`).
    pub observe: bool,
    /// false: the user has not agreed yet, so nothing of the screen is read or
    /// sent. Every frame is a plain gray one; a preview of a command that
    /// needs no model works with it.
    pub sees: bool,
}

impl ClientConfig {
    pub fn new(client_name: &str) -> Self {
        ClientConfig {
            client_name: client_name.to_string(),
            mode: Mode::DryRun,
            scope: CaptureScope::FullScreen { display: 1 },
            drive_consent: false,
            confirm: ConfirmPolicy::Deny,
            platform: platform_of(client_name).map(str::to_string),
            owner_token: None,
            follow: false,
            raise: false,
            confirmations: None,
            draw: false,
            draw_visible: false,
            live: false,
            hosted: true,
            observe: false,
            sees: true,
        }
    }
}

/// `start` with an owner token, when the brain did not prove it holds it.
pub const NOT_OURS: &str = "brain not verified: the program at the brain's address did not prove it is the brain \
     this launch started, so nothing was sent. Another program may hold the port; close Freefall and start it again";

/// The brain's close reason when it serves only the app that started it
/// (in the brain's server/__init__.py).
const OWNER_ONLY_REASON: &str = "serves only the app that started it";

/// Said instead of a bare close when another Freefall's brain holds the port.
pub const ANOTHER_FREEFALL: &str = "another Freefall is running, and its brain serves only the Freefall that started it, \
     so this run sent nothing. Close that Freefall first (on Windows, the \"Freefall brain\" window on the taskbar), \
     then start Freefall again";

fn closed(reason: Option<String>) -> String {
    match reason {
        Some(r) => format!("brain closed the session: {r}"),
        None => "brain closed the session".into(),
    }
}

/// A session refused because another Freefall started the brain gets the
/// plain words; any other error stays as it is.
fn another_freefall(error: String) -> String {
    if error.contains(OWNER_ONLY_REASON) {
        ANOTHER_FREEFALL.into()
    } else {
        error
    }
}

/// Drains the user's input since the last call (the OS monitor).
pub type UserMonitor = Box<dyn FnMut() -> Vec<UserEvent>>;

const KEEP_FRAMES: usize = 16;
const KEEP_TABLES: usize = 8;
/// How long frames are held before the brain hears why.
const HOLD_SAID_AFTER: Duration = Duration::from_secs(2);
/// Pointer motion below this (points) is no news for `client.state`.
const POINTER_NEWS: f64 = 4.0;

/// What an app shows of a session. Kept only with `ClientConfig::observe`.
#[derive(Debug, Clone, PartialEq)]
pub enum Happened {
    /// A line starts; opening an app takes a while.
    Started {
        cmd_id: String,
        line: String,
    },
    /// It ran, or was refused. `at`: where it acted, global points.
    Ran {
        line: String,
        result: CommandResult,
        at: Option<[f64; 2]>,
    },
    /// Where the next line will act, while the safety check decides.
    Preview {
        cmd_id: String,
        at: [f64; 2],
    },
    /// That line does not run after all.
    Withdrawn {
        cmd_id: String,
    },
    /// `point`: the companion goes there and says this.
    Point {
        at: [f64; 2],
        label: String,
    },
    Draw(Drawing),
    /// The brain asks; answer with `reply_confirm`.
    Confirm(ConfirmRequest),
    /// Another app is worked in now.
    Working(Option<AppRef>),
    Timer {
        seconds: u32,
        label: String,
    },
    TimerCancelled,
    /// No frame is sent, and why; None once they flow again.
    FramesHeld(Option<String>),
    /// The voice of a hosted Live model, PCM16 24 kHz.
    Voice(Vec<u8>),
}

/// One frame the brain has: how its pixels map, and the only app in it.
#[derive(Debug, Clone, Copy)]
struct Shown {
    seq: u32,
    map: Mapping,
    only: Option<TargetBinding>,
}

struct Table {
    id: String,
    elements: Vec<AxElement>,
    of: TargetBinding,
    map: Mapping,
}

/// `open` under way on the opener's thread.
struct Opening {
    cmd_id: String,
    job: u64,
}

/// What became of the line at the front of the queue.
enum Step {
    Done(Result<Value, String>, Option<[f64; 2]>),
    /// An app is still opening.
    Later,
}

const POINTER_REFUSAL_HINT: &str =
    "Background pointer input refused. Check that the requested point is inside the target window and unobstructed.";
const KEYBOARD_REFUSAL_HINT: &str = "Background keyboard/text input refused. Check that the target window is still open and the intended field is selected.";

/// How often to look whether an app has opened.
const OPENING_POLL: Duration = Duration::from_millis(25);
/// The most text one `text.query` gets, in characters.
const MAX_TEXT_READ: usize = 20_000;
const PNG: &[u8] = b"\x89PNG\r\n\x1a\n";

/// What a backend answers for an element without the pattern an action needs.
const NO_PATTERN: [&str; 2] = [
    "bad_command: element has no press action",
    "bad_command: element takes no text",
];

struct InputRefusal {
    cmd_id: String,
    hint: &'static str,
}

/// Only attribute refusals when the plan identifies exactly one input family.
fn refusal_hint(events: &[plan::PlannedEvent]) -> Option<&'static str> {
    let (mut pointer, mut keys) = (false, false);
    for e in events {
        match e {
            plan::PlannedEvent::MouseMove { .. }
            | plan::PlannedEvent::MouseDown { .. }
            | plan::PlannedEvent::MouseUp { .. }
            | plan::PlannedEvent::Scroll { .. } => pointer = true,
            plan::PlannedEvent::KeyDown { .. }
            | plan::PlannedEvent::KeyUp { .. }
            | plan::PlannedEvent::Unicode { .. } => keys = true,
            plan::PlannedEvent::Sleep { .. } => {}
        }
    }
    match (pointer, keys) {
        (true, false) => Some(POINTER_REFUSAL_HINT),
        (false, true) => Some(KEYBOARD_REFUSAL_HINT),
        _ => None,
    }
}

pub struct Client<T: Transport> {
    pub cfg: ClientConfig,
    t: T,
    b: Backends,
    started: Instant,
    ids: u64,
    pub session: Option<String>,
    seq: u32,
    frames: VecDeque<Shown>,
    guard: FrameGuard,
    tables: VecDeque<Table>,
    last_table: Option<(Vec<AxElement>, [u32; 2], TargetBinding)>,
    table_serial: u32,
    arbiter: InputArbiter,
    /// Commands not finished yet, the running one first.
    queue: VecDeque<WireCommand>,
    /// When the `wait` at the front of the queue is over.
    wake: Option<Instant>,
    /// Results not sent yet.
    finished: Vec<CommandResult>,
    stopped: bool,
    /// The OS user-input monitor (low-level hooks on Windows), polled between
    /// brain messages and before every command, so takeover and Esc twice
    /// fire while a batch runs.
    monitor: Option<UserMonitor>,
    /// Local-only notes (never sent to the brain or a model).
    pub log: Vec<String>,
    pub said: Vec<String>,
    pub labels: Vec<String>,
    pub results: Vec<CommandResult>,
    /// Local Windows diagnostics, kept separate from the session log and wire results.
    refusals: Vec<InputRefusal>,
    /// The app worked in without a bound target, and whether the user pinned it.
    work: Option<AppRef>,
    pinned: bool,
    opening: Option<Opening>,
    /// Commands the user said yes to.
    approved: HashSet<String>,
    /// Questions the user has not answered.
    asked: Vec<ConfirmRequest>,
    last_state: Option<ClientState>,
    last_cmd: Option<String>,
    /// Since when frames are held (also on the session clock), and why.
    held_since: Option<(Instant, f64, String)>,
    /// Why the last frame was a blank one.
    blind: Option<String>,
    happened: VecDeque<Happened>,
}

impl<T: Transport> Client<T> {
    pub fn new(cfg: ClientConfig, t: T, b: Backends) -> Self {
        let guard = FrameGuard::new(&cfg.scope);
        Client {
            cfg,
            t,
            b,
            started: Instant::now(),
            ids: 0,
            session: None,
            seq: 0,
            frames: VecDeque::new(),
            guard,
            tables: VecDeque::new(),
            last_table: None,
            table_serial: 0,
            arbiter: InputArbiter::new(),
            queue: VecDeque::new(),
            wake: None,
            finished: Vec::new(),
            stopped: false,
            monitor: None,
            log: Vec::new(),
            said: Vec::new(),
            labels: Vec::new(),
            results: Vec::new(),
            refusals: Vec::new(),
            work: None,
            pinned: false,
            opening: None,
            approved: HashSet::new(),
            asked: Vec::new(),
            last_state: None,
            last_cmd: None,
            held_since: None,
            blind: None,
            happened: VecDeque::new(),
        }
    }

    pub fn now(&self) -> f64 {
        self.started.elapsed().as_secs_f64()
    }

    pub fn stopped(&self) -> bool {
        self.stopped
    }

    fn send(&mut self, kind: &str, data: &impl Serialize) -> Result<(), String> {
        self.ids += 1;
        let text = encode(kind, self.session.as_deref(), self.now(), self.ids, data);
        self.t.send_text(text)
    }

    fn binding(&self) -> Option<TargetBinding> {
        self.cfg.scope.binding()
    }

    fn follows(&self) -> bool {
        self.cfg.follow && self.binding().is_none() && self.b.extras.desktop.is_some()
    }

    /// The app elements, text and keys belong to now: the bound target, else
    /// the one followed.
    pub fn target(&self) -> Option<TargetBinding> {
        self.binding()
            .or_else(|| self.work.as_ref().filter(|_| self.follows()).map(|w| w.binding))
    }

    /// The app worked in without a bound target.
    pub fn working(&self) -> Option<&AppRef> {
        self.work.as_ref()
    }

    fn happen(&mut self, what: Happened) {
        if !self.cfg.observe {
            return;
        }
        // An app drains this many times a second; a stuck one must not cost memory.
        if self.happened.len() >= 1_000 {
            self.happened.pop_front();
        }
        self.happened.push_back(what);
    }

    /// What happened since the last call, for the app to show.
    pub fn take_happened(&mut self) -> Vec<Happened> {
        self.happened.drain(..).collect()
    }

    fn note(&mut self, line: String) {
        if self.cfg.observe && self.log.len() >= 200 {
            self.log.remove(0);
        }
        self.log.push(line);
    }

    /// Work in `app` from now on. `pinned`: the user picked it, so nothing
    /// but the user changes it.
    pub fn work_in(&mut self, app: Option<AppRef>, pinned: bool) {
        self.pinned = pinned && app.is_some();
        self.set_work(app);
    }

    fn set_work(&mut self, app: Option<AppRef>) {
        let same = self.work.as_ref().map(|w| w.binding) == app.as_ref().map(|a| a.binding);
        self.work = app;
        if !same {
            // Its elements are not the last app's, even if they look the same.
            self.last_table = None;
            let now = self.work.clone();
            self.happen(Happened::Working(now));
        }
    }

    /// Work in the app the user is in, unless they pinned one.
    pub fn follow_front(&mut self) {
        if !self.follows() || (self.pinned && self.work_alive()) {
            return;
        }
        self.pinned = false;
        let front = self.front();
        self.set_work(front);
    }

    fn front(&mut self) -> Option<AppRef> {
        self.b.extras.desktop.as_mut().and_then(|d| d.front())
    }

    fn work_alive(&self) -> bool {
        self.work
            .as_ref()
            .is_some_and(|w| self.b.probe.start_time(w.binding.pid) == Some(w.binding.start_time))
    }

    /// The app worked in is the one the user has in front.
    fn work_in_front(&mut self) -> bool {
        let work = self.work.as_ref().map(|w| w.binding);
        work.is_some() && self.front().map(|f| f.binding) == work
    }

    /// The user's next request may act again after Esc twice or a stop.
    pub fn reset(&mut self) {
        self.stopped = false;
        self.arbiter.kill.reset();
    }

    /// Pointer motion is not a takeover (`pointer_tolerance: assistive`).
    pub fn ignore_pointer(&mut self, yes: bool) {
        self.arbiter.ignore_moves = yes;
    }

    /// Send `session.create` and wait for `session.created`.
    pub fn start(&mut self, timeout: Duration) -> Result<SessionCreated, String> {
        let mut modes = vec![Mode::DryRun];
        if self.cfg.mode != Mode::DryRun {
            modes.push(self.cfg.mode);
        }
        let target_app = match &self.cfg.scope {
            CaptureScope::Private { name, .. } => Some(name.clone()),
            CaptureScope::FullScreen { .. } => None,
        };
        let capabilities = self.capabilities(target_app.is_some());
        // The brain uses the first display until the frame metadata arrives.
        let mut displays = self.b.capture.displays();
        if self.cfg.platform.as_deref() == Some("windows")
            && let CaptureScope::Private { display, .. } = self.cfg.scope
            && let Some(index) = displays.iter().position(|d| d.id == display)
        {
            displays[..=index].rotate_right(1);
        }
        let mut create = SessionCreate {
            client: self.cfg.client_name.clone(),
            displays,
            modes,
            mode: self.cfg.mode,
            input_backend: if self.cfg.mode.posts_nothing() {
                "dry-run".into()
            } else {
                self.b.input.name().into()
            },
            target_app,
            capabilities,
            drive_consent: (self.cfg.mode == Mode::Drive).then_some(self.cfg.drive_consent),
            platform: self.cfg.platform.clone(),
            capture: self.cfg.follow.then(|| {
                let private = self.binding().is_some();
                if private { "app" } else { "screen" }.to_string()
            }),
            confirmations: self.cfg.confirmations,
            owner_nonce: None,
            owner_proof: None,
        };
        let mut expected = None;
        if let Some(token) = &self.cfg.owner_token {
            let nonce = owner::random_hex()?;
            create.owner_proof = Some(owner::proof(token, owner::Role::App, &nonce));
            expected = Some(owner::proof(token, owner::Role::Brain, &nonce));
            create.owner_nonce = Some(nonce);
        }
        self.send(ev::SESSION_CREATE, &create)?;
        let deadline = Instant::now() + timeout;
        let Some(expected) = expected else {
            while Instant::now() < deadline {
                let event = self.pump(deadline - Instant::now()).map_err(another_freefall)?;
                if let Some(BrainEvent::SessionCreated(c)) = event {
                    return Ok(c);
                }
            }
            return Err("no session.created from the brain".into());
        };
        // Until the brain proves the token, nothing it sends is acted on:
        // only session.created is read and every other event is dropped (no
        // command runs, no element table or confirmation reply goes out), as
        // in the Mac app. A brain started with a token closes a session that
        // does not prove it; one that does not answer is no more ours.
        while Instant::now() < deadline {
            let text = match self.t.recv(deadline - Instant::now()) {
                Ok(None) | Ok(Some(Incoming::Binary(_))) => continue,
                Ok(Some(Incoming::Text(t))) => t,
                Ok(Some(Incoming::Closed)) => {
                    let why = closed(self.t.close_reason());
                    return Err(another_freefall(format!("{NOT_OURS} ({why})")));
                }
                Err(e) => return Err(format!("{NOT_OURS} ({e})")),
            };
            let Ok(BrainEvent::SessionCreated(c)) = BrainEvent::parse(&text) else {
                continue;
            };
            if !c.owner_proof.as_deref().is_some_and(|p| owner::matches(p, &expected)) {
                return Err(NOT_OURS.into());
            }
            self.handle(&BrainEvent::SessionCreated(c.clone()))?;
            return Ok(c);
        }
        Err(format!("{NOT_OURS} (no session.created from the brain)"))
    }

    /// What this client does beyond the basics, from what it was given.
    fn capabilities(&self, bound: bool) -> Vec<String> {
        let x = &self.b.extras;
        let reads = x.desktop.is_some() && (bound || self.follows());
        [
            (cap::AX_QUERY, true),
            // Element tables need an app: the bound one, or the one followed.
            (cap::AX_ELEMENTS, bound || self.follows()),
            (cap::AX_FOLLOW, self.follows()),
            (cap::OPEN, x.launcher.is_some()),
            (cap::SYSTEM, x.system.is_some()),
            (cap::SYSTEM_THEME, x.system.as_ref().is_some_and(|s| s.themes())),
            (cap::TEXT_READ, reads),
            (cap::DRAW, self.cfg.draw),
            (cap::DRAW_VISIBLE, self.cfg.draw && self.cfg.draw_visible && !bound),
            (cap::LIVE, self.cfg.live),
            (cap::VOICE_OUT, self.cfg.live),
            (cap::LIVE_HINT, self.cfg.live),
        ]
        .into_iter()
        .filter(|(_, has)| *has)
        .map(|(name, _)| name.to_string())
        .collect()
    }

    pub fn send_text(&mut self, text: &str) -> Result<(), String> {
        self.send(ev::INPUT_TEXT_APPEND, &json!({ "text": text }))
    }

    /// A request from History: planned as a dry run, never remembered.
    pub fn send_replay(&mut self, text: &str) -> Result<(), String> {
        self.send(ev::INPUT_TEXT_APPEND, &json!({ "text": text, "replay": true }))
    }

    /// The user's memory for this session; empty forgets it.
    pub fn send_memory(&mut self, text: &str) -> Result<(), String> {
        self.send(ev::MEMORY_SET, &json!({ "text": text }))
    }

    /// Type an answer into the field in use, through the brain's safety check.
    pub fn insert_answer(&mut self, text: &str) -> Result<(), String> {
        self.send(ev::ANSWER_INSERT, &json!({ "text": text }))
    }

    /// Push to talk or hands-free: PCM16 little endian, 24 kHz, mono.
    pub fn send_audio(&mut self, pcm: &[u8]) -> Result<(), String> {
        let packet = media::encode(MediaKind::AudioIn, self.now(), 0, pcm);
        self.t.send_binary(packet)
    }

    /// The talk keys went up: transcribe it. The pointer is where a spoken
    /// "click" lands.
    pub fn end_audio(&mut self) -> Result<(), String> {
        let pointer = self.pointer();
        self.send(ev::INPUT_AUDIO_END, &json!({ "pointer": pointer }))
    }

    /// `nameless`: act on a request without Freefall's name, too.
    pub fn start_live(&mut self, provider: &str, speak: bool, nameless: bool) -> Result<(), String> {
        let mut data = json!({ "provider": provider, "speak": speak });
        if nameless {
            data["nameless"] = json!(true);
        }
        self.send(ev::LIVE_START, &data)
    }

    pub fn stop_live(&mut self) -> Result<(), String> {
        self.send(ev::LIVE_STOP, &json!({}))
    }

    /// The user cleared, dismissed, paused or resumed drawings (`by_user`), or
    /// one moved with its window.
    pub fn draw_event(&mut self, kind: &str, ids: &[String], by_user: bool) -> Result<(), String> {
        let by = if by_user { "user" } else { "client" };
        self.send(ev::DRAW_EVENT, &json!({ "kind": kind, "ids": ids, "by": by }))
    }

    /// The user's answer to a question. False: that question is over.
    pub fn reply_confirm(&mut self, id: &str, approved: bool) -> Result<bool, String> {
        let Some(i) = self.asked.iter().position(|r| r.confirm_id == id) else {
            return Ok(false);
        };
        let asked = self.asked.remove(i);
        let approved = approved && !self.stopped;
        if approved && let Some(cmd) = asked.cmd_id {
            self.approved.insert(cmd);
        }
        self.send(
            ev::CONFIRM_REPLY,
            &ConfirmReply {
                confirm_id: id.into(),
                approved,
            },
        )?;
        Ok(true)
    }

    fn pointer(&mut self) -> Point {
        match self.b.extras.desktop.as_mut() {
            Some(d) => d.pointer(),
            None => Point { x: 0.0, y: 0.0 },
        }
    }

    /// Capture and send one frame if the scope allows it, then the target's
    /// element table (Private mode). Returns whether a frame was sent.
    pub fn capture_once(&mut self) -> Result<bool, String> {
        self.capture(true)
    }

    /// What the next frame shows. Full screen, except in Background while the
    /// app worked in is behind another window: then only its own windows,
    /// which is what the next click or key is about.
    fn scope_now(&mut self, windows: &[privacy::WindowInfo]) -> CaptureScope {
        if !self.follows() {
            return self.cfg.scope.clone();
        }
        let displays = self.b.capture.displays();
        let work = self.work.as_ref().map(|w| (w.binding, w.name.clone()));
        let display = work
            .as_ref()
            .and_then(|(b, _)| privacy::private_display(*b, &displays, windows));
        match (work, display) {
            (Some((binding, name)), Some(display)) if self.cfg.mode == Mode::Background && !self.work_in_front() => {
                CaptureScope::Private { display, binding, name }
            }
            _ => CaptureScope::FullScreen {
                display: display.unwrap_or(self.cfg.scope.display()),
            },
        }
    }

    /// Password fields to black out of a frame, or why none may be sent.
    fn secrets(&mut self) -> Result<Vec<[f64; 4]>, String> {
        let mut hide = match self.target() {
            Some(t) => self.b.ax.secure_rects(t),
            None => Vec::new(),
        };
        match self.b.ax.focus() {
            Ok(Some(f)) if f.secure => hide.push(f.rect),
            Ok(_) => {}
            // Nothing leaves this computer: the frame is no one else's to see.
            Err(_) if !self.cfg.hosted => {}
            Err(e) => return Err(e),
        }
        Ok(hide)
    }

    /// One picture of what `plan` allows, checked to be of that and nothing
    /// else. None: not sent, with a note why.
    fn picture(&mut self, display: u32, plan: &privacy::CapturePlan) -> Result<Option<(f64, Frame)>, String> {
        // Commands run in this same loop, so every input acknowledged so far
        // was posted before this instant and none during the grab.
        let captured = self.now();
        if !self.cfg.sees {
            return Ok(self.blank(plan).map(|frame| (captured, frame)));
        }
        let frame = match self.b.capture.grab(display, plan) {
            Ok(frame) => {
                self.blind = None;
                frame
            }
            // An app carries on without seeing: opening apps, typing and
            // answers need no picture.
            Err(e) if self.cfg.follow => {
                self.note(format!("no picture: {e}"));
                self.blind = Some(e);
                return Ok(self.blank(plan).map(|frame| (captured, frame)));
            }
            Err(e) => return Err(e),
        };
        if !self.guard.allow(frame.owner, self.b.probe.as_ref()) {
            let why = self.guard.tripped().unwrap_or("guard").to_string();
            self.note(format!("capture stopped: {why}"));
            return Ok(None);
        }
        // The guard knows only a bound target. A frame of a followed app must
        // come from that app too.
        if self.follows() && frame.owner != plan.of {
            self.note("no frame: it was not of the app worked in".into());
            return Ok(None);
        }
        Ok(Some((captured, frame)))
    }

    /// A plain picture the size of what `plan` shows.
    fn blank(&mut self, plan: &privacy::CapturePlan) -> Option<Frame> {
        let [_, _, w, h] = plan.region.map(|v| v.max(1.0) as u32);
        let jpeg = self.b.capture.blank(w, h)?;
        Some(Frame {
            jpeg,
            width: w,
            height: h,
            owner: plan.of,
        })
    }

    /// Capture and send one frame. `tables`: also read the app's elements,
    /// which takes a while in a browser.
    pub fn capture(&mut self, tables: bool) -> Result<bool, String> {
        if self.stopped || self.guard.tripped().is_some() {
            return Ok(false);
        }
        let tables = tables && self.cfg.sees;
        // Live layout first (#748): bounds, windows and input must agree
        // with the OS right now, not with startup coordinates.
        self.b.capture.refresh();
        let windows = self.b.capture.windows();
        let scope = self.scope_now(&windows);
        let display = scope.display();
        let bounds = self.b.capture.display_bounds(display).ok_or("unknown display")?;
        let mut plan = match privacy::plan_capture(&scope, bounds, &windows) {
            Ok(p) => p,
            Err(why) => {
                self.note(format!("no frame: {why:?}"));
                return Ok(false);
            }
        };
        plan.hide = match self.secrets() {
            Ok(hide) => hide,
            Err(why) => {
                self.hold_frames(why)?;
                return Ok(false);
            }
        };
        let Some((mut captured, mut frame)) = self.picture(display, &plan)? else {
            return Ok(false);
        };
        let size = [frame.width, frame.height];
        // A followed app's elements are read before the frame goes out: they
        // say where its password fields are, and a frame that showed one that
        // was not known yet is taken again without it.
        let mut read = None;
        if tables
            && self.follows()
            && let Some(t) = self.target()
        {
            match self.b.ax.tree(t, plan.region, size) {
                Ok(tree) => read = Some((t, tree)),
                // It may have closed or be busy: no table this time.
                Err(e) => self.note(format!("no elements: {e}")),
            }
            let now = self.b.ax.secure_rects(t);
            if !now.iter().all(|r| plan.hide.contains(r)) {
                plan.hide.extend(now);
                match self.picture(display, &plan)? {
                    Some(again) => (captured, frame) = again,
                    None => return Ok(false),
                }
            }
        }
        self.release_frames()?;
        self.seq += 1;
        let seq = self.seq;
        self.t
            .send_binary(media::encode(MediaKind::ScreenFrame, self.now(), seq, &frame.jpeg))?;
        let private = plan.keep.is_some();
        let meta = FrameMeta {
            seq,
            width: frame.width,
            height: frame.height,
            display,
            scale: frame.width as f64 / plan.region[2],
            changed_rect: None,
            region: private.then_some(plan.region),
            windows: plan.windows,
            captured: Some(captured),
        };
        self.send(ev::FRAME_META, &meta)?;
        let map = Mapping {
            region: plan.region,
            frame: size,
        };
        self.frames.push_back(Shown {
            seq,
            map,
            only: plan.of,
        });
        while self.frames.len() > KEEP_FRAMES {
            self.frames.pop_front();
        }
        if tables && let Some(target) = self.binding() {
            let tree = self.b.ax.tree(target, plan.region, size)?;
            read = Some((target, tree));
        }
        if let Some((target, tree)) = read {
            self.send_table(target, &tree, seq, map)?;
        }
        Ok(true)
    }

    /// No frame may go out: a password could show. The brain hears why when
    /// it lasts.
    fn hold_frames(&mut self, why: String) -> Result<(), String> {
        let now = self.now();
        let since = self.held_since.get_or_insert((Instant::now(), now, why.clone())).0;
        let said = self.last_state.as_ref().is_some_and(|s| s.frames_held.is_some());
        if since.elapsed() >= HOLD_SAID_AFTER && !said {
            self.note(format!("frames held: {why}"));
            self.happen(Happened::FramesHeld(Some(why)));
            self.sync_state()?;
        }
        Ok(())
    }

    fn release_frames(&mut self) -> Result<(), String> {
        if self.held_since.take().is_some() && self.last_state.as_ref().is_some_and(|s| s.frames_held.is_some()) {
            self.happen(Happened::FramesHeld(None));
            self.sync_state()?;
        }
        Ok(())
    }

    fn send_table(
        &mut self,
        target: TargetBinding,
        tree: &[privacy::AxNode],
        seq: u32,
        map: Mapping,
    ) -> Result<(), String> {
        let size = map.frame;
        let (elements, truncated) = privacy::element_table(tree, target, size);
        let app = if self.follows() { self.target_name() } else { None };
        if self.last_table.as_ref() == Some(&(elements.clone(), size, target))
            && let Some(last) = self.tables.back_mut()
        {
            last.map = map; // the window may have moved with everything in it
            let table = last.id.clone();
            return self.send(
                ev::AX_ELEMENTS,
                &AxElements {
                    table,
                    frame_seq: seq,
                    frame: size,
                    elements: None,
                    truncated: None,
                    unchanged: Some(true),
                    app,
                },
            );
        }
        self.table_serial += 1;
        let table = format!("t{}", self.table_serial);
        self.tables.push_back(Table {
            id: table.clone(),
            elements: elements.clone(),
            of: target,
            map,
        });
        while self.tables.len() > KEEP_TABLES {
            self.tables.pop_front();
        }
        self.last_table = Some((elements.clone(), size, target));
        self.send(
            ev::AX_ELEMENTS,
            &AxElements {
                table,
                frame_seq: seq,
                frame: size,
                elements: Some(elements),
                truncated: truncated.then_some(true),
                unchanged: None,
                app,
            },
        )
    }

    /// `client.state` when it changed: the app input goes to, the pointer,
    /// what the agent holds, the focused element, a hold on frames.
    pub fn sync_state(&mut self) -> Result<(), String> {
        self.state(false)
    }

    /// The same, also when nothing changed: the brain trusts what has the
    /// keyboard only when it is told a while after the line that moved it.
    pub fn say_state(&mut self) -> Result<(), String> {
        self.state(true)
    }

    fn state(&mut self, again: bool) -> Result<(), String> {
        if self.b.extras.desktop.is_none() || !self.cfg.sees {
            return Ok(());
        }
        let pointer = self.pointer();
        let target = self.target();
        let frontmost_app = match &self.cfg.scope {
            CaptureScope::Private { binding, name, .. } => {
                let (binding, name) = (*binding, name.clone());
                self.front().filter(|f| f.binding == binding).map(|_| name)
            }
            CaptureScope::FullScreen { .. } => self.target_name(),
        };
        // Only the target's own focus: another app's element says nothing
        // about what Space or Return would press here.
        let ax_focus = match self.b.ax.focus() {
            Ok(Some(f)) if !f.secure && f.owner.is_some() && f.owner == target => Some(AxFocus {
                role: f.role,
                title: f.title,
                context: f.context,
                after_cmd: self.last_cmd.clone(),
            }),
            _ => None,
        };
        let held = self.held_since.as_ref().filter(|h| h.0.elapsed() >= HOLD_SAID_AFTER);
        let state = ClientState {
            held: self.b.input.held(),
            frontmost_app,
            pointer,
            drive_consent: (self.cfg.mode == Mode::Drive).then_some(self.cfg.drive_consent),
            ax_focus,
            frames_held: held.map(|h| h.2.chars().filter(|c| !c.is_control()).take(200).collect()),
            frames_held_since: held.map(|h| h.1),
        };
        if let Some(last) = &self.last_state {
            let near = |a: f64, b: f64| (a - b).abs() < POINTER_NEWS;
            let still = near(last.pointer.x, pointer.x) && near(last.pointer.y, pointer.y);
            let was = ClientState {
                pointer,
                ..last.clone()
            };
            if still && was == state && !again {
                return Ok(());
            }
        }
        self.last_state = Some(state.clone());
        self.send(ev::CLIENT_STATE, &state)
    }

    /// Receive and handle at most one message, and carry on after a `wait`
    /// that is over. Returns early when a `wait` ends before `timeout`.
    pub fn pump(&mut self, timeout: Duration) -> Result<Option<BrainEvent>, String> {
        let left = |t: Instant| t.saturating_duration_since(Instant::now());
        let mut timeout = self.wake.map_or(timeout, |t| timeout.min(left(t)));
        if self.opening.is_some() {
            timeout = timeout.min(OPENING_POLL); // its result comes from another thread
        }
        let text = match self.t.recv(timeout)? {
            // Only when nothing has arrived: a stop already sent comes first.
            None => return self.run_queue().map(|_| None),
            Some(Incoming::Binary(b)) => {
                if self.cfg.live
                    && !self.stopped
                    && let Ok((MediaKind::VoiceOut, _, _, pcm)) = media::decode(&b)
                {
                    self.happen(Happened::Voice(pcm.to_vec()));
                }
                return Ok(None);
            }
            Some(Incoming::Closed) => return Err(closed(self.t.close_reason())),
            Some(Incoming::Text(t)) => t,
        };
        let event = match BrainEvent::parse(&text) {
            Ok(event) => event,
            // An app outlives one event it does not understand; a command
            // line run says what is wrong and ends.
            Err(e) if self.cfg.observe => {
                self.note(format!("ignored: {e}"));
                return Ok(None);
            }
            Err(e) => return Err(e),
        };
        self.handle(&event)?;
        Ok(Some(event))
    }

    /// Why the screen cannot be seen now; None while it can.
    pub fn blind(&self) -> Option<&str> {
        self.blind.as_deref()
    }

    /// Why nothing more is captured in this session: the bound app closed, or
    /// a frame came from somewhere else. A new session starts afresh.
    pub fn capture_over(&self) -> Option<&str> {
        self.guard.tripped()
    }

    /// The user asks or answers now ([`crate::backend::Desktop::asked_now`]).
    pub fn asked_now(&mut self) {
        if let Some(d) = self.b.extras.desktop.as_mut() {
            d.asked_now();
        }
    }

    /// Bring the app worked in to the front, for real input (Drive).
    pub fn bring_forward(&mut self) -> Result<(), String> {
        let (Some(target), Some(d)) = (self.target(), self.b.extras.desktop.as_mut()) else {
            return Ok(());
        };
        if d.has_keyboard(target) {
            return Ok(());
        }
        d.activate(target)
    }

    /// Where the window under a drawing is, so that it can follow it.
    pub fn window_rect(&mut self, target: TargetBinding) -> Option<[f64; 4]> {
        self.b.extras.desktop.as_mut()?.window_rect(target)
    }

    /// Lines wait or run, an app is opening, or a question is open.
    pub fn busy(&self) -> bool {
        !self.queue.is_empty() || self.opening.is_some() || !self.asked.is_empty()
    }

    fn handle(&mut self, event: &BrainEvent) -> Result<(), String> {
        match event {
            BrainEvent::SessionCreated(c) => self.session = Some(c.session.clone()),
            BrainEvent::Label(l) => {
                if matches!(l.label.as_str(), "Paused" | "Listening") {
                    // The task ended. As on macOS, what is left never runs and
                    // nothing stays held; the brain forgets its holds here too.
                    self.queue.clear();
                    self.wake = None;
                    self.opening = None;
                    self.approved.clear();
                    self.asked.clear();
                    self.release_input();
                }
                if !self.cfg.observe {
                    self.labels.push(l.label.clone());
                }
            }
            BrainEvent::Say(s) if !self.cfg.observe => self.said.push(s.text.clone()),
            BrainEvent::Error(e) => self.note(format!("brain error {}: {}", e.code, e.message)),
            BrainEvent::Commands(c) => {
                self.queue.extend(c.cmds.iter().cloned());
                self.run_queue()?;
            }
            BrainEvent::SafetyStarted(s) => {
                if let Some(t) = s.target
                    && let Some(shown) = self.shown(s.frame_seq)
                    && let Ok((x, y)) = shown.map.to_global(t.x as i64, t.y as i64)
                {
                    self.happen(Happened::Preview {
                        cmd_id: s.cmd_id.clone(),
                        at: [x, y],
                    });
                }
            }
            BrainEvent::SafetyFinished(s) => {
                if s.withdrawn == Some(true) || s.outcome.as_deref() == Some("block") {
                    self.happen(Happened::Withdrawn {
                        cmd_id: s.cmd_id.clone(),
                    });
                }
            }
            BrainEvent::ConfirmRequest(r) if self.cfg.confirm == ConfirmPolicy::Ask && !self.stopped => {
                self.asked.push(r.clone());
                self.happen(Happened::Confirm(r.clone()));
            }
            BrainEvent::ConfirmRequest(r) => {
                let approved = self.cfg.confirm == ConfirmPolicy::Approve && !self.stopped;
                if approved && let Some(cmd) = &r.cmd_id {
                    self.approved.insert(cmd.clone());
                }
                self.note(format!("confirm {:?}: {}", approved, r.summary));
                self.send(
                    ev::CONFIRM_REPLY,
                    &ConfirmReply {
                        confirm_id: r.confirm_id.clone(),
                        approved,
                    },
                )?;
            }
            BrainEvent::AxQuery(q) => {
                // Only the target's elements; without one, nothing (no other app is read).
                let (elements, frame) = match (self.target(), self.frames.back().map(|s| s.map)) {
                    (Some(target), Some(m)) => {
                        let tree = match self.b.ax.tree(target, m.region, m.frame) {
                            // A followed app may have closed: an empty answer.
                            Err(_) if self.follows() => Vec::new(),
                            tree => tree?,
                        };
                        (privacy::element_table(&tree, target, m.frame).0, Some(m.frame))
                    }
                    _ => (Vec::new(), None),
                };
                let app = self.target_name();
                self.send(
                    ev::AX_RESULT,
                    &AxResult {
                        query_id: q.query_id.clone(),
                        app,
                        elements,
                        frame,
                    },
                )?;
            }
            BrainEvent::TextQuery(q) => {
                let result = self.read_text(q);
                self.send(ev::TEXT_RESULT, &result)?;
            }
            BrainEvent::Say(_)
            | BrainEvent::TaskUpdated(_)
            | BrainEvent::LiveState(_)
            | BrainEvent::LiveTranscript(_)
            | BrainEvent::LiveActivity(_)
            | BrainEvent::Other(_) => {}
        }
        Ok(())
    }

    /// The name of the app elements and text come from.
    fn target_name(&self) -> Option<String> {
        match &self.cfg.scope {
            CaptureScope::Private { name, .. } => Some(name.clone()),
            CaptureScope::FullScreen { .. } if self.follows() => self.work.as_ref().map(|w| w.name.clone()),
            CaptureScope::FullScreen { .. } => None,
        }
    }

    /// The user's selection, or the text of the document in front, of the
    /// target app only.
    fn read_text(&mut self, q: &TextQuery) -> TextResult {
        let max = q.max.clamp(1, MAX_TEXT_READ);
        // One more than asked tells whether there was more.
        let text = self.target().and_then(|t| match q.what {
            TextWhat::Selection => self.b.ax.selected_text(t, max + 1),
            TextWhat::Document => self.b.ax.document_text(t, max + 1),
        });
        let truncated = text.as_ref().is_some_and(|t| t.chars().count() > max);
        TextResult {
            query_id: q.query_id.clone(),
            app: self.target_name(),
            text: text
                .map(|t| t.chars().take(max).collect::<String>())
                .filter(|t| !t.trim().is_empty()),
            truncated,
        }
    }

    /// The frame a line was written for.
    fn shown(&self, seq: Option<u32>) -> Option<Shown> {
        let seq = seq?;
        self.frames.iter().find(|s| s.seq == seq).copied()
    }

    /// Run queued commands up to a `wait` that is not over, and send their
    /// results. It never sleeps: frames, queries and stop go on meanwhile.
    fn run_queue(&mut self) -> Result<(), String> {
        while let Some(c) = self.queue.front().cloned() {
            // The user moves first: a takeover or Esc twice since the last
            // command NACKs the rest, which then never run.
            if self.poll_user()? != Decision::Ignore {
                break;
            }
            if let Ok(Line::Wait { ms }) = lines::parse(&c.line)
                && !self.stopped
            {
                let now = Instant::now();
                if now < *self.wake.get_or_insert(now + Duration::from_millis(ms)) {
                    break;
                }
                self.wake = None;
            }
            let (outcome, at) = match self.step(&c) {
                Step::Later => break,
                Step::Done(outcome, at) => (outcome, at),
            };
            let result = self.result(&c, outcome);
            self.queue.pop_front();
            self.last_cmd = Some(c.cmd_id.clone());
            self.happen(Happened::Ran {
                line: c.line.clone(),
                result: result.clone(),
                at,
            });
            self.finished.push(result);
        }
        self.send_results()
    }

    fn send_results(&mut self) -> Result<(), String> {
        if self.finished.is_empty() {
            return Ok(());
        }
        let results = std::mem::take(&mut self.finished);
        if !self.cfg.observe {
            self.results.extend(results.iter().cloned());
        }
        self.send(ev::COMMAND_RESULTS, &CommandResults { results })
    }

    fn result(&self, c: &WireCommand, outcome: Result<Value, String>) -> CommandResult {
        let at = self.now();
        match outcome {
            Ok(observed) => CommandResult {
                cmd_id: c.cmd_id.clone(),
                ok: true,
                at,
                error: None,
                observed: Some(observed),
            },
            Err(error) => CommandResult {
                cmd_id: c.cmd_id.clone(),
                ok: false,
                at,
                error: Some(error),
                observed: None,
            },
        }
    }

    /// Run the line at the front of the queue, or carry on with it.
    fn step(&mut self, c: &WireCommand) -> Step {
        let mut at = None;
        let mut outcome = Ok(Value::Null);
        if self.opening.as_ref().is_none_or(|o| o.cmd_id != c.cmd_id) {
            self.opening = None;
            outcome = self.run(c, &mut at);
        }
        if let Some(job) = self.opening.as_ref().map(|o| o.job) {
            let Some(opener) = self.b.extras.launcher.as_mut() else {
                return Step::Later; // never: only an opener starts an opening
            };
            let Some(result) = opener.poll(job) else {
                return Step::Later;
            };
            self.opening = None;
            outcome = result.and_then(|o| self.opened(o));
        }
        Step::Done(outcome, at)
    }

    /// The app a line acts in, without a bound target: in Background a
    /// pointer line goes to the app under the point, everything else to the
    /// app worked in. Whole-screen Drive posts real input to whatever is there.
    fn aim(&mut self, line: &Line, shown: Option<&Shown>) -> Result<Option<TargetBinding>, String> {
        if let Some(b) = self.binding() {
            return Ok(Some(b));
        }
        if !self.follows() || self.cfg.mode != Mode::Background {
            return Ok(None);
        }
        if let (Some((x, y)), Some(shown)) = (line.point(), shown) {
            if shown.only.is_some() {
                return Ok(shown.only); // the frame showed nothing else
            }
            let (gx, gy) = shown.map.to_global(x, y)?;
            let app = self.b.extras.desktop.as_mut().and_then(|d| d.at(gx, gy));
            let here = app.as_ref().map(|a| a.binding);
            if here != self.work.as_ref().map(|w| w.binding) {
                if self.pinned || app.is_none() {
                    return Err("off_target_window".into());
                }
                self.set_work(app);
            }
        }
        if let Some(w) = &self.work
            && !self.work_alive()
        {
            let name = w.name.clone();
            self.work_in(None, false);
            return Err(format!("no_target_app: {name} was closed"));
        }
        Ok(self.target())
    }

    /// `at` gets the point the line acts on, for the companion.
    fn run(&mut self, c: &WireCommand, at: &mut Option<[f64; 2]>) -> Result<Value, String> {
        if self.stopped {
            return Err("bad_command: stopped by the user".into());
        }
        let line = lines::parse(&c.line).map_err(|e| format!("bad_command: {e}"))?;
        let shown = self.shown(c.frame_seq.or(c.seq));
        if !line.posts_input() {
            return self.show(c, &line, shown.as_ref(), at);
        }
        self.happen(Happened::Started {
            cmd_id: c.cmd_id.clone(),
            line: c.line.clone(),
        });
        // These act on the computer, not in a window: a session that follows
        // needs no app for them.
        let anywhere = self.follows() && matches!(line, Line::Open { .. } | Line::System { .. } | Line::Copy);
        let target = if line.is_element() || anywhere || self.cfg.mode.posts_nothing() {
            self.target()
        } else {
            self.aim(&line, shown.as_ref())?
        };
        let aimed = target.is_some() || anywhere;
        safety::check_mode(self.cfg.mode, c.mode, self.cfg.drive_consent, aimed)?;
        if let (Some((x, y)), Some(s)) = (line.point(), &shown) {
            *at = s.map.to_global(x, y).ok().map(|(x, y)| [x, y]);
        }
        if line.is_element() {
            return self.run_element(c, &line, at);
        }
        match &line {
            Line::System { action } => return self.system(c, action),
            Line::Copy => return self.copy(c),
            _ => {}
        }
        if matches!(&line, Line::Release { key } if key == "all") {
            if self.cfg.mode == Mode::DryRun {
                return Ok(json!({ "via": "dry-run", "planned": ["release all"] }));
            }
            // The brain's own `release all` ends a drag where the pointer is.
            let released = self.release(false);
            return Ok(json!({ "via": "hid-events", "released": released }));
        }
        if let Line::Open { target } = &line {
            return self.open(c, target);
        }
        let mapping = shown.ok_or("no_frame_mapping")?.map;
        let events = plan::plan(&line, &mapping)?;
        if self.cfg.mode == Mode::DryRun {
            let planned: Vec<String> = events.iter().map(ToString::to_string).collect();
            return Ok(json!({ "via": "dry-run", "planned": planned }));
        }
        self.post(c, &events, target)
    }

    fn post(
        &mut self,
        c: &WireCommand,
        events: &[plan::PlannedEvent],
        target: Option<TargetBinding>,
    ) -> Result<Value, String> {
        match self.b.input.post(events, self.cfg.mode, target) {
            Ok(via) => {
                if self.cfg.mode == Mode::Drive {
                    self.follow_front(); // a click may have brought another app forward
                }
                Ok(json!({ "via": via }))
            }
            Err(e) => {
                // Part of the events may have gone out: let go of anything
                // the agent still holds before reporting the failure.
                let released = self.release_input();
                if !released.is_empty() {
                    self.note(format!("released after a failed post: {released:?}"));
                }
                if self.cfg.platform.as_deref() == Some("windows")
                    && self.cfg.mode == Mode::Background
                    && e == "off_target_window"
                    && !self.cfg.observe
                    && let Some(hint) = refusal_hint(events)
                {
                    self.refusals.push(InputRefusal {
                        cmd_id: c.cmd_id.clone(),
                        hint,
                    });
                }
                Err(e)
            }
        }
    }

    /// Let go of every key and button the agent holds (drive mode), as a stop
    /// does: a held mouse button goes back to where it went down first.
    /// Returns the names released; a failure is logged, never fatal.
    pub fn release_input(&mut self) -> Vec<String> {
        self.release(true)
    }

    fn release(&mut self, back: bool) -> Vec<String> {
        if self.cfg.mode.posts_nothing() {
            return Vec::new();
        }
        let res = if back {
            self.b.input.let_go()
        } else {
            self.b.input.release_all()
        };
        match res {
            Ok(names) => names,
            Err(e) => {
                self.note(format!("release failed: {e}"));
                Vec::new()
            }
        }
    }

    /// Drawings, `point` and words: nothing is posted, in any mode.
    fn show(
        &mut self,
        c: &WireCommand,
        line: &Line,
        shown: Option<&Shown>,
        at: &mut Option<[f64; 2]>,
    ) -> Result<Value, String> {
        let map = shown.map(|s| s.map);
        let element = c.element.as_ref().and_then(|r| {
            let t = self.tables.iter().find(|t| t.id == r.table)?;
            Some((t.elements.iter().find(|e| e.n == Some(r.n))?, &t.map))
        });
        let points = c
            .line
            .trim_start()
            .get(..5)
            .is_some_and(|v| v.eq_ignore_ascii_case("point"));
        match line {
            _ if points && self.cfg.draw => {
                // Without a place it is for the brain's pointer lane.
                let Some((p, label)) = overlay::point(&c.line, map.as_ref(), element) else {
                    return Ok(json!({ "via": "noop" }));
                };
                *at = Some(p);
                self.happen(Happened::Point { at: p, label });
                Ok(json!({ "via": "overlay" }))
            }
            Line::Draw { line } if self.cfg.draw => {
                let drawing = overlay::read(line, map.as_ref(), element)?;
                if let (Drawing::Add(shape), Some(t)) = (&drawing, self.target()) {
                    let covers = shape.bounds();
                    if self.b.ax.secure_rects(t).iter().any(|r| overlay::overlap(*r, covers)) {
                        return Err("draw_secure_field: never over a password field".into());
                    }
                }
                self.happen(Happened::Draw(drawing));
                Ok(json!({ "via": "overlay" }))
            }
            _ => Ok(json!({ "via": "noop" })),
        }
    }

    fn system(&mut self, c: &WireCommand, action: &SystemAction) -> Result<Value, String> {
        if self.cfg.mode == Mode::DryRun {
            return Ok(json!({ "via": "dry-run", "planned": [c.line.trim()] }));
        }
        // The brain asks before these. One it did not ask about came from
        // somewhere else, so it does not run.
        let ask = action.always_asks() || (action.asks_first() && self.cfg.confirmations != Some(false));
        if ask && !self.approved.contains(&c.cmd_id) {
            return Err("bad_command: this needs the user's yes first".into());
        }
        match action {
            SystemAction::Timer { seconds, label } => {
                self.happen(Happened::Timer {
                    seconds: *seconds,
                    label: label.clone(),
                });
                let text = format!("Timer set for {}", lines::duration(*seconds));
                return Ok(json!({ "via": "system", "text": text }));
            }
            SystemAction::TimerCancel => {
                self.happen(Happened::TimerCancelled);
                return Ok(json!({ "via": "system", "text": "Timer cancelled" }));
            }
            _ => {}
        }
        let target = self.target().filter(|_| action.needs_window());
        let Some(system) = self.b.extras.system.as_mut() else {
            return Err("bad_command: this client has no system commands".into());
        };
        Ok(match system.run(action, target)? {
            Some(text) => json!({ "via": "system", "text": text }),
            None => json!({ "via": "system" }),
        })
    }

    /// `copy X Y W H`: the brain cut the picture out of the frame it names.
    fn copy(&mut self, c: &WireCommand) -> Result<Value, String> {
        if self.cfg.mode == Mode::DryRun {
            return Ok(json!({ "via": "dry-run", "planned": ["copy a picture"] }));
        }
        let Some(desktop) = self.b.extras.desktop.as_mut() else {
            return Err("bad_command: this client cannot copy pictures".into());
        };
        let png = c.image.as_ref().ok_or("bad_command: no picture came with the line")?;
        let png = data_encoding::BASE64
            .decode(png.png.as_bytes())
            .ok()
            .filter(|b| b.starts_with(PNG))
            .ok_or("bad_command: the picture is damaged")?;
        desktop.copy_image(&png)?;
        Ok(json!({ "via": "system", "text": "Copied the picture" }))
    }

    /// An app, folder or link opened: it is what is worked in next.
    fn opened(&mut self, outcome: Outcome) -> Result<Value, String> {
        let opened = match outcome {
            Outcome::Found(kind) => {
                return Ok(json!({ "via": "dry-run", "planned": ["open"], "open": kind.as_str() }));
            }
            Outcome::Opened(o) => o,
        };
        let mut name = opened.app.clone();
        if self.follows() {
            let app = match (opened.target, self.b.extras.desktop.as_mut()) {
                (Some(t), Some(d)) => {
                    let listed = d.apps().into_iter().find(|a| a.binding == t);
                    Some(listed.unwrap_or_else(|| AppRef {
                        binding: t,
                        name: opened.app.clone().unwrap_or_default(),
                        exe: String::new(),
                        title: String::new(),
                    }))
                }
                // Not known which app has it. In Drive it is the one that
                // came to the front; in Background none, rather than the one
                // used before.
                (None, Some(d)) if self.cfg.mode == Mode::Drive => d.front(),
                _ => None,
            };
            name = app.as_ref().map(|a| a.name.clone()).filter(|n| !n.is_empty()).or(name);
            self.work_in(app, false);
        }
        let mut observed = json!({ "via": "open", "open": opened.kind.as_str() });
        if let Some(name) = name {
            observed["opened_app"] = json!(name);
        }
        Ok(observed)
    }

    /// The OS user-input monitor, polled between brain messages and before
    /// every command.
    pub fn set_user_monitor(&mut self, monitor: UserMonitor) {
        self.monitor = Some(monitor);
    }

    /// Feed everything the user did since the last poll to the session.
    /// Returns the strongest decision (KillAll over Interrupt over Ignore).
    pub fn poll_user(&mut self) -> Result<Decision, String> {
        let events = match self.monitor.as_mut() {
            Some(m) => m(),
            None => return Ok(Decision::Ignore),
        };
        let mut strongest = Decision::Ignore;
        for e in events {
            match self.on_user_event(e)? {
                Decision::KillAll => strongest = Decision::KillAll,
                Decision::Interrupt if strongest == Decision::Ignore => strongest = Decision::Interrupt,
                _ => {}
            }
        }
        Ok(strongest)
    }

    /// `open "name"`: no input events. A session with a target app opens only
    /// that app (`Notepad` is `notepad.exe`). It runs on the opener's thread
    /// and `step` comes back for the result; a client without an opener says
    /// so instead of acknowledging the line.
    fn open(&mut self, c: &WireCommand, name: &str) -> Result<Value, String> {
        let app = |s: &str| s.trim().to_lowercase().trim_end_matches(".exe").to_string();
        if let CaptureScope::Private { name: target, .. } = &self.cfg.scope
            && app(name) != app(target)
        {
            return Err("off_target_app".into());
        }
        let dry = self.cfg.mode == Mode::DryRun;
        let Some(opener) = self.b.extras.launcher.as_mut() else {
            if dry {
                return Ok(json!({ "via": "dry-run", "planned": ["open"] }));
            }
            return Err("bad_command: this client cannot open apps or folders yet".into());
        };
        let job = if dry {
            opener.find(name)
        } else {
            opener.open(
                name,
                match self.cfg.mode {
                    Mode::Drive => Show::Must,
                    _ if self.cfg.raise => Show::Front,
                    _ => Show::Behind,
                },
            )
        };
        self.opening = Some(Opening {
            cmd_id: c.cmd_id.clone(),
            job,
        });
        Ok(Value::Null)
    }

    fn run_element(&mut self, c: &WireCommand, line: &Line, at: &mut Option<[f64; 2]>) -> Result<Value, String> {
        self.target().ok_or("no_target_app")?;
        let r = c.element.as_ref().ok_or("bad_command: element line without a table")?;
        let n = match line {
            Line::PressElement { n } | Line::TypeElement { n, .. } | Line::FocusElement { n } => *n,
            _ => unreachable!(),
        };
        if n != r.n {
            return Err("bad_command: element id differs from the table reference".into());
        }
        let table = self.tables.iter().find(|t| t.id == r.table).ok_or("stale_target")?;
        let target = table.of;
        let el = table.elements.iter().find(|e| e.n == Some(n)).cloned();
        let el = el.ok_or("stale_target")?;
        // Re-read: the element must still be there with the same role, name
        // and place. Places are compared in the frame the table was made for:
        // in a session that follows, the newest frame may show another app.
        let m = match self.follows() {
            true => table.map,
            false => self.frames.back().map(|s| s.map).ok_or("no_frame_mapping")?,
        };
        let tree = self.b.ax.tree(target, m.region, m.frame)?;
        let (now, _) = privacy::element_table(&tree, target, m.frame);
        let same = |e: &AxElement| {
            e.role == el.role
                && (
                    e.title.as_ref(),
                    e.label.as_ref(),
                    e.placeholder.as_ref(),
                    e.id.as_ref(),
                ) == (
                    el.title.as_ref(),
                    el.label.as_ref(),
                    el.placeholder.as_ref(),
                    el.id.as_ref(),
                )
                && (e.x - el.x).abs() <= 1
                && (e.y - el.y).abs() <= 1
                && (e.w - el.w).abs() <= 1
                && (e.h - el.h).abs() <= 1
        };
        let current = now.into_iter().find(same).ok_or("stale_target")?;
        let action = match line {
            Line::PressElement { .. } => AxAction::Press,
            Line::FocusElement { .. } => AxAction::Focus,
            Line::TypeElement { text, .. } => AxAction::Insert(text.clone()),
            _ => unreachable!(),
        };
        if current.enabled == Some(false) && action != AxAction::Focus {
            return Err("element_disabled".into());
        }
        // Background mode must not steal foreground focus (#747): a Focus
        // action (or Press on a text field, which focuses) is refused
        // recoverably so the planner can use coordinates or ask for Drive.
        // Dry-run above already planned it without posting anything.
        let field = match current.role.as_str() {
            "combobox" => !self.b.ax.opens_lists(),
            role => matches!(role, "field" | "document"),
        };
        let focuses = matches!(action, AxAction::Focus) || (matches!(action, AxAction::Press) && field);
        let centre = m.to_global(current.x + current.w / 2, current.y + current.h / 2);
        *at = centre.ok().map(|(x, y)| [x, y]);
        // The app the user is in has the keyboard already: moving the focus
        // inside it, as they asked, takes nothing from another app.
        let theirs = self.follows() && self.b.extras.desktop.as_mut().is_some_and(|d| d.has_keyboard(target));
        if self.cfg.mode == Mode::Background && focuses && !theirs {
            return Err(
                "background_focus: focusing would steal the foreground in Background mode; use coordinates or Drive mode"
                    .into(),
            );
        }
        let read_back = json!({ "role": current.role, "title": current.title, "label": current.label });
        if self.cfg.mode == Mode::DryRun {
            let verb = match action {
                AxAction::Press => "press",
                AxAction::Focus => "focus",
                AxAction::Insert(_) => "insert",
            };
            return Ok(json!({ "via": "dry-run", "planned": [format!("ax {verb} #{n}")], "element": read_back }));
        }
        let via = match self.b.ax.act(target, &current, &action) {
            Ok(via) => via,
            // Nothing to press or fill through accessibility: use its place
            // instead, as the Mac app does.
            Err(e) if self.follows() && NO_PATTERN.contains(&e.as_str()) => {
                if c.ax_only == Some(true) {
                    return Err("ax_focus_failed".into());
                }
                return self.at_centre(c, &current, &action, m, target);
            }
            Err(e) => return Err(e),
        };
        if self.cfg.mode == Mode::Drive {
            self.follow_front();
        }
        Ok(json!({ "via": via, "element": read_back }))
    }

    /// Click an element, and type into it, by its place.
    fn at_centre(
        &mut self,
        c: &WireCommand,
        el: &AxElement,
        action: &AxAction,
        m: Mapping,
        target: TargetBinding,
    ) -> Result<Value, String> {
        let click = Line::Click {
            x: el.x + el.w / 2,
            y: el.y + el.h / 2,
            button: lines::Button::Left,
            count: 1,
        };
        let mut events = plan::plan(&click, &m)?;
        if let AxAction::Insert(text) = action {
            events.push(plan::PlannedEvent::Sleep { ms: 120 }); // the click moves the focus first
            events.extend(plan::plan(&Line::Type { text: text.clone() }, &m)?);
        }
        // Whole-screen Drive posts real input, which needs no target.
        let target = (self.cfg.mode != Mode::Drive).then_some(target);
        self.post(c, &events, target)
    }

    /// Feed one user input event from the OS monitor. Esc twice stops the
    /// session for good; other user input NACKs what is in flight.
    ///
    /// Takeover follows the macOS client: it applies while commands are in
    /// flight or the agent holds a key or button, and not in background or
    /// guide mode (the user keeps working elsewhere there). Esc twice applies
    /// in every mode. Both let go of whatever the agent holds.
    pub fn on_user_event(&mut self, e: UserEvent) -> Result<Decision, String> {
        let interrupts = !matches!(self.cfg.mode, Mode::Background | Mode::Guide);
        let busy = interrupts && (!self.queue.is_empty() || !self.b.input.held().is_empty());
        let d = self.arbiter.observe(e, busy);
        match d {
            Decision::Ignore => {}
            Decision::Interrupt => self.nack(NackScope::UserInput)?,
            Decision::KillAll => self.stop()?,
        }
        Ok(d)
    }

    /// Stop everything, as Esc twice: nothing runs or is captured until
    /// `reset`, and nothing stays held.
    pub fn stop(&mut self) -> Result<(), String> {
        self.stopped = true;
        self.nack(NackScope::Escape)
    }

    /// Drop what is queued, let go of every key and tell the brain.
    fn nack(&mut self, scope: NackScope) -> Result<(), String> {
        let released = self.release_input();
        self.wake = None;
        self.opening = None;
        self.approved.clear();
        for r in std::mem::take(&mut self.asked) {
            let no = ConfirmReply {
                confirm_id: r.confirm_id,
                approved: false,
            };
            self.send(ev::CONFIRM_REPLY, &no)?;
        }
        let cmd_ids: Vec<String> = self.queue.drain(..).map(|c| c.cmd_id).collect();
        let at = self.now();
        self.finished.extend(cmd_ids.iter().map(|id| CommandResult {
            cmd_id: id.clone(),
            ok: false,
            at,
            error: Some("bad_command: interrupted by the user".into()),
            observed: None,
        }));
        let nack = InputNack {
            scope,
            cmd_ids,
            released,
        };
        self.send(ev::INPUT_NACK, &nack)?;
        self.send_results()
    }

    /// `client.state` with the pointer and held keys. `frontmost` is the
    /// frontmost app instance; only the target's name is ever sent.
    pub fn send_state(
        &mut self,
        held: Vec<String>,
        pointer: Point,
        frontmost: Option<TargetBinding>,
    ) -> Result<(), String> {
        let state = ClientState {
            held,
            frontmost_app: privacy::frontmost_for_wire(frontmost, &self.cfg.scope),
            pointer,
            drive_consent: (self.cfg.mode == Mode::Drive).then_some(self.cfg.drive_consent),
            ax_focus: None,
            frames_held: None,
            frames_held_since: None,
        };
        self.send(ev::CLIENT_STATE, &state)
    }

    /// The CLI prints these once at exit, after releasing input.
    pub fn refusal_hints(&self) -> impl Iterator<Item = String> + '_ {
        self.refusals.iter().map(|r| format!("{}: {}", r.cmd_id, r.hint))
    }
}

/// Exit, an error or a panic: never leave a key or button down.
impl<T: Transport> Drop for Client<T> {
    fn drop(&mut self) {
        let _ = self.release_input();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_refusal_hint_needs_one_unambiguous_input_family() {
        use crate::lines::parse;
        use crate::plan::plan;
        let m = Mapping {
            region: [0.0, 0.0, 10.0, 10.0],
            frame: [10, 10],
        };
        let planned = |l: &str| plan(&parse(l).unwrap(), &m).unwrap();
        assert_eq!(refusal_hint(&planned("click 1 1")), Some(POINTER_REFUSAL_HINT));
        assert_eq!(refusal_hint(&planned(r#"type "x""#)), Some(KEYBOARD_REFUSAL_HINT));
        assert_eq!(refusal_hint(&planned("press a")), Some(KEYBOARD_REFUSAL_HINT));
        assert_eq!(refusal_hint(&planned("wait 10")), None, "sleeps only");
        assert_eq!(refusal_hint(&[]), None, "nothing to post");
        let mixed = [planned("click 1 1"), planned("press a")].concat();
        assert_eq!(refusal_hint(&mixed), None, "both families: no guess");
    }
}
