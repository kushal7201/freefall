//! Process identity (OpenProcess plus GetProcessTimes), the top-level window
//! list (EnumWindows, visible, not cloaked) and small questions about one
//! window, none of which waits for a hung program. The decisions are in
//! [`crate::winlist`]; this only reads the raw values.

use std::ffi::c_void;

use freefall_client_core::privacy::{ProcessProbe, WindowInfo};
use windows::Win32::Foundation::{CloseHandle, FILETIME, HANDLE, HWND, LPARAM, RECT, WAIT_TIMEOUT, WPARAM};
use windows::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute};
use windows::Win32::Graphics::Gdi::GetUpdateRect;
use windows::Win32::Storage::EnhancedStorage::PKEY_AppUserModel_ID;
use windows::Win32::System::SystemInformation::OSVERSIONINFOW;
use windows::Win32::System::Threading::{
    GetProcessTimes, OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE,
    QueryFullProcessImageNameW, WaitForSingleObject,
};
use windows::Win32::UI::Shell::PropertiesSystem::{IPropertyStore, SHGetPropertyStoreForWindow};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumChildWindows, EnumWindows, GWL_EXSTYLE, GWL_STYLE, GetClassNameW, GetShellWindow, GetWindowLongPtrW,
    GetWindowRect, GetWindowTextLengthW, GetWindowTextW, GetWindowThreadProcessId, IsIconic, IsWindowVisible,
    SMTO_ABORTIFHUNG, SMTO_BLOCK, SendMessageTimeoutW, WM_NULL, WS_CAPTION, WS_EX_APPWINDOW, WS_EX_LAYERED,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_MINIMIZEBOX, WS_THICKFRAME,
};
use windows::core::{BOOL, PWSTR};

use crate::winlist::{self, RawWindow};

struct Process(HANDLE);

impl Drop for Process {
    fn drop(&mut self) {
        // SAFETY: the handle came from OpenProcess and is closed once.
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

fn open(pid: u32) -> Option<Process> {
    if pid == 0 {
        return None;
    }
    // SAFETY: query access plus SYNCHRONIZE (to tell a live process from an
    // exited one); the handle is owned by Process.
    unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE, false, pid) }
        .ok()
        .map(Process)
}

/// The creation time of a running process (FILETIME ticks), None when the
/// pid is gone, has exited, or cannot be opened.
pub fn start_time(pid: u32) -> Option<u64> {
    let p = open(pid)?;
    // A process object outlives its process while anyone holds a handle.
    // Signalled means exited. (GetProcessTimes' exit time is undefined while
    // the process runs, so it cannot answer this.)
    // SAFETY: a zero timeout wait on a handle we own.
    if unsafe { WaitForSingleObject(p.0, 0) } != WAIT_TIMEOUT {
        return None;
    }
    let (mut created, mut exited, mut kernel, mut user) = (
        FILETIME::default(),
        FILETIME::default(),
        FILETIME::default(),
        FILETIME::default(),
    );
    // SAFETY: four valid out pointers for the duration of the call.
    unsafe { GetProcessTimes(p.0, &mut created, &mut exited, &mut kernel, &mut user) }.ok()?;
    let t = winlist::filetime(created.dwLowDateTime, created.dwHighDateTime);
    (t != 0).then_some(t)
}

/// [`start_time`] remembered per pid for one read (a tree has thousands of
/// nodes from a handful of processes).
pub fn memo_start_time() -> impl Fn(u32) -> Option<u64> {
    let seen = std::cell::RefCell::new(std::collections::HashMap::new());
    move |pid| *seen.borrow_mut().entry(pid).or_insert_with(|| start_time(pid))
}

/// Full image path of a process (for `--private NAME`).
pub fn image_path(pid: u32) -> Option<String> {
    let p = open(pid)?;
    let mut buf = vec![0u16; 1024];
    let mut len = buf.len() as u32;
    // SAFETY: buf holds len u16s; len is updated to the written length.
    unsafe { QueryFullProcessImageNameW(p.0, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len) }.ok()?;
    Some(String::from_utf16_lossy(&buf[..len as usize]))
}

// Calls whose `windows` features this crate does not enable.
windows::core::link!("kernel32.dll" "system" fn GetApplicationUserModelId(process: HANDLE, length: *mut u32, id: *mut u16) -> u32);
windows::core::link!("ntdll.dll" "system" fn NtQueryInformationProcess(process: HANDLE, class: i32, out: *mut c_void, size: u32, written: *mut u32) -> i32);

windows::core::link!("ntdll.dll" "system" fn RtlGetVersion(version: *mut OSVERSIONINFOW) -> i32);

/// The build of this Windows, 19045 or 22631. (GetVersionEx answers with the
/// version a program says it was made for.)
pub fn windows_build() -> u32 {
    let mut version = OSVERSIONINFOW {
        dwOSVersionInfoSize: size_of::<OSVERSIONINFOW>() as u32,
        ..Default::default()
    };
    // SAFETY: a struct that says its own size.
    unsafe { RtlGetVersion(&mut version) };
    version.dwBuildNumber
}

/// The app id (AppUserModelID) Windows gave a Store or packaged app's process.
pub fn app_id(pid: u32) -> Option<String> {
    let p = open(pid)?;
    let mut buf = [0u16; 256];
    let mut len = buf.len() as u32;
    // SAFETY: buf holds len u16s; len becomes the length with the final zero.
    let ok = unsafe { GetApplicationUserModelId(p.0, &mut len, buf.as_mut_ptr()) } == 0;
    ok.then(|| String::from_utf16_lossy(&buf[..len.saturating_sub(1) as usize]))
}

/// The app id a window carries for the taskbar: every Store app's frame, and
/// the programs that set one.
pub fn window_app_id(h: HWND) -> Option<String> {
    // SAFETY: reads one property; a stale handle fails.
    let id = unsafe {
        let store: IPropertyStore = SHGetPropertyStoreForWindow(h).ok()?;
        store.GetValue(&PKEY_AppUserModel_ID).ok()?.to_string()
    };
    (!id.is_empty()).then_some(id)
}

/// The process that started `pid`. It may have ended since, and its number
/// may be another process's now.
pub fn parent(pid: u32) -> Option<u32> {
    /// PROCESS_BASIC_INFORMATION: exit status, PEB, affinity, priority, pid, parent.
    #[repr(C)]
    #[derive(Default)]
    struct Basic([usize; 6]);
    let p = open(pid)?;
    let mut basic = Basic::default();
    // SAFETY: class 0 writes at most the size of the struct given.
    let status = unsafe {
        NtQueryInformationProcess(
            p.0,
            0,
            &mut basic as *mut Basic as *mut c_void,
            size_of::<Basic>() as u32,
            std::ptr::null_mut(),
        )
    };
    (status == 0 && basic.0[5] != 0).then_some(basic.0[5] as u32)
}

/// The window's program takes messages now: it answers an empty one in time.
pub fn answers(h: HWND, ms: u32) -> bool {
    let flags = SMTO_ABORTIFHUNG | SMTO_BLOCK;
    // SAFETY: WM_NULL does nothing; the wait is bounded and ends at once for a hung program.
    unsafe { SendMessageTimeoutW(h, WM_NULL, WPARAM(0), LPARAM(0), flags, ms, None) }.0 != 0
}

/// Nothing of the window waits to be painted.
pub fn painted(h: HWND) -> bool {
    // SAFETY: a plain query, also for a window of another process.
    !unsafe { GetUpdateRect(h, None, false) }.as_bool()
}

pub fn hwnd(raw: isize) -> HWND {
    HWND(raw as *mut c_void)
}

pub fn pid_of(h: HWND) -> u32 {
    let mut pid = 0u32;
    // SAFETY: valid out pointer; an invalid hwnd yields pid 0.
    unsafe { GetWindowThreadProcessId(h, Some(&mut pid)) };
    pid
}

unsafe extern "system" fn collect(h: HWND, lparam: LPARAM) -> BOOL {
    // SAFETY: lparam is the &mut Vec<HWND> passed to EnumWindows or
    // EnumChildWindows below, alive for the call.
    let out = unsafe { &mut *(lparam.0 as *mut Vec<HWND>) };
    out.push(h);
    BOOL(1)
}

/// The process that owns the desktop and the taskbar (explorer.exe), 0 when
/// no shell runs.
pub fn shell_pid() -> u32 {
    // SAFETY: a plain query.
    match unsafe { GetShellWindow() } {
        h if h.is_invalid() => 0,
        h => pid_of(h),
    }
}

/// Every top-level window, topmost first. Of a hidden one only the handle and
/// the process are read.
pub fn raw_windows() -> Vec<RawWindow> {
    let mut hwnds: Vec<HWND> = Vec::new();
    // SAFETY: the callback only pushes into `hwnds`, which outlives the call.
    if unsafe { EnumWindows(Some(collect), LPARAM(&mut hwnds as *mut Vec<HWND> as isize)) }.is_err() {
        return Vec::new();
    }
    hwnds.into_iter().map(raw_window).collect()
}

pub fn class_name(h: HWND) -> String {
    let mut buf = [0u16; 256];
    // SAFETY: buf is a valid out buffer; a stale handle yields 0 characters.
    let n = unsafe { GetClassNameW(h, &mut buf) };
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}

/// A window's title. Asking for it never waits for the window's own program.
pub fn title(raw: isize) -> String {
    let mut buf = [0u16; 256];
    // SAFETY: buf is a valid out buffer; a stale handle yields 0 characters.
    let n = unsafe { GetWindowTextW(hwnd(raw), &mut buf) };
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}

/// A Store app frame's child windows as (class, pid, hwnd); empty for any
/// other window (only the frame is ever re-attributed, see winlist::owner).
fn hosted(h: HWND, class: &str) -> Vec<(String, u32, isize)> {
    if class != winlist::FRAME_HOST_CLASS {
        return Vec::new();
    }
    let mut children: Vec<HWND> = Vec::new();
    // SAFETY: the callback only pushes into `children`, which outlives the call.
    let _ = unsafe { EnumChildWindows(Some(h), Some(collect), LPARAM(&mut children as *mut Vec<HWND> as isize)) };
    children
        .into_iter()
        .map(|c| (class_name(c), pid_of(c), c.0 as isize))
        .collect()
}

/// The app process a top-level window belongs to, and the window UI
/// Automation starts from (a Store app's CoreWindow, else the window).
pub fn owner_of(h: HWND) -> (u32, isize) {
    let class = class_name(h);
    let pid = pid_of(h);
    let raw = RawWindow {
        hwnd: h.0 as isize,
        pid,
        hosted: hosted(h, &class),
        frame_host: frame_host(pid, &class),
        class,
        ..Default::default()
    };
    winlist::owner(&raw)
}

/// The window's process is ApplicationFrameHost.exe; only asked for windows
/// of the Store frame class (an image path read per frame, not per window).
fn frame_host(pid: u32, class: &str) -> bool {
    class == winlist::FRAME_HOST_CLASS && image_path(pid).is_some_and(|p| winlist::is_frame_host_image(&p))
}

/// One window as [`raw_windows`] lists it.
pub fn raw_window(h: HWND) -> RawWindow {
    // SAFETY: read-only queries on a window handle; a stale handle fails harmlessly.
    unsafe {
        // Nine of ten windows are hidden helpers that nothing here uses:
        // asking DWM about each took most of the time.
        if !IsWindowVisible(h).as_bool() {
            return RawWindow {
                hwnd: h.0 as isize,
                pid: pid_of(h),
                ..Default::default()
            };
        }
        let mut cloaked = 0u32;
        let cloaked =
            DwmGetWindowAttribute(h, DWMWA_CLOAKED, &mut cloaked as *mut u32 as *mut c_void, 4).is_ok() && cloaked != 0;
        let mut r = RECT::default();
        if DwmGetWindowAttribute(
            h,
            DWMWA_EXTENDED_FRAME_BOUNDS,
            &mut r as *mut RECT as *mut c_void,
            size_of::<RECT>() as u32,
        )
        .is_err()
        {
            let _ = GetWindowRect(h, &mut r);
        }
        let style = GetWindowLongPtrW(h, GWL_STYLE) as u32;
        let ex = GetWindowLongPtrW(h, GWL_EXSTYLE) as u32;
        let app = ex & WS_EX_APPWINDOW.0 != 0;
        let layered = WS_EX_LAYERED.0 | WS_EX_TRANSPARENT.0;
        let class = class_name(h);
        let pid = pid_of(h);
        RawWindow {
            hwnd: h.0 as isize,
            pid,
            hosted: hosted(h, &class),
            frame_host: frame_host(pid, &class),
            class,
            visible: true,
            cloaked,
            iconic: IsIconic(h).as_bool(),
            tool: ex & WS_EX_TOOLWINDOW.0 != 0 && !app,
            bounds: [r.left, r.top, r.right, r.bottom],
            titled: GetWindowTextLengthW(h) > 0,
            framed: style & WS_CAPTION.0 == WS_CAPTION.0 || style & (WS_THICKFRAME.0 | WS_MINIMIZEBOX.0) != 0,
            topmost: ex & WS_EX_TOPMOST.0 != 0,
            passive: ex & WS_EX_NOACTIVATE.0 != 0 && !app,
            through: ex & layered == layered,
        }
    }
}

/// Visible top-level windows with their app instance, topmost first.
pub fn windows() -> Vec<(isize, WindowInfo)> {
    winlist::window_infos(&raw_windows(), &start_time)
}

/// The real process probe for the frame guard.
pub struct WinProbe;

impl ProcessProbe for WinProbe {
    fn start_time(&self, pid: u32) -> Option<u64> {
        start_time(pid)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_live_process_has_a_stable_start_time_and_an_exited_one_has_none() {
        let me = std::process::id();
        let t = start_time(me).expect("own start time");
        assert_eq!(start_time(me), Some(t), "the same instance answers the same time");
        assert!(image_path(me).unwrap().to_ascii_lowercase().ends_with(".exe"));

        let mut child = std::process::Command::new("cmd")
            .args(["/C", "exit 0"])
            .spawn()
            .unwrap();
        let pid = child.id();
        child.wait().unwrap();
        // `child` still holds its handle, so the pid cannot be reused yet:
        // the exited process must answer None anyway. (From public #75.)
        assert_eq!(start_time(pid), None);
        assert_eq!(start_time(0), None);
    }

    #[test]
    fn the_build_is_one_freefall_runs_on() {
        assert!(windows_build() >= 17763, "{}", windows_build());
    }

    #[test]
    fn an_ordinary_window_is_its_own_owner() {
        for w in raw_windows()
            .into_iter()
            .filter(|w| w.visible && w.class != winlist::FRAME_HOST_CLASS)
            .take(20)
        {
            assert_eq!(owner_of(hwnd(w.hwnd)), (w.pid, w.hwnd));
        }
    }

    #[test]
    fn a_child_process_knows_its_parent() {
        let mut child = std::process::Command::new("cmd")
            .args(["/C", "pause"])
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        assert_eq!(parent(child.id()), Some(std::process::id()));
        assert_eq!(app_id(child.id()), None, "not a Store app");
        child.kill().unwrap();
        child.wait().unwrap();
        assert_eq!(parent(0), None);
    }
}
