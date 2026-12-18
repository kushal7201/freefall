//! Input. Background mode: for the bound target only, checked against its pid
//! and start time; the pointer never moves. Keys are real ones while the
//! target is in front, as every app takes them; else, like clicks, messages
//! posted to its window (the one under the point, or its focused one).
//! Drive mode: SendInput records tagged with EVENT_TAG in dwExtraInfo,
//! refused while the user holds a modifier (keys the agent holds aside), kept
//! on the target's window in Private mode; what the agent holds is tracked
//! and released (`keys::drive`, `Input::release_all`).

use std::time::{Duration, Instant};

use freefall_client_core::backend::Input;
use freefall_client_core::plan::{Held, PlannedEvent};
use freefall_client_core::privacy::TargetBinding;
use freefall_client_core::protocol::Mode;
use windows::Win32::Foundation::{HWND, LPARAM, POINT, WPARAM};
use windows::Win32::Graphics::Gdi::ScreenToClient;
use windows::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, GetKeyboardLayout, GetKeyboardState, HKL, INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE,
    KEYBD_EVENT_FLAGS, KEYBDINPUT, MAPVK_VK_TO_VSC, MOUSE_EVENT_FLAGS, MOUSEINPUT, MapVirtualKeyW, SendInput,
    SetKeyboardState, VIRTUAL_KEY, VkKeyScanExW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GUITHREADINFO, GetCursorPos, GetForegroundWindow, GetGUIThreadInfo, GetSystemMetrics, GetWindowThreadProcessId,
    IsGUIThread, PostMessageW, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN,
    WindowFromPoint,
};

use super::{desktop, monitor, probe};
use crate::background::{self, Msg};
use crate::keys::{self, EXTRA_INFO, Record};
use crate::winlist;

/// Holds what the agent holds down in drive mode, so the modifier guard
/// skips it and `release_all` lets go of it.
#[derive(Default)]
pub struct WinInput {
    /// Freefall's own processes: while one of their windows is in front, the
    /// user works in no other app.
    own: Vec<u32>,
    held: Held,
    /// The layout the keys in `held` went down with (public #1561).
    held_layout: keys::HeldLayout<HKL>,
}

fn err(what: &'static str) -> impl Fn(windows::core::Error) -> String {
    move |e| format!("input: {what}: {e}")
}

/// The window is the bound instance's (same pid, same start time), also the
/// frame that Windows draws around a Store app.
fn owned_by(h: HWND, target: TargetBinding) -> bool {
    let its = |h| probe::pid_of(h) == target.pid || probe::owner_of(h).0 == target.pid;
    !h.0.is_null() && its(h) && probe::start_time(target.pid) == Some(target.start_time)
}

/// The app's thread shares its keyboard state with this one for a moment: a
/// shortcut posted to it then finds its modifiers down, and no other app does.
struct Joined {
    window: HWND,
    mine: u32,
    theirs: u32,
    before: [u8; 256],
}

impl Joined {
    fn to(window: HWND) -> Result<Joined, String> {
        const BUSY: &str = "bad_command: the app is busy and takes no shortcuts now";
        // Joining a thread that hangs would hang this one too.
        if !probe::answers(window, 500) {
            return Err(BUSY.into());
        }
        // SAFETY: the two threads are joined here and parted in `drop`;
        // IsGUIThread gives this one the queue it needs; plain buffers.
        unsafe {
            let (mine, theirs) = (GetCurrentThreadId(), GetWindowThreadProcessId(window, None));
            let _ = IsGUIThread(true);
            if theirs == 0 || theirs == mine || !AttachThreadInput(mine, theirs, true).as_bool() {
                return Err(BUSY.into());
            }
            let mut joined = Joined {
                window,
                mine,
                theirs,
                before: [0; 256],
            };
            GetKeyboardState(&mut joined.before).map_err(err("keys"))?;
            Ok(joined)
        }
    }

    fn hold(&self, vks: &[u16]) -> Result<(), String> {
        // SAFETY: a full table of key states, of this thread and the app's.
        unsafe { SetKeyboardState(&background::key_state(&self.before, vks)) }.map_err(err("keys"))
    }

    /// Wait until the app took `posted` messages. It answers an empty one only
    /// between two of them, so it answers once more than there are.
    fn taken(&self, posted: usize) {
        for _ in 0..=posted {
            probe::answers(self.window, 300);
            std::thread::sleep(Duration::from_millis(8));
        }
    }
}

impl Drop for Joined {
    fn drop(&mut self) {
        // SAFETY: gives back what `to` took.
        unsafe {
            let _ = SetKeyboardState(&self.before);
            let _ = AttachThreadInput(self.mine, self.theirs, false);
        }
    }
}

/// The target's control that takes keys: the thread's focus window; when
/// that is null (the app is in the background, so Windows reports no
/// focus), the caret's window, then the thread's active window, then the
/// topmost window. Each candidate must belong to the target.
fn focus_window(target: TargetBinding) -> Result<HWND, String> {
    let windows = probe::windows();
    let top = winlist::paint_order(&windows, target)
        .last()
        .map(|(h, _)| probe::hwnd(*h))
        .ok_or("off_target_window")?;
    // A Store app's input thread is its CoreWindow's, not the frame host's.
    let top = probe::hwnd(probe::owner_of(top).1);
    // SAFETY: plain queries on a window of the target.
    unsafe {
        let thread = GetWindowThreadProcessId(top, None);
        let mut gui = GUITHREADINFO {
            cbSize: size_of::<GUITHREADINFO>() as u32,
            ..Default::default()
        };
        let candidates = if GetGUIThreadInfo(thread, &mut gui).is_ok() {
            [gui.hwndFocus, gui.hwndCaret, gui.hwndActive].map(|h| h.0 as isize)
        } else {
            [0; 3]
        };
        let h = probe::hwnd(winlist::first_window(&candidates, top.0 as isize));
        if !owned_by(h, target) {
            return Err("off_target_window".into());
        }
        Ok(h)
    }
}

fn post(h: HWND, msg: u32, wparam: usize, lparam: isize) -> Result<(), String> {
    // SAFETY: PostMessageW copies the values; the window was checked to be the target's.
    unsafe { PostMessageW(Some(h), msg, WPARAM(wparam), LPARAM(lparam)) }.map_err(err("post"))
}

fn background(events: &[PlannedEvent], target: TargetBinding) -> Result<&'static str, String> {
    let msgs = background::messages(events)?;
    let mut focus: Option<HWND> = None;
    let mut joined: Option<Joined> = None;
    let mut posted = 0; // keys since the modifiers changed
    for m in msgs {
        match m {
            Msg::Mouse { msg, x, y, wparam } => {
                let screen = POINT {
                    x: x.floor() as i32,
                    y: y.floor() as i32,
                };
                // SAFETY: plain queries; the result is checked before use.
                let h = unsafe { WindowFromPoint(screen) };
                if !owned_by(h, target) {
                    return Err("off_target_window".into());
                }
                let mut client = screen;
                // SAFETY: valid window and out pointer.
                unsafe {
                    let _ = ScreenToClient(h, &mut client);
                }
                post(h, msg, wparam, background::point_lparam(client.x, client.y))?;
            }
            Msg::Wheel { msg, x, y, delta } => {
                let screen = POINT {
                    x: x.floor() as i32,
                    y: y.floor() as i32,
                };
                // SAFETY: as above.
                let h = unsafe { WindowFromPoint(screen) };
                if !owned_by(h, target) {
                    return Err("off_target_window".into());
                }
                post(
                    h,
                    msg,
                    ((delta as u16) as usize) << 16,
                    background::point_lparam(screen.x, screen.y),
                )?;
            }
            Msg::Key { .. } | Msg::LayoutKey { .. } => {
                let h = match focus {
                    Some(h) => h,
                    None => *focus.insert(focus_window(target)?),
                };
                let (msg, vk, alt) = match m {
                    Msg::Key { msg, vk, alt } => (msg, vk, alt),
                    Msg::LayoutKey { msg, c, alt } => (msg, layout_key(h, c)?, alt),
                    _ => unreachable!(),
                };
                // SAFETY: a pure mapping call.
                let scan = unsafe { MapVirtualKeyW(vk as u32, MAPVK_VK_TO_VSC) };
                let extended = keys::EXTENDED_VKS.contains(&vk);
                post(h, msg, vk as usize, background::key_lparam(msg, scan, extended, alt))?;
                posted += 1;
            }
            Msg::Held { vks } => {
                let h = match focus {
                    Some(h) => h,
                    None => *focus.insert(focus_window(target)?),
                };
                if joined.is_none() && vks.is_empty() {
                    continue;
                }
                let joined = match &joined {
                    Some(j) => j,
                    None => joined.insert(Joined::to(h)?),
                };
                if posted > 0 {
                    joined.taken(std::mem::take(&mut posted));
                }
                joined.hold(&vks)?;
            }
            Msg::Char { unit } => {
                let h = match focus {
                    Some(h) => h,
                    None => *focus.insert(focus_window(target)?),
                };
                post(h, background::WM_CHAR, unit as usize, 1)?;
            }
            Msg::Sleep { ms } => std::thread::sleep(Duration::from_millis(ms)),
        }
    }
    Ok("pid-events")
}

/// The key that gives `c` on the keyboard layout of the window, when it needs
/// no other key for it.
fn layout_key(h: HWND, c: char) -> Result<u16, String> {
    // SAFETY: plain reads of the window's thread and its layout.
    let layout = unsafe { GetKeyboardLayout(GetWindowThreadProcessId(h, None)) };
    match layout_fn(layout)(c) {
        Some(found) if found >= 0 && found >> 8 == 0 => Ok(found as u16 & 0xFF),
        _ => Err(format!("bad_command: this keyboard has no single key for {c}")),
    }
}

fn input(r: &Record) -> Option<INPUT> {
    Some(match *r {
        Record::Mouse { dx, dy, data, flags } => INPUT {
            r#type: INPUT_MOUSE,
            Anonymous: INPUT_0 {
                mi: MOUSEINPUT {
                    dx,
                    dy,
                    mouseData: data as u32,
                    dwFlags: MOUSE_EVENT_FLAGS(flags),
                    time: 0,
                    dwExtraInfo: EXTRA_INFO,
                },
            },
        },
        Record::Key { vk, scan, flags } => INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: VIRTUAL_KEY(vk),
                    wScan: scan,
                    dwFlags: KEYBD_EVENT_FLAGS(flags),
                    time: 0,
                    dwExtraInfo: EXTRA_INFO,
                },
            },
        },
        Record::Sleep { .. } => return None,
    })
}

/// One SendInput call; returns how many records Windows accepted.
fn send(records: &[Record]) -> usize {
    let inputs: Vec<INPUT> = records.iter().filter_map(input).collect();
    if inputs.is_empty() {
        return records.len();
    }
    // SAFETY: a slice of fully initialized INPUT records.
    unsafe { SendInput(&inputs, size_of::<INPUT>() as i32) as usize }
}

/// The virtual screen and the foreground thread's keyboard layout.
fn screen_and_layout() -> (keys::VirtualScreen, HKL) {
    // SAFETY: system metrics and the foreground thread's layout are plain reads.
    unsafe {
        let screen = [
            GetSystemMetrics(SM_XVIRTUALSCREEN),
            GetSystemMetrics(SM_YVIRTUALSCREEN),
            GetSystemMetrics(SM_CXVIRTUALSCREEN),
            GetSystemMetrics(SM_CYVIRTUALSCREEN),
        ];
        let thread = GetWindowThreadProcessId(GetForegroundWindow(), None);
        (screen, GetKeyboardLayout(thread))
    }
}

fn layout_fn(layout: HKL) -> impl Fn(char) -> Option<i16> {
    move |c| {
        let mut units = [0u16; 2];
        // SAFETY: VkKeyScanExW is a pure lookup in the layout.
        (c.encode_utf16(&mut units).len() == 1).then(|| unsafe { VkKeyScanExW(units[0], layout) })
    }
}

impl WinInput {
    /// `own`: the process ids of Freefall itself.
    pub fn new(own: &[u32]) -> WinInput {
        WinInput {
            own: own.to_vec(),
            ..Default::default()
        }
    }

    /// Background: the target has the keyboard, so real keys go to it and to
    /// nothing else. It may come forward for them while Freefall's own window
    /// is in front, where nobody works in another app; so may an app that
    /// reads only the real keyboard, when the user waits for what they asked.
    fn at_the_keyboard(&self, target: TargetBinding) -> Result<bool, String> {
        // SAFETY: a plain query; null while the focus is moving.
        let front = unsafe { GetForegroundWindow() };
        if desktop::is_of(front, target) {
            return Ok(true);
        }
        let ours = !front.is_invalid() && self.own.contains(&probe::pid_of(front));
        let only_real = desktop::needs_real_keys(target);
        if (ours || only_real && monitor::waits()) && desktop::raise(target) {
            return Ok(true);
        }
        match only_real {
            true => Err("bad_command: this app takes keys only while it is in front. Click it, then ask again".into()),
            false => Ok(false),
        }
    }

    fn drive(&mut self, events: &[PlannedEvent], target: Option<TargetBinding>) -> Result<&'static str, String> {
        // SAFETY: GetAsyncKeyState only reads key state.
        keys::modifier_guard(
            &|vk| unsafe { GetAsyncKeyState(vk as i32) } < 0,
            &keys::held_vks(&self.held),
        )?;
        if let Some(target) = target {
            // Private mode: the pointer and the keys stay on the bound app,
            // as in background mode. Checked before anything is sent.
            let mut cursor = POINT::default();
            // SAFETY: plain reads; results are checked before use.
            let (cursor, front) = unsafe {
                let _ = GetCursorPos(&mut cursor);
                (cursor, GetForegroundWindow())
            };
            let on_target = |x: f64, y: f64| {
                // SAFETY: a plain query; the window is checked against the target.
                owned_by(
                    unsafe {
                        WindowFromPoint(POINT {
                            x: x.floor() as i32,
                            y: y.floor() as i32,
                        })
                    },
                    target,
                )
            };
            keys::require_on_target(
                events,
                (cursor.x as f64, cursor.y as f64),
                &on_target,
                owned_by(front, target),
            )?;
        }
        let (screen, front_layout) = screen_and_layout();
        let layout = self.held_layout.for_batch(front_layout);
        // Checked again before each typed character after the first (#939
        // review): Esc, a takeover, a held modifier or another window in
        // front stops the line within one pause.
        let user_input = monitor::user_input_count;
        // SAFETY: GetAsyncKeyState only reads key state.
        let modifiers =
            |held: &Held| keys::modifier_guard(&|vk| unsafe { GetAsyncKeyState(vk as i32) } < 0, &keys::held_vks(held));
        // SAFETY: a plain read.
        let front = || unsafe { GetForegroundWindow() }.0 as isize;
        let on_target = |w: isize| target.is_none_or(|t| owned_by(HWND(w as *mut _), t));
        let mut watch = keys::TypingWatch::new(&user_input, &modifiers, &front, &on_target);
        let driven = keys::drive(
            events,
            screen,
            &layout_fn(layout),
            &mut self.held,
            &mut send,
            &mut |ms| std::thread::sleep(Duration::from_millis(ms)),
            &mut |ms, held| {
                std::thread::sleep(Duration::from_millis(ms));
                watch.check(held)
            },
        );
        self.held_layout.after_batch(&self.held, layout);
        driven?;
        Ok("hid-events")
    }
}

impl Input for WinInput {
    fn name(&self) -> &'static str {
        "win32"
    }

    fn post(
        &mut self,
        events: &[PlannedEvent],
        mode: Mode,
        target: Option<TargetBinding>,
    ) -> Result<&'static str, String> {
        match mode {
            Mode::Background => {
                let target = target.ok_or("no_target_app")?;
                if background::only_keys(events) {
                    background::for_the_app(events)?;
                    if self.at_the_keyboard(target)? {
                        let_go_first();
                        return self.drive(events, Some(target));
                    }
                }
                background(events, target)
            }
            Mode::Drive => self.drive(events, target),
            Mode::DryRun | Mode::Guide => Err("bad_command: nothing is posted in this mode".into()),
        }
    }

    fn held(&self) -> Vec<String> {
        self.held.names()
    }

    fn release_all(&mut self) -> Result<Vec<String>, String> {
        self.release_with(keys::release_records)
    }

    fn let_go(&mut self) -> Result<Vec<String>, String> {
        self.release_with(keys::let_go_records)
    }
}

/// The user still has the talk key down: a moment for them to let go.
fn let_go_first() {
    let end = Instant::now() + Duration::from_secs(1);
    // SAFETY: GetAsyncKeyState only reads key state.
    let down = || {
        keys::MODIFIER_VKS
            .iter()
            .any(|&vk| unsafe { GetAsyncKeyState(vk as i32) } < 0)
    };
    while down() && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(15));
    }
}

type Records = fn(&Held, keys::VirtualScreen, &dyn Fn(char) -> Option<i16>) -> Vec<keys::Record>;

impl WinInput {
    fn release_with(&mut self, records_for: Records) -> Result<Vec<String>, String> {
        if self.held.is_empty() {
            return Ok(Vec::new());
        }
        let names = self.held.names();
        let (screen, front_layout) = screen_and_layout();
        let layout = self.held_layout.for_release(front_layout);
        let records = records_for(&self.held, screen, &layout_fn(layout));
        // Forget them either way: retrying a blocked release would only repeat.
        self.held.clear();
        if send(&records) < records.len() {
            return Err(format!("input: Windows blocked releasing {}", names.join(", ")));
        }
        Ok(names)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::{Receiver, channel};
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, VK_CONTROL, VK_MENU, VK_SHIFT};
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DestroyWindow, DispatchMessageW, GetMessageW, MSG, WINDOW_EX_STYLE, WINDOW_STYLE, WM_APP,
    };
    use windows::core::w;

    /// (message, key, Ctrl, Shift, Alt) of every key message.
    type Seen = (u32, usize, bool, bool, bool);

    /// An app in the back: a hidden window with a thread and a message loop of
    /// its own, which looks at the modifiers as any program does.
    fn app_in_the_back() -> (HWND, Receiver<Seen>) {
        let (tx, seen) = channel();
        let (ready, window) = channel();
        std::thread::spawn(move || {
            // SAFETY: the window and its messages belong to this thread.
            unsafe {
                let none = WINDOW_EX_STYLE::default();
                let h = CreateWindowExW(
                    none,
                    w!("Static"),
                    w!(""),
                    WINDOW_STYLE::default(),
                    0,
                    0,
                    9,
                    9,
                    None,
                    None,
                    None,
                    None,
                )
                .unwrap();
                ready.send(h.0 as isize).unwrap();
                let mut m = MSG::default();
                while GetMessageW(&mut m, None, 0, 0).as_bool() && m.message != WM_APP {
                    if (background::WM_KEYDOWN..=background::WM_SYSKEYUP).contains(&m.message) {
                        let down = |vk: VIRTUAL_KEY| GetKeyState(vk.0 as i32) < 0;
                        let _ = tx.send((m.message, m.wParam.0, down(VK_CONTROL), down(VK_SHIFT), down(VK_MENU)));
                    }
                    DispatchMessageW(&m);
                }
                let _ = DestroyWindow(h);
            }
        });
        (HWND(window.recv().unwrap() as *mut _), seen)
    }

    #[test]
    fn a_shortcut_posted_to_an_app_in_the_back_finds_its_modifiers_down() {
        let (h, seen) = app_in_the_back();
        let key = |msg, vk: u16| post(h, msg, vk as usize, background::key_lparam(msg, 0, false, false)).unwrap();
        let joined = Joined::to(h).unwrap();
        joined.hold(&[0xA2, 0xA0]).unwrap(); // Ctrl and Shift
        key(background::WM_KEYDOWN, b'S' as u16);
        key(background::WM_KEYUP, b'S' as u16);
        joined.taken(2);
        joined.hold(&[0xA4]).unwrap(); // Alt
        key(background::WM_SYSKEYDOWN, b'F' as u16);
        joined.taken(1);
        joined.hold(&[]).unwrap();
        key(background::WM_KEYDOWN, b'A' as u16);
        joined.taken(1);
        drop(joined);
        post(h, WM_APP, 0, 0).unwrap();
        assert_eq!(
            seen.iter().collect::<Vec<_>>(),
            [
                (background::WM_KEYDOWN, b'S' as usize, true, true, false),
                (background::WM_KEYUP, b'S' as usize, true, true, false),
                (background::WM_SYSKEYDOWN, b'F' as usize, false, false, true),
                (background::WM_KEYDOWN, b'A' as usize, false, false, false),
            ]
        );
    }
}
