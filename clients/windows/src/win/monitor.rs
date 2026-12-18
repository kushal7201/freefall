//! The user-input monitor: WH_KEYBOARD_LL and WH_MOUSE_LL on a thread of its
//! own with a message loop. A copy of every event goes to the session through
//! a channel, via [`crate::hooks`]: Esc twice stops everything; other user
//! input while the agent works takes over. The keyboard hook is also the
//! talk, open and stop key ([`Keys`]): it keeps the key of a chord from the
//! apps and lets everything else pass.
//!
//! Every key press and pointer move of the whole computer waits for these two
//! callbacks, and Windows drops a hook that takes about 300 ms. So the thread
//! runs before all others, owns everything it works with and waits for
//! nobody: what others want from it arrives as a message.

use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use freefall_client_core::hotkey::{Chords, KeyAction, KeyEvent, Keys, Verdict};
use freefall_client_core::safety::{EVENT_TAG, UserEvent, UserEventKind};
use windows::Win32::Foundation::{HINSTANCE, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::SystemInformation::GetTickCount;
use windows::Win32::System::Threading::{
    GetCurrentThread, GetCurrentThreadId, SetThreadPriority, THREAD_PRIORITY_TIME_CRITICAL,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, GetLastInputInfo, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBD_EVENT_FLAGS, KEYBDINPUT, KEYEVENTF_KEYUP,
    LASTINPUTINFO, SendInput, VIRTUAL_KEY,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, DispatchMessageW, GetCursorPos, GetMessageW, HC_ACTION, HHOOK, KBDLLHOOKSTRUCT, KillTimer, MSG,
    MSLLHOOKSTRUCT, PM_NOREMOVE, PeekMessageW, PostThreadMessageW, SetTimer, SetWindowsHookExW, TranslateMessage,
    UnhookWindowsHookEx, WH_KEYBOARD_LL, WH_MOUSE_LL, WM_APP, WM_QUIT, WM_TIMER,
};

use crate::hooks::{self, Health, Pumped};
use crate::keys::EXTRA_INFO;

/// How often a held talk key is looked at: a release the hooks never saw must
/// not leave the microphone open.
const WATCH_MS: u32 = 100;
/// How often the hooks are checked.
const HEALTH_MS: u32 = 2_000;
/// While a key that was kept from the apps is held, input the hooks did not
/// see means that its release may have been missed too.
const BLIND_MS: u32 = 250;
/// Pointer moves nobody asked for are dropped beyond this many events. Key
/// and button presses are always kept.
const MAX_WAITING: usize = 10_000;
/// A key without a meaning in any app, the one AutoHotkey uses for the same.
const VK_MASK: u16 = 0xE8;

/// Set when GetMessageW fails on the hook thread (the hooks are gone).
static LOST: AtomicBool = AtomicBool::new(false);
static CLOCK: OnceLock<Instant> = OnceLock::new();

/// Seconds on the clock of every event this monitor reports.
pub fn now() -> f64 {
    CLOCK.get_or_init(Instant::now).elapsed().as_secs_f64()
}

/// Key or button presses and scrolls by the user (not the agent's own
/// tagged input), counted on the hook thread. Drive mode reads it between
/// typed characters to stop a long line at once (`keys::TypingWatch`); the
/// events still go to the session, which decides Esc twice or a takeover.
static USER_INPUT: AtomicU64 = AtomicU64::new(0);

/// The user-input count; `u64::MAX` once the hooks are lost (Esc twice can
/// no longer be seen, so typing stops).
pub fn user_input_count() -> u64 {
    if LOST.load(Ordering::SeqCst) {
        return u64::MAX;
    }
    USER_INPUT.load(Ordering::SeqCst)
}

/// The count when the user last asked or answered Freefall.
static ASKED: AtomicU64 = AtomicU64::new(0);

/// The user asks or answers Freefall now.
pub fn asked_now() {
    ASKED.store(USER_INPUT.load(Ordering::SeqCst), Ordering::SeqCst);
}

/// The user has pressed no key or button since: they wait for what they asked
/// for, so a window may come to the front.
pub fn waits() -> bool {
    user_input_count() == ASKED.load(Ordering::SeqCst)
}

fn tick() -> u32 {
    // SAFETY: a plain read.
    unsafe { GetTickCount() }
}

/// What Windows believes about a key. A press a hook kept from the apps never
/// gets that far.
fn is_down(vk: u32) -> bool {
    // SAFETY: GetAsyncKeyState only reads key state.
    unsafe { GetAsyncKeyState(vk as i32) < 0 }
}

/// Input of this session the hooks did not see, in ms since they last did.
fn unseen_ms(seen: u32) -> u32 {
    let mut last = LASTINPUTINFO {
        cbSize: size_of::<LASTINPUTINFO>() as u32,
        dwTime: 0,
    };
    // SAFETY: a sized struct to fill in.
    match unsafe { GetLastInputInfo(&mut last) }.as_bool() {
        true => hooks::unseen_ms(last.dwTime, seen),
        false => 0,
    }
}

/// Press and let go of [`VK_MASK`], in one call and tagged as ours. It is a
/// key of its own: Win and Ctrl are not touched, so they cannot get stuck.
fn send_mask() {
    let key = |flags| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: VIRTUAL_KEY(VK_MASK),
                wScan: 0,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: EXTRA_INFO,
            },
        },
    };
    // SAFETY: two initialized keyboard records.
    unsafe {
        SendInput(
            &[key(KEYBD_EVENT_FLAGS(0)), key(KEYEVENTF_KEYUP)],
            size_of::<INPUT>() as i32,
        )
    };
}

enum Command {
    Keys(Chords),
    Listen(Sender<KeyEvent>),
}

/// What the two callbacks work with. It lives on the hook thread only.
struct State {
    keys: Keys,
    listener: Option<Sender<KeyEvent>>,
    events: Sender<UserEvent>,
    /// Events nobody has drained yet.
    waiting: Arc<AtomicUsize>,
    /// The tick of the last event either hook saw.
    seen: u32,
    /// The timer that watches a held talk key; 0: none.
    watch: usize,
}

thread_local! {
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
}

fn state<T>(f: impl FnOnce(&mut State) -> T) -> Option<T> {
    STATE.with(|s| s.try_borrow_mut().ok()?.as_mut().map(f))
}

impl State {
    fn key(&mut self, message: u32, k: &KBDLLHOOKSTRUCT) -> Verdict {
        self.seen = tick();
        let t = now();
        let event = match hooks::keyboard(message, k.vkCode, k.dwExtraInfo, t) {
            Some(e) if !hooks::altgr_shadow(k.scanCode) => e,
            _ => return Verdict::default(),
        };
        let down = matches!(event.kind, UserEventKind::KeyDown { .. });
        let at = hooks::happened(t, self.seen, k.time);
        let verdict = self.keys.feed(k.vkCode, down, at, event.tag == EVENT_TAG, &is_down);
        self.tell(&verdict.actions, at);
        if !verdict.chord {
            self.forward(event);
        }
        verdict
    }

    fn mouse(&mut self, message: u32, m: &MSLLHOOKSTRUCT) {
        self.seen = tick();
        let Some(event) = hooks::mouse(message, m.dwExtraInfo, now()) else {
            return;
        };
        if hooks::counts_as_user_input(&event)
            && let Some(action) = self.keys.pointer(event.t)
        {
            self.tell(&[action], event.t);
        }
        self.forward(event);
    }

    fn forward(&self, event: UserEvent) {
        if hooks::counts_as_user_input(&event) {
            USER_INPUT.fetch_add(1, Ordering::SeqCst);
        }
        if event.kind == UserEventKind::MouseMove && self.waiting.load(Ordering::Relaxed) >= MAX_WAITING {
            return;
        }
        self.waiting.fetch_add(1, Ordering::Relaxed);
        let _ = self.events.send(event);
    }

    fn tell(&mut self, actions: &[KeyAction], t: f64) {
        for &action in actions {
            if let Some(listener) = &self.listener {
                let _ = listener.send(KeyEvent { action, t });
            }
        }
        // SAFETY: a timer of this thread, without a window or a callback: it
        // comes as a message to the loop below.
        unsafe {
            if self.keys.talking() && self.watch == 0 {
                self.watch = SetTimer(None, 0, WATCH_MS, None);
            } else if !self.keys.talking() && self.watch != 0 {
                let _ = KillTimer(None, self.watch);
                self.watch = 0;
            }
        }
    }

    /// Is the talk key still held?
    fn check_talk(&mut self) {
        if !self.keys.talking() {
            return;
        }
        let mut at = POINT::default();
        // SAFETY: a plain read. It fails while the lock screen or a question
        // of Windows (UAC) has the keyboard.
        let elsewhere = unsafe { GetCursorPos(&mut at) }.is_err();
        let blind = elsewhere || unseen_ms(self.seen) > BLIND_MS;
        let t = now();
        let actions = self.keys.watch(t, blind, &is_down);
        self.tell(&actions, t);
    }

    fn obey(&mut self, command: Command) {
        match command {
            Command::Listen(listener) => self.listener = Some(listener),
            Command::Keys(chords) => {
                let t = now();
                let cancelled = self.keys.set(chords, t, &is_down);
                self.tell(cancelled.as_slice(), t);
            }
        }
    }
}

unsafe extern "system" fn keyboard(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        // SAFETY: for HC_ACTION, lparam points to a KBDLLHOOKSTRUCT.
        let k = unsafe { &*(lparam.0 as *const KBDLLHOOKSTRUCT) };
        let verdict = state(|s| s.key(wparam.0 as u32, k)).unwrap_or_default();
        if verdict.mask {
            // Goes through this hook too, before the event at hand goes on.
            send_mask();
        }
        if verdict.swallow {
            return LRESULT(1);
        }
    }
    // SAFETY: pass the event on.
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

unsafe extern "system" fn mouse(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        // SAFETY: for HC_ACTION, lparam points to an MSLLHOOKSTRUCT.
        let m = unsafe { &*(lparam.0 as *const MSLLHOOKSTRUCT) };
        state(|s| s.mouse(wparam.0 as u32, m));
    }
    // SAFETY: as above; pointer events are never kept.
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

/// Both hooks of this thread. They come off when this is dropped.
struct Hooks([HHOOK; 2]);

impl Hooks {
    fn install() -> Option<Hooks> {
        // SAFETY: the callbacks live as long as the program, and this thread
        // runs the message loop they need.
        unsafe {
            let module = GetModuleHandleW(None).ok().map(|m| HINSTANCE(m.0));
            let keyboard = SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard), module, 0).ok()?;
            match SetWindowsHookExW(WH_MOUSE_LL, Some(mouse), module, 0) {
                Ok(mouse) => Some(Hooks([keyboard, mouse])),
                Err(_) => {
                    let _ = UnhookWindowsHookEx(keyboard);
                    None
                }
            }
        }
    }
}

impl Drop for Hooks {
    fn drop(&mut self) {
        for hook in self.0 {
            // SAFETY: a hook of this thread. Windows may have taken it away.
            let _ = unsafe { UnhookWindowsHookEx(hook) };
        }
    }
}

/// The hook thread, from its first to its last moment.
fn run(new: State, commands: &Receiver<Command>, ready: &Sender<Result<u32, String>>) {
    let mut msg = MSG::default();
    // SAFETY: both change this thread only. The priority: all input waits for
    // this thread, also while a model keeps every core busy. The peek gives
    // the thread its message queue before anybody posts to it.
    unsafe {
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL);
        let _ = PeekMessageW(&mut msg, None, 0, 0, PM_NOREMOVE);
    }
    STATE.with(|s| *s.borrow_mut() = Some(new));
    let Some(mut installed) = Hooks::install() else {
        let _ = ready.send(Err("monitor: cannot install the low-level hooks".into()));
        return;
    };
    // SAFETY: a timer of this thread, see `State::tell`.
    let health_timer = unsafe { SetTimer(None, 0, HEALTH_MS, None) };
    let mut health = Health::default();
    // SAFETY: a plain read.
    let _ = ready.send(Ok(unsafe { GetCurrentThreadId() }));
    loop {
        // SAFETY: the message belongs to this loop.
        match hooks::pumped(unsafe { GetMessageW(&mut msg, None, 0, 0) }.0) {
            Pumped::Message if msg.message == WM_APP => {
                for command in commands.try_iter() {
                    state(|s| s.obey(command));
                }
            }
            Pumped::Message if msg.message == WM_TIMER => {
                state(State::check_talk);
                if msg.wParam.0 == health_timer
                    && health.reinstall(state(|s| unseen_ms(s.seen)).unwrap_or(0), now())
                    && let Some(fresh) = Hooks::install()
                {
                    // The callbacks run only inside GetMessageW, so no event
                    // meets both pairs, and none meets neither.
                    installed = fresh;
                }
            }
            // SAFETY: a message GetMessageW filled in.
            Pumped::Message => unsafe {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            },
            Pumped::Quit => break,
            Pumped::Failed => {
                // Never spin on -1: end the loop and stop the session.
                LOST.store(true, Ordering::SeqCst);
                break;
            }
        }
    }
    drop(installed);
    // Nobody sees the talk key go up from here on.
    state(|s| {
        if s.keys.talking() {
            s.keys = Keys::default();
            s.tell(&[KeyAction::TalkUp], now());
        }
    });
}

pub struct Monitor {
    rx: Receiver<UserEvent>,
    waiting: Arc<AtomicUsize>,
    commands: Sender<Command>,
    thread: u32,
}

impl Monitor {
    /// Install both hooks. One monitor per process. No keys are set yet:
    /// [`Monitor::set_keys`].
    pub fn start() -> Result<Monitor, String> {
        let (events, rx) = channel();
        let (commands, orders) = channel();
        let waiting = Arc::new(AtomicUsize::new(0));
        let new = State {
            keys: Keys::default(),
            listener: None,
            events,
            waiting: waiting.clone(),
            seen: tick(),
            watch: 0,
        };
        now();
        let (ready_tx, ready_rx) = channel();
        std::thread::Builder::new()
            .name("freefall-input-monitor".into())
            .spawn(move || run(new, &orders, &ready_tx))
            .map_err(|e| format!("monitor: {e}"))?;
        let thread = ready_rx
            .recv_timeout(Duration::from_secs(5))
            .map_err(|_| "monitor: hook thread did not start")??;
        // An earlier monitor may have lost its hooks: these work.
        LOST.store(false, Ordering::SeqCst);
        Ok(Monitor {
            rx,
            waiting,
            commands,
            thread,
        })
    }

    /// Use these talk, open and stop keys from now on. At any time; the same
    /// ones again change nothing, also while one is held.
    pub fn set_keys(&self, chords: Chords) {
        self.command(Command::Keys(chords));
    }

    /// What the talk, open and stop keys do from now on, each with its time
    /// on the clock of [`now`]. A later call takes over from an earlier one.
    /// The channel closes when the monitor is gone; a talk key that was held
    /// is reported as let go first.
    pub fn key_events(&self) -> Receiver<KeyEvent> {
        let (tx, rx) = channel();
        self.command(Command::Listen(tx));
        rx
    }

    fn command(&self, command: Command) {
        if self.commands.send(command).is_ok() {
            // SAFETY: wakes the hook thread's message loop.
            let _ = unsafe { PostThreadMessageW(self.thread, WM_APP, WPARAM(0), LPARAM(0)) };
        }
    }

    /// Everything the user did since the last call, without the keys of
    /// Freefall's own chords. If the hook thread died, Esc twice can no longer
    /// be seen: report it as pressed (fail-safe).
    pub fn drain(&self) -> Vec<UserEvent> {
        let mut events: Vec<UserEvent> = self.rx.try_iter().collect();
        self.waiting.fetch_sub(events.len(), Ordering::Relaxed);
        if LOST.swap(false, Ordering::SeqCst) {
            events.extend(hooks::hooks_lost(now()));
        }
        events
    }
}

impl Drop for Monitor {
    fn drop(&mut self) {
        // SAFETY: ends the hook thread's message loop; it unhooks itself.
        unsafe {
            let _ = PostThreadMessageW(self.thread, WM_QUIT, WPARAM(0), LPARAM(0));
        }
    }
}
