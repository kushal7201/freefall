//! Which apps are open and which one the user is in (`backend::Desktop`), and
//! bringing one to the front. Which window counts is decided in
//! [`crate::winlist`], what a program is called in [`crate::apps`]; this reads
//! the windows and asks Windows.
//!
//! A window may close between two calls and a program may hang, so every call
//! can fail and none waits for another program without a limit.

use std::collections::HashMap;
use std::ffi::c_void;
use std::time::{Duration, Instant};

use freefall_client_core::backend::{AppRef, Desktop};
use freefall_client_core::privacy::TargetBinding;
use freefall_client_core::protocol::Point;
use windows::Win32::Foundation::{E_ACCESSDENIED, GlobalFree, HANDLE, HWND, POINT};
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_WICPixelFormat32bppBGRA, IWICImagingFactory, WICConvertBitmapSource,
    WICDecodeMetadataCacheOnDemand,
};
use windows::Win32::Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, CoTaskMemFree};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, OpenClipboard, RegisterClipboardFormatW, SetClipboardData,
};
use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};
use windows::Win32::System::Ole::CF_DIB;
use windows::Win32::System::Threading::{
    AttachThreadInput, GetCurrentThreadId, OpenProcess, PROCESS_QUERY_INFORMATION,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, INPUT_0, INPUT_MOUSE, IsWindowEnabled, MOUSEINPUT, SendInput,
};
use windows::Win32::UI::Shell::{
    IShellItem, QUNS_BUSY, QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN, SHCreateItemFromParsingName,
    SHQueryUserNotificationState, SIGDN_NORMALDISPLAY,
};
use windows::Win32::UI::WindowsAndMessaging::{
    BringWindowToTop, CreateWindowExW, DestroyWindow, FindWindowExW, GA_ROOT, GA_ROOTOWNER, GetAncestor, GetCursorPos,
    GetForegroundWindow, GetLastActivePopup, GetWindowThreadProcessId, HWND_MESSAGE, IsGUIThread, IsIconic,
    IsWindowVisible, SW_RESTORE, SetForegroundWindow, ShowWindowAsync, WINDOW_EX_STYLE, WINDOW_STYLE, WindowFromPoint,
};
use windows::core::{HSTRING, PCWSTR, w};

use super::{launch, monitor, probe};
use crate::apps;
use crate::keys::EXTRA_INFO;
use crate::winlist::{self, RawWindow};

pub struct WinDesktop {
    /// Freefall's own processes: the engine and the app.
    own: Vec<u32>,
    /// What each program is called, by its path or Store app id. Reading it
    /// from the file takes a moment on a hard disk.
    names: HashMap<String, String>,
    /// The pointer when it could last be read (not while the PC is locked).
    pointer: Point,
}

impl WinDesktop {
    /// `own`: the process ids of Freefall itself. Their windows are never
    /// reported, not as the app in front and not at a point.
    pub fn new(own: Vec<u32>) -> WinDesktop {
        WinDesktop {
            own,
            names: HashMap::new(),
            pointer: Point { x: 0.0, y: 0.0 },
        }
    }

    /// The app of a window as a person knows it. None when it just ended.
    fn app(&mut self, w: &RawWindow, binding: TargetBinding) -> Option<AppRef> {
        let image = probe::image_path(binding.pid)?;
        Some(AppRef {
            binding,
            name: self.name(binding.pid, &image),
            exe: apps::exe_name(&image),
            title: probe::title(w.hwnd),
        })
    }

    fn name(&mut self, pid: u32, image: &str) -> String {
        let id = probe::app_id(pid);
        let key = id.clone().unwrap_or_else(|| image.to_lowercase());
        if let Some(name) = self.names.get(&key) {
            return name.clone();
        }
        let store = id.as_deref().and_then(store_name);
        let [description, product] = match store {
            Some(_) => [None, None],
            None => version_text(image),
        };
        let name = apps::shown_name(image, store.as_deref(), description.as_deref(), product.as_deref());
        self.names.insert(key, name.clone());
        name
    }

    /// What `pid` is called, for a message.
    fn called(&mut self, pid: u32) -> String {
        probe::image_path(pid).map_or_else(|| "That app".into(), |image| self.name(pid, &image))
    }
}

impl Desktop for WinDesktop {
    fn apps(&mut self) -> Vec<AppRef> {
        let raws = probe::raw_windows();
        let start = probe::memo_start_time();
        winlist::app_windows(&raws, probe::shell_pid(), &self.own, &|w| binding(w, &start))
            .into_iter()
            .filter_map(|(i, b)| self.app(&raws[i], b))
            .collect()
    }

    fn front(&mut self) -> Option<AppRef> {
        let raws = probe::raw_windows();
        // SAFETY: a plain query; null while the focus is moving.
        let foreground = unsafe { GetForegroundWindow() }.0 as isize;
        let i = winlist::front_window(&raws, foreground, probe::shell_pid(), &self.own)?;
        let b = binding(&raws[i], &probe::start_time)?;
        self.app(&raws[i], b)
    }

    fn has_keyboard(&mut self, target: TargetBinding) -> bool {
        // SAFETY: a plain query.
        let h = unsafe { GetForegroundWindow() };
        if h.is_invalid() {
            return false;
        }
        let w = probe::raw_window(h);
        // The taskbar and the desktop are explorer.exe too, but not its window.
        !w.of_shell(probe::shell_pid()) && binding(&w, &probe::start_time) == Some(target)
    }

    fn at(&mut self, x: f64, y: f64) -> Option<AppRef> {
        let raws = probe::raw_windows();
        // Windows knows the odd shapes and see-through parts, so its answer
        // comes first. When that is one of Freefall's own windows, such as the
        // overlay over the whole screen, the z-order says what lies below.
        let point = POINT {
            x: x.floor() as i32,
            y: y.floor() as i32,
        };
        // SAFETY: plain queries; a null or stale handle is in no list.
        let hit = unsafe { GetAncestor(WindowFromPoint(point), GA_ROOT) }.0 as isize;
        let from = raws
            .iter()
            .position(|w| w.hwnd == hit && !self.own.contains(&w.pid))
            .unwrap_or(0);
        let below = &raws[from..];
        let w = &below[winlist::window_at(below, x, y, probe::shell_pid(), &self.own)?];
        let b = binding(w, &probe::start_time)?;
        self.app(w, b)
    }

    fn asked_now(&mut self) {
        monitor::asked_now();
    }

    fn activate(&mut self, target: TargetBinding) -> Result<(), String> {
        if probe::start_time(target.pid) != Some(target.start_time) {
            return Err("That app is not open any more.".into());
        }
        launch::new_turn(); // an app that is still starting no longer keeps the front as it was
        let name = self.called(target.pid);
        let h = top_window(target.pid).ok_or_else(|| format!("{name} has no window to bring to the front."))?;
        match to_front(h) {
            true => Ok(()),
            false => Err(refused(&name, target.pid)),
        }
    }

    fn window_rect(&mut self, target: TargetBinding) -> Option<[f64; 4]> {
        let shell = probe::shell_pid();
        let raws = probe::raw_windows();
        let w = raws
            .iter()
            .find(|w| !w.iconic && w.is_app(shell) && winlist::owner(w).0 == target.pid)?;
        (probe::start_time(target.pid) == Some(target.start_time)).then(|| w.rect())
    }

    fn pointer(&mut self) -> Point {
        let mut p = POINT::default();
        // SAFETY: valid out pointer. The process is per-monitor DPI aware, so
        // the answer is in physical pixels.
        if unsafe { GetCursorPos(&mut p) }.is_ok() {
            self.pointer = Point {
                x: p.x.into(),
                y: p.y.into(),
            };
        }
        self.pointer
    }

    fn copy_image(&mut self, png: &[u8]) -> Result<(), String> {
        let (width, height, pixels) =
            decode(png).map_err(|e| format!("copy_failed: The picture could not be read ({})", e.code()))?;
        // Word, browsers and chat apps take the PNG; Paint and older programs the bitmap.
        // SAFETY: registers a name, nothing else.
        let png_format = unsafe { RegisterClipboardFormatW(w!("PNG")) };
        let clipboard = Clipboard::open()?;
        clipboard.put(&[(png_format, png), (CF_DIB.0.into(), &dib(width, height, &pixels))])
    }
}

/// Bring `target`'s window to the front, as [`WinDesktop::activate`] does.
pub(super) fn raise(target: TargetBinding) -> bool {
    launch::new_turn();
    top_window(target.pid).is_some_and(to_front)
}

/// The window is `target`'s, also the frame Windows draws around a Store app.
pub(super) fn is_of(h: HWND, target: TargetBinding) -> bool {
    !h.is_invalid() && binding(&probe::raw_window(h), &probe::start_time) == Some(target)
}

/// Keys posted to the app's window do nothing: Store apps and those made with
/// WinUI read the real keyboard only.
pub(super) fn needs_real_keys(target: TargetBinding) -> bool {
    top_window(target.pid).is_some_and(|h| {
        let w = probe::raw_window(h);
        w.frame_host || w.class == winlist::CORE_WINDOW_CLASS || w.class.starts_with("WinUIDesktop")
    })
}

/// The app instance a window belongs to. None when its process ended or
/// cannot be told.
pub(super) fn binding(w: &RawWindow, start: &dyn Fn(u32) -> Option<u64>) -> Option<TargetBinding> {
    let pid = app_pid(w)?;
    Some(TargetBinding {
        pid,
        start_time: start(pid)?,
    })
}

/// The process whose window it is. A minimized Store app takes its own window
/// out of the frame, so it is found by the app id that both still carry; the
/// frame's process, which draws every Store app, is never the answer.
fn app_pid(w: &RawWindow) -> Option<u32> {
    let (pid, _) = winlist::owner(w);
    if !w.frame_host || pid != w.pid {
        return Some(pid);
    }
    let id = probe::window_app_id(probe::hwnd(w.hwnd))?;
    let class = HSTRING::from(winlist::CORE_WINDOW_CLASS);
    let mut after = None;
    loop {
        // SAFETY: walks the top-level windows of one class; it ends with an
        // error after the last one, or when `after` just closed.
        let h = unsafe { FindWindowExW(None, after, &class, PCWSTR::null()) }.ok()?;
        let pid = probe::pid_of(h);
        if probe::app_id(pid).is_some_and(|i| i.eq_ignore_ascii_case(&id)) {
            return Some(pid);
        }
        after = Some(h);
    }
}

/// The topmost window of an app, one on screen before a minimized one.
fn top_window(pid: u32) -> Option<HWND> {
    let shell = probe::shell_pid();
    let mut raws = probe::raw_windows();
    raws.sort_by_key(|w| w.iconic);
    let top = raws.iter().find(|w| w.is_app(shell) && app_pid(w) == Some(pid))?;
    Some(probe::hwnd(top.hwnd))
}

/// Look again every few milliseconds until it is so, at most `limit`.
fn soon(limit: Duration, so: impl Fn() -> bool) -> bool {
    let start = Instant::now();
    loop {
        if so() {
            return true;
        }
        if start.elapsed() >= limit {
            return false;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// The window, or a dialog of it, has the keyboard.
fn in_front(h: HWND) -> bool {
    // SAFETY: plain queries; a stale handle has no ancestor.
    unsafe {
        let front = GetForegroundWindow();
        let root = |h| GetAncestor(h, GA_ROOTOWNER);
        front == h || (!front.is_invalid() && root(front) == root(h))
    }
}

/// Bring a window to the front, out of the taskbar first when it is minimized,
/// and say whether it is there, within half a second. Windows keeps programs
/// from taking the front by themselves, so this tries what it allows, the
/// least disturbing way first.
pub(super) fn to_front(h: HWND) -> bool {
    // SAFETY: requests and queries on a window handle; a stale one fails. The
    // window of another thread is only asked (Async), never waited for.
    unsafe {
        // A dialog that waits for an answer is what can take the keyboard.
        let popup = GetLastActivePopup(h);
        let open = !popup.is_invalid() && IsWindowVisible(popup).as_bool() && IsWindowEnabled(popup).as_bool();
        let h = if open { popup } else { h };
        if IsIconic(h).as_bool() {
            let _ = ShowWindowAsync(h, SW_RESTORE);
            soon(Duration::from_millis(250), || !IsIconic(h).as_bool());
        }
        if in_front(h) {
            return true;
        }
        if SetForegroundWindow(h).as_bool() && soon(Duration::from_millis(50), || in_front(h)) {
            return true;
        }
        // The program that sent the last input may choose. An empty mouse
        // event moves nothing and makes that this one; its tag keeps
        // Freefall from taking it for the user's.
        let nothing = INPUT {
            r#type: INPUT_MOUSE,
            Anonymous: INPUT_0 {
                mi: MOUSEINPUT {
                    dwExtraInfo: EXTRA_INFO,
                    ..Default::default()
                },
            },
        };
        SendInput(&[nothing], size_of::<INPUT>() as i32);
        let _ = SetForegroundWindow(h);
        if soon(Duration::from_millis(100), || in_front(h)) {
            return true;
        }
        as_the_front_program(|| {
            let _ = BringWindowToTop(h);
            let _ = SetForegroundWindow(h);
        });
        soon(Duration::from_millis(100), || in_front(h))
    }
}

/// Run `f` with the rights of the program in front, by sharing its input
/// queue for that moment. Not with a program that does not answer: waiting
/// for its queue would stop this one too.
fn as_the_front_program(f: impl FnOnce()) {
    // SAFETY: the two threads are joined and parted in here; IsGUIThread gives
    // this one the queue it needs.
    unsafe {
        let front = GetForegroundWindow();
        let theirs = GetWindowThreadProcessId(front, None);
        let mine = GetCurrentThreadId();
        if theirs == 0 || theirs == mine || !probe::answers(front, 100) {
            return;
        }
        let _ = IsGUIThread(true);
        if AttachThreadInput(mine, theirs, true).as_bool() {
            f();
            let _ = AttachThreadInput(mine, theirs, false);
        }
    }
}

/// Why another window stayed in front, and what to do.
pub(super) fn refused(name: &str, pid: u32) -> String {
    // SAFETY: a query of the shell's state.
    let state = unsafe { SHQueryUserNotificationState() }.unwrap_or_default();
    if [QUNS_BUSY, QUNS_RUNNING_D3D_FULL_SCREEN, QUNS_PRESENTATION_MODE].contains(&state) {
        return format!("A full-screen app is in front. Leave full screen, then open {name} again.");
    }
    // SAFETY: the handle is closed right here; only the refusal matters.
    let above = match unsafe { OpenProcess(PROCESS_QUERY_INFORMATION, false, pid) } {
        Ok(p) => {
            // SAFETY: opened above, closed once.
            let _ = unsafe { windows::Win32::Foundation::CloseHandle(p) };
            false
        }
        Err(e) => e.code() == E_ACCESSDENIED,
    };
    match above {
        true => format!(
            "{name} runs as administrator, and Windows does not let Freefall switch to it. Click its window yourself."
        ),
        false => format!("Windows kept another window in front. Click {name} once, then try again."),
    }
}

/// The name the Start menu shows for a Store app's id.
fn store_name(id: &str) -> Option<String> {
    let path = HSTRING::from(format!("shell:AppsFolder\\{id}"));
    // SAFETY: COM is initialized on this thread by win::init; without it this
    // fails and the file's own description is used. The text is freed once.
    unsafe {
        let item: IShellItem = SHCreateItemFromParsingName(&path, None).ok()?;
        let text = item.GetDisplayName(SIGDN_NORMALDISPLAY).ok()?;
        let name = text.to_string().ok();
        CoTaskMemFree(Some(text.0 as *const c_void));
        name
    }
}

/// FileDescription and ProductName from a program's version information.
fn version_text(image: &str) -> [Option<String>; 2] {
    let path = HSTRING::from(image);
    // SAFETY: `data` is at least `size` bytes and outlives every pointer into
    // it that VerQueryValueW returns.
    unsafe {
        let size = GetFileVersionInfoSizeW(&path, None);
        if size == 0 || size > 1 << 20 {
            return [None, None];
        }
        let mut data = vec![0u64; size as usize / 8 + 1];
        if GetFileVersionInfoW(&path, None, size, data.as_mut_ptr().cast()).is_err() {
            return [None, None];
        }
        let value = |key: &str| -> Option<&[u16]> {
            let (mut at, mut units) = (std::ptr::null_mut(), 0u32);
            VerQueryValueW(data.as_ptr().cast(), &HSTRING::from(key), &mut at, &mut units)
                .as_bool()
                .then_some(())?;
            (!at.is_null()).then(|| std::slice::from_raw_parts(at.cast::<u16>(), units as usize))
        };
        // Its own languages (pairs of language and code page; this length is
        // in bytes), then the usual English ones.
        let own = value(r"\VarFileInfo\Translation").unwrap_or(&[]);
        let mut languages: Vec<[u16; 2]> = own[..own.len() / 2].chunks_exact(2).map(|p| [p[0], p[1]]).collect();
        languages.extend([[0x0409, 0x04B0], [0x0409, 0x04E4], [0x0000, 0x04B0]]);
        ["FileDescription", "ProductName"].map(|field| {
            languages.iter().find_map(|[language, page]| {
                let text = value(&format!(r"\StringFileInfo\{language:04x}{page:04x}\{field}"))?;
                let end = text.iter().position(|u| *u == 0).unwrap_or(text.len());
                Some(String::from_utf16_lossy(&text[..end])).filter(|t| !t.trim().is_empty())
            })
        })
    }
}

/// A PNG's width, height and pixels (blue, green, red, alpha).
fn decode(png: &[u8]) -> windows::core::Result<(u32, u32, Vec<u8>)> {
    // SAFETY: COM is initialized on this thread by win::init; `png` outlives
    // the stream over it, and the buffer holds height rows of width pixels.
    unsafe {
        let factory: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let stream = factory.CreateStream()?;
        stream.InitializeFromMemory(png)?;
        let decoder = factory.CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand)?;
        let image = WICConvertBitmapSource(&GUID_WICPixelFormat32bppBGRA, &decoder.GetFrame(0)?)?;
        let (mut width, mut height) = (0u32, 0u32);
        image.GetSize(&mut width, &mut height)?;
        let size = width as u64 * height as u64 * 4;
        if size == 0 || size > 1 << 28 {
            return Err(windows::Win32::Foundation::E_INVALIDARG.into());
        }
        let mut pixels = vec![0u8; size as usize];
        image.CopyPixels(std::ptr::null(), width * 4, &mut pixels)?;
        Ok((width, height, pixels))
    }
}

/// The clipboard's plain bitmap (CF_DIB): a header, then 24-bit rows from the
/// bottom up, each filled to four bytes. It has no transparency, so see-through
/// pixels are laid on white.
fn dib(width: u32, height: u32, bgra: &[u8]) -> Vec<u8> {
    let row = (width as usize * 3).next_multiple_of(4);
    let size = row * height as usize;
    let mut out = Vec::with_capacity(40 + size);
    out.extend(40u32.to_le_bytes());
    out.extend(width.to_le_bytes());
    out.extend(height.to_le_bytes());
    out.extend([1, 0, 24, 0]); // one plane, 24 bits a pixel
    out.extend(0u32.to_le_bytes()); // not compressed
    out.extend((size as u32).to_le_bytes());
    out.extend([0; 16]); // no print size, no palette
    for line in bgra.chunks_exact(width as usize * 4).rev() {
        let start = out.len();
        for p in line.chunks_exact(4) {
            let on_white = |c: u8| ((c as u32 * p[3] as u32 + 255 * (255 - p[3] as u32) + 127) / 255) as u8;
            out.extend([on_white(p[0]), on_white(p[1]), on_white(p[2])]);
        }
        out.resize(start + row, 0);
    }
    out
}

/// The clipboard, open for this program until it is dropped.
struct Clipboard {
    /// Windows wants a window to own what is put there: one nobody sees.
    owner: Option<HWND>,
}

impl Clipboard {
    /// Waits up to a second while another program has it open.
    fn open() -> Result<Clipboard, String> {
        // SAFETY: a message-only window of a system class; it is never shown
        // and is destroyed with the guard.
        let owner = unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("STATIC"),
                PCWSTR::null(),
                WINDOW_STYLE(0),
                0,
                0,
                0,
                0,
                Some(HWND_MESSAGE),
                None,
                None,
                None,
            )
        }
        .ok();
        for _ in 0..40 {
            // SAFETY: closed when the guard drops.
            if unsafe { OpenClipboard(owner) }.is_ok() {
                return Ok(Clipboard { owner });
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        destroy(owner);
        Err("copy_failed: Another app is using the clipboard. Try again in a moment.".into())
    }

    /// Replace its content with the same picture in several formats.
    fn put(&self, formats: &[(u32, &[u8])]) -> Result<(), String> {
        let failed = |e: windows::core::Error| {
            format!(
                "copy_failed: Windows did not take the picture for the clipboard ({})",
                e.code()
            )
        };
        // SAFETY: the clipboard is open. Each block is filled while locked,
        // and belongs to the clipboard once SetClipboardData took it.
        unsafe {
            EmptyClipboard().map_err(failed)?;
            for (format, bytes) in formats {
                let block = GlobalAlloc(GMEM_MOVEABLE, bytes.len()).map_err(failed)?;
                let at = GlobalLock(block);
                if !at.is_null() {
                    std::ptr::copy_nonoverlapping(bytes.as_ptr(), at.cast(), bytes.len());
                    let _ = GlobalUnlock(block); // "fails" when the last lock is gone
                }
                if let Err(e) = SetClipboardData(*format, Some(HANDLE(block.0))) {
                    let _ = GlobalFree(Some(block));
                    return Err(failed(e));
                }
            }
        }
        Ok(())
    }
}

impl Drop for Clipboard {
    fn drop(&mut self) {
        // SAFETY: opened by this guard.
        let _ = unsafe { CloseClipboard() };
        destroy(self.owner);
    }
}

fn destroy(owner: Option<HWND>) {
    if let Some(h) = owner {
        // SAFETY: created on this thread, destroyed once.
        let _ = unsafe { DestroyWindow(h) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_becomes_a_bitmap_from_the_bottom_up_on_white() {
        // Two rows of three pixels: opaque blue, green, red; clear, half black, white.
        let bgra = [
            [255, 0, 0, 255],
            [0, 255, 0, 255],
            [0, 0, 255, 255],
            [9, 9, 9, 0],
            [0, 0, 0, 128],
            [255, 255, 255, 255],
        ]
        .concat();
        let out = dib(3, 2, &bgra);
        assert_eq!(out.len(), 40 + 2 * 12, "nine bytes a row, filled to twelve");
        assert_eq!(out[..16], [40, 0, 0, 0, 3, 0, 0, 0, 2, 0, 0, 0, 1, 0, 24, 0]);
        assert_eq!(out[20..24], [24, 0, 0, 0]);
        assert_eq!(out[40..52], [255, 255, 255, 127, 127, 127, 255, 255, 255, 0, 0, 0]);
        assert_eq!(out[52..64], [255, 0, 0, 0, 255, 0, 0, 0, 255, 0, 0, 0]);
    }

    #[test]
    fn programs_are_described_by_their_files() {
        let windows = std::env::var("SystemRoot").unwrap();
        let [description, product] = version_text(&format!(r"{windows}\System32\cmd.exe"));
        assert!(description.is_some_and(|d| d.len() > 3) && product.is_some_and(|p| p.contains("Windows")));
        assert_eq!(version_text(r"C:\no such file.exe"), [None, None]);
    }

    #[test]
    fn its_own_process_is_never_reported() {
        let me = std::process::id();
        let mut all = WinDesktop::new(vec![me]);
        assert!(all.apps().iter().all(|a| a.binding.pid != me));
        let gone = TargetBinding { pid: me, start_time: 1 };
        assert!(!all.has_keyboard(gone) && all.window_rect(gone).is_none());
        assert_eq!(all.activate(gone), Err("That app is not open any more.".into()));
    }
}
