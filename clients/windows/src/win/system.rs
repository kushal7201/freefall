//! `system ...` lines: volume, brightness, media keys, windows, screenshot,
//! power (`backend::System`). What to set, which window, which rectangle and
//! which words is decided in [`crate::system`].
//!
//! Nothing here waits without an end. Drivers and services (audio, WMI, the
//! shell) are called on a thread of their own that is left behind when it
//! does not answer, and windows of other apps are only asked, never waited
//! for inside a call: then their state is checked for a moment. A window that
//! hangs or runs as administrator gets a plain error.

use std::ffi::c_void;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::mpsc::channel;
use std::time::{Duration, Instant};

use freefall_client_core::backend::System;
use freefall_client_core::lines::{Level, MediaKey, SystemAction, WindowMove};
use freefall_client_core::privacy::TargetBinding;
use windows::Win32::Foundation::{
    CloseHandle, E_ACCESSDENIED, ERROR_NOT_FOUND, GetLastError, GlobalFree, HANDLE, HGLOBAL, HWND, LPARAM, LUID, POINT,
    RECT, SetLastError, WIN32_ERROR, WPARAM,
};
use windows::Win32::Graphics::Dwm::{DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute};
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BitBlt, CAPTUREBLT, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS,
    DeleteDC, DeleteObject, GdiFlush, GetDC, GetMonitorInfoW, HBITMAP, HDC, HMONITOR, MONITOR_DEFAULTTONEAREST,
    MONITOR_DEFAULTTONULL, MONITORINFO, MonitorFromPoint, MonitorFromWindow, ReleaseDC, SRCCOPY, SelectObject,
};
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::{IMMDeviceEnumerator, MMDeviceEnumerator, eConsole, eRender};
use windows::Win32::Security::{
    AdjustTokenPrivileges, GetSidSubAuthority, GetSidSubAuthorityCount, GetTokenInformation, LUID_AND_ATTRIBUTES,
    LookupPrivilegeValueW, SE_PRIVILEGE_ENABLED, SE_SHUTDOWN_NAME, TOKEN_ADJUST_PRIVILEGES, TOKEN_MANDATORY_LABEL,
    TOKEN_PRIVILEGES, TOKEN_PRIVILEGES_ATTRIBUTES, TOKEN_QUERY, TokenIntegrityLevel,
};
use windows::Win32::System::Com::{
    CLSCTX_ALL, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoSetProxyBlanket,
    CoTaskMemFree, CoUninitialize, EOAC_NONE, RPC_C_AUTHN_LEVEL_CALL, RPC_C_IMP_LEVEL_IMPERSONATE,
};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, OpenClipboard, RegisterClipboardFormatW, SetClipboardData,
};
use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};
use windows::Win32::System::Ole::{
    CF_DIB, SafeArrayAccessData, SafeArrayGetLBound, SafeArrayGetUBound, SafeArrayGetVartype, SafeArrayUnaccessData,
};
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS, SetSuspendState};
use windows::Win32::System::Registry::{HKEY_CURRENT_USER, REG_DWORD, RegSetKeyValueW};
use windows::Win32::System::Rpc::{RPC_C_AUTHN_WINNT, RPC_C_AUTHZ_NONE};
use windows::Win32::System::Shutdown::{
    EWX_HYBRID_SHUTDOWN, EWX_LOGOFF, EWX_REBOOT, EWX_SHUTDOWN, EXIT_WINDOWS_FLAGS, ExitWindowsEx, LockWorkStation,
    SHTDN_REASON_FLAG_PLANNED, SHTDN_REASON_MAJOR_OTHER,
};
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::System::Threading::{
    GetCurrentProcess, OpenProcess, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::System::Variant::{VARIANT, VT_ARRAY, VT_UI1};
use windows::Win32::System::Wmi::{
    IWbemClassObject, IWbemLocator, IWbemServices, WBEM_FLAG_CONNECT_USE_MAX_WAIT, WBEM_FLAG_FORWARD_ONLY,
    WBEM_FLAG_RETURN_IMMEDIATELY, WbemLocator,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBD_EVENT_FLAGS, KEYBDINPUT, KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP,
    MOUSEINPUT, SendInput, VIRTUAL_KEY, VK_MEDIA_NEXT_TRACK, VK_MEDIA_PLAY_PAUSE, VK_MEDIA_PREV_TRACK, VK_MEDIA_STOP,
};
use windows::Win32::UI::Shell::{
    FOLDERID_Pictures, FOLDERID_Screenshots, IShellDispatch4, KF_FLAG_CREATE, SHGetKnownFolderPath, Shell,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GA_ROOTOWNER, GWL_STYLE, GetAncestor, GetCursorPos, GetForegroundWindow, GetLastActivePopup, GetSystemMetrics,
    GetWindowLongPtrW, GetWindowRect, HWND_BROADCAST, IsHungAppWindow, IsIconic, IsWindow, IsWindowVisible, IsZoomed,
    PostMessageW, SHOW_WINDOW_CMD, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN,
    SMTO_ABORTIFHUNG, SW_MAXIMIZE, SW_MINIMIZE, SW_RESTORE, SWP_ASYNCWINDOWPOS, SWP_NOACTIVATE, SWP_NOOWNERZORDER,
    SWP_NOSIZE, SWP_NOZORDER, SendMessageTimeoutW, SetForegroundWindow, SetWindowPos, ShowWindowAsync, WM_CLOSE,
    WM_SETTINGCHANGE, WS_CAPTION, WS_MAXIMIZEBOX, WS_MINIMIZEBOX, WS_THICKFRAME,
};
use windows::core::{BSTR, GUID, PCWSTR, w};

use super::{jpeg, probe};
use crate::frame::{self, Bgra};
use crate::keys::EXTRA_INFO;
use crate::system::{self, Battery, Edges, Look, Loudness, Moment};

/// How long a driver or service may take before the user gets an answer.
const PATIENCE: Duration = Duration::from_secs(5);
/// How long a window gets to follow: a slow app animates, a hung one never does.
const SETTLE: Duration = Duration::from_millis(700);

const ADMIN: &str = "That app runs as administrator, so Windows does not let Freefall control its window. \
     Do it yourself, or start the app without administrator rights";
const HUNG: &str = "That app is not responding. Wait until it answers, then try again";

pub struct WinSystem {
    /// Freefall's own processes: their windows are never the one meant.
    own: Vec<u32>,
}

impl WinSystem {
    /// `own`: the process ids of Freefall's windows (the app's), besides this process.
    pub fn new(own: &[u32]) -> WinSystem {
        let mut own = own.to_vec();
        own.push(std::process::id());
        WinSystem { own }
    }
}

impl System for WinSystem {
    fn run(&mut self, action: &SystemAction, target: Option<TargetBinding>) -> Result<Option<String>, String> {
        let text = match action {
            SystemAction::Volume(level) => {
                let level = *level;
                within(PATIENCE, move || set_volume(level))?
            }
            SystemAction::Mute(on) => {
                let on = *on;
                within(PATIENCE, move || set_mute(on))?
            }
            SystemAction::Brightness(level) => {
                let level = *level;
                within(PATIENCE, move || set_brightness(level))?
            }
            SystemAction::Media(key) => {
                media(*key)?;
                return Ok(None);
            }
            SystemAction::Window(how) => self.window(*how, target)?,
            SystemAction::ShowDesktop => {
                within(PATIENCE, toggle_desktop)?;
                return Ok(None);
            }
            SystemAction::Screenshot => within(PATIENCE, || keep_picture(screen_at_pointer()))?,
            SystemAction::Lock => {
                // SAFETY: a plain request; the lock screen comes up by itself.
                unsafe { LockWorkStation() }.map_err(|e| refused("Windows did not lock the screen", &e))?;
                "Locked".into()
            }
            SystemAction::Sleep => sleep()?,
            SystemAction::Restart => leave(EWX_REBOOT, "Restarting")?,
            // As the Start menu does it: quick start stays in use when it is on.
            SystemAction::ShutDown => leave(EWX_SHUTDOWN | EWX_HYBRID_SHUTDOWN, "Shutting down")?,
            SystemAction::SignOut => leave(EWX_LOGOFF, "Signing out")?,
            SystemAction::Battery => battery()?,
            SystemAction::Theme { dark } => set_theme(*dark)?,
            SystemAction::Timer { .. } | SystemAction::TimerCancel => {
                return Err("bad_command: timers run in the engine, not here".into());
            }
        };
        Ok(Some(text))
    }

    fn themes(&self) -> bool {
        true
    }
}

/// Settings > Personalization > Colors, "Choose your color": two values of the
/// user's own, and a word to every window that they changed. At once, also
/// where the Settings app takes seconds to come up.
fn set_theme(dark: bool) -> Result<String, String> {
    let light = u32::from(!dark);
    for name in [w!("SystemUsesLightTheme"), w!("AppsUseLightTheme")] {
        // SAFETY: the names are constants, and the value is the four bytes of
        // a local that outlives the call.
        let set = unsafe {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"),
                name,
                REG_DWORD.0,
                Some(std::ptr::from_ref(&light).cast()),
                size_of::<u32>() as u32,
            )
        };
        set.ok().map_err(|e| refused("Windows did not change its colors", &e))?;
    }
    // Not waited for: some window always takes its time.
    std::thread::spawn(|| {
        // SAFETY: the text is a constant; a window that hangs is passed over.
        unsafe {
            SendMessageTimeoutW(
                HWND_BROADCAST,
                WM_SETTINGCHANGE,
                WPARAM(0),
                LPARAM(w!("ImmersiveColorSet").as_ptr() as isize),
                SMTO_ABORTIFHUNG,
                500,
                None,
            )
        };
    });
    Ok(if dark { "Dark mode is on" } else { "Light mode is on" }.into())
}

/// An error for the user: what happened, in Windows' own words and with its
/// code for a report.
fn refused(what: &str, e: &windows::core::Error) -> String {
    let why = e.message();
    let why = why.trim().trim_end_matches('.');
    match why.is_empty() {
        true => format!("{what} (code {:#010x})", e.code().0),
        false => format!("{what}: {why} (code {:#010x})", e.code().0),
    }
}

/// Runs `job` on a thread of its own with COM, and waits at most `limit`. A
/// driver or service that hangs costs the user a message, not the session;
/// its thread ends by itself when the call does.
fn within<T: Send + 'static>(
    limit: Duration,
    job: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    let (tx, rx) = channel();
    std::thread::Builder::new()
        .name("freefall-system".into())
        .spawn(move || {
            // SAFETY: an apartment of this thread's own. Everything `job`
            // creates in it is released before it is left.
            let com = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
            let _ = tx.send(job());
            if com.is_ok() {
                // SAFETY: matches the successful call above.
                unsafe { CoUninitialize() };
            }
        })
        .map_err(|e| format!("Windows could not start a thread: {e}"))?;
    rx.recv_timeout(limit)
        .unwrap_or_else(|_| Err("Windows did not answer in time. Try again in a moment".into()))
}

/// Asks again for a while: windows follow a request a moment later.
fn until(limit: Duration, done: impl Fn() -> bool) -> bool {
    let end = Instant::now() + limit;
    loop {
        if done() {
            return true;
        }
        if Instant::now() >= end {
            return false;
        }
        std::thread::sleep(Duration::from_millis(15));
    }
}

// ------------------------------------------------------------------- sound

/// The volume of the default output device.
fn speaker() -> Result<IAudioEndpointVolume, String> {
    let gone = |e: windows::core::Error| match e.code() {
        c if c == ERROR_NOT_FOUND.to_hresult() => {
            "No speaker or headphone is connected, so there is no volume to change".to_string()
        }
        _ => refused("Windows could not reach the speaker", &e),
    };
    // SAFETY: COM is initialized on this thread by `within`.
    unsafe {
        let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).map_err(gone)?;
        let device = devices.GetDefaultAudioEndpoint(eRender, eConsole).map_err(gone)?;
        device.Activate(CLSCTX_ALL, None).map_err(gone)
    }
}

fn loudness(speaker: &IAudioEndpointVolume) -> Result<Loudness, String> {
    // SAFETY: plain reads of a live endpoint.
    let read = unsafe {
        speaker
            .GetMasterVolumeLevelScalar()
            .and_then(|v| Ok((v, speaker.GetMute()?)))
    };
    let (volume, muted) = read.map_err(|e| refused("The speaker does not say how loud it is", &e))?;
    Ok(Loudness {
        percent: system::percent(volume),
        muted: muted.as_bool(),
    })
}

fn set_volume(level: Level) -> Result<String, String> {
    let speaker = speaker()?;
    let now = loudness(&speaker)?;
    let want = system::volume(now, level);
    let no = |e| refused("Windows did not change the volume", &e);
    // SAFETY: setters on a live endpoint; a null context means "nobody in particular".
    unsafe {
        speaker
            .SetMasterVolumeLevelScalar(want.percent as f32 / 100.0, std::ptr::null())
            .map_err(no)?;
        if want.muted != now.muted {
            speaker.SetMute(want.muted, std::ptr::null()).map_err(no)?;
        }
    }
    Ok(system::volume_text(loudness(&speaker)?))
}

/// None toggles.
fn set_mute(on: Option<bool>) -> Result<String, String> {
    let speaker = speaker()?;
    let on = match on {
        Some(on) => on,
        None => !loudness(&speaker)?.muted,
    };
    // SAFETY: a setter on a live endpoint.
    unsafe { speaker.SetMute(on, std::ptr::null()) }.map_err(|e| refused("Windows did not change the sound", &e))?;
    Ok(if loudness(&speaker)?.muted { "Muted" } else { "Sound on" }.into())
}

/// A media key, as a keyboard's: the player Windows picked last gets it.
fn media(key: MediaKey) -> Result<(), String> {
    let vk = match key {
        MediaKey::Play => VK_MEDIA_PLAY_PAUSE,
        MediaKey::Next => VK_MEDIA_NEXT_TRACK,
        MediaKey::Previous => VK_MEDIA_PREV_TRACK,
        MediaKey::Stop => VK_MEDIA_STOP,
    };
    let inputs = [
        key_input(vk, KEYEVENTF_EXTENDEDKEY),
        key_input(vk, KEYEVENTF_EXTENDEDKEY | KEYEVENTF_KEYUP),
    ];
    send(&inputs)
        .then_some(())
        .ok_or_else(|| "Windows did not take the media key. A window running as administrator may be in front".into())
}

/// Tagged as the agent's own, so it never counts as the user taking over.
fn key_input(vk: VIRTUAL_KEY, flags: KEYBD_EVENT_FLAGS) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                dwFlags: flags,
                dwExtraInfo: EXTRA_INFO,
                ..Default::default()
            },
        },
    }
}

fn send(inputs: &[INPUT]) -> bool {
    // SAFETY: a slice of initialized records.
    unsafe { SendInput(inputs, size_of::<INPUT>() as i32) == inputs.len() as u32 }
}

// -------------------------------------------------------------- brightness

const NO_DIMMER: &str = "The brightness of this screen cannot be changed from Windows. \
     Use the buttons on the monitor";

/// The WMI namespace monitors report to.
fn monitors_wmi() -> Result<IWbemServices, String> {
    let no = |e| refused("Windows does not answer about the screen", &e);
    // SAFETY: COM is initialized on this thread by `within`; the proxy is
    // allowed to act as this user, which WMI needs to check who is asking.
    unsafe {
        let locator: IWbemLocator = CoCreateInstance(&WbemLocator, None, CLSCTX_INPROC_SERVER).map_err(no)?;
        let none = BSTR::new();
        let wmi = locator
            .ConnectServer(
                &BSTR::from(r"root\wmi"),
                &none,
                &none,
                &none,
                WBEM_FLAG_CONNECT_USE_MAX_WAIT.0,
                &none,
                None,
            )
            .map_err(no)?;
        CoSetProxyBlanket(
            &wmi,
            RPC_C_AUTHN_WINNT,
            RPC_C_AUTHZ_NONE,
            None,
            RPC_C_AUTHN_LEVEL_CALL,
            RPC_C_IMP_LEVEL_IMPERSONATE,
            None,
            EOAC_NONE,
        )
        .map_err(no)?;
        Ok(wmi)
    }
}

/// The first object of a query. None: the class has none here, which is how a
/// desktop monitor says it has no dimmer.
fn first(wmi: &IWbemServices, query: &str) -> Option<IWbemClassObject> {
    let mut found = [None];
    let mut n = 0u32;
    // SAFETY: valid strings and out slots; the wait is bounded.
    unsafe {
        wmi.ExecQuery(
            &BSTR::from("WQL"),
            &BSTR::from(query),
            WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY,
            None,
        )
        .ok()?
        .Next(PATIENCE.as_millis() as i32, &mut found, &mut n)
        .ok()
        .ok()?;
    }
    found[0].take()
}

fn field(object: &IWbemClassObject, name: PCWSTR) -> Option<VARIANT> {
    let mut v = VARIANT::default();
    // SAFETY: a valid name and out slot.
    unsafe { object.Get(name, 0, &mut v, None, None) }.ok()?;
    Some(v)
}

/// A uint8 array property (the steps a screen has).
fn bytes(v: &VARIANT) -> Vec<u8> {
    if v.vt() != VT_ARRAY | VT_UI1 {
        return Vec::new();
    }
    // SAFETY: the type was checked, so `parray` is the live member; the data
    // is copied while the array is locked.
    unsafe {
        let array = v.Anonymous.Anonymous.Anonymous.parray;
        if array.is_null() || SafeArrayGetVartype(array).ok() != Some(VT_UI1) {
            return Vec::new();
        }
        let (Ok(low), Ok(high)) = (SafeArrayGetLBound(array, 1), SafeArrayGetUBound(array, 1)) else {
            return Vec::new();
        };
        let mut data: *mut c_void = std::ptr::null_mut();
        if high < low || SafeArrayAccessData(array, &mut data).is_err() || data.is_null() {
            return Vec::new();
        }
        let out = std::slice::from_raw_parts(data as *const u8, (high - low + 1) as usize).to_vec();
        let _ = SafeArrayUnaccessData(array);
        out
    }
}

fn set_brightness(level: Level) -> Result<String, String> {
    let wmi = monitors_wmi()?;
    let screen = first(
        &wmi,
        "SELECT CurrentBrightness, Level FROM WmiMonitorBrightness WHERE Active = TRUE",
    )
    .ok_or(NO_DIMMER)?;
    let now = field(&screen, w!("CurrentBrightness"))
        .and_then(|v| u32::try_from(&v).ok())
        .ok_or(NO_DIMMER)?
        .min(100) as u8;
    let steps = field(&screen, w!("Level")).map(|v| bytes(&v)).unwrap_or_default();
    let want = system::brightness(now, &steps, level);
    dim(&wmi, want).map_err(|e| refused("Windows did not change the brightness", &e))?;
    Ok(format!("Brightness {want} %"))
}

/// WmiMonitorBrightnessMethods.WmiSetBrightness(Timeout, Brightness).
fn dim(wmi: &IWbemServices, percent: u8) -> windows::core::Result<()> {
    let class = BSTR::from("WmiMonitorBrightnessMethods");
    let method = w!("WmiSetBrightness");
    let screen = first(wmi, "SELECT * FROM WmiMonitorBrightnessMethods WHERE Active = TRUE")
        .and_then(|s| field(&s, w!("__PATH")))
        .and_then(|v| BSTR::try_from(&v).ok())
        .ok_or_else(|| windows::core::Error::from(ERROR_NOT_FOUND))?;
    // SAFETY: valid names and out slots; the objects are released when they drop.
    unsafe {
        let mut signature = None;
        let mut definition = None;
        wmi.GetObject(&class, Default::default(), None, Some(&mut definition), None)?;
        let definition: IWbemClassObject = definition.ok_or_else(windows::core::Error::empty)?;
        definition.GetMethod(method, 0, &mut signature, std::ptr::null_mut())?;
        let arguments = signature.ok_or_else(windows::core::Error::empty)?.SpawnInstance(0)?;
        arguments.Put(w!("Timeout"), 0, &VARIANT::from(1i32), 0)?;
        arguments.Put(w!("Brightness"), 0, &VARIANT::from(percent), 0)?;
        wmi.ExecMethod(
            &screen,
            &BSTR::from_wide(method.as_wide()),
            Default::default(),
            None,
            &arguments,
            None,
            None,
        )
    }
}

// ----------------------------------------------------------------- windows

impl WinSystem {
    fn window(&self, how: WindowMove, target: Option<TargetBinding>) -> Result<String, String> {
        if let Some(t) = target
            && probe::start_time(t.pid) != Some(t.start_time)
        {
            return Err("That app was closed".into());
        }
        let windows = probe::raw_windows();
        // SAFETY: a plain query; a stale handle is not maximized.
        let zoomed = |h: isize| unsafe { IsZoomed(probe::hwnd(h)) }.as_bool();
        let look = Look {
            zoomed: &zoomed,
            framed: &|h| has_style(probe::hwnd(h), WS_CAPTION.0) || has_style(probe::hwnd(h), WS_THICKFRAME.0),
            belongs: &|h| root_owner(probe::hwnd(h)).0 as isize,
        };
        let raw = system::pick(&windows, target.map(|t| t.pid), &self.own, how, &look).ok_or(match how {
            WindowMove::Minimize if target.is_some() => "That app has no window on the screen",
            _ if target.is_some() => "That app has no window",
            _ => "No window is open",
        })?;
        if how == WindowMove::Next {
            let next =
                system::behind(&windows, raw, &self.own, &look).ok_or("There is no other window behind this one")?;
            controllable(probe::hwnd(next))?;
            return to_front(probe::hwnd(next)).map(|_| "Switched to the next window".into());
        }
        let top = probe::hwnd(raw);
        if how == WindowMove::Close {
            // The topmost one, also when it is a dialog: what Alt+F4 closes.
            // Closing the window under an open dialog would skip its question.
            controllable(top)?;
            return close(top);
        }
        if how == WindowMove::Screenshot {
            // What lies over it would be in the picture.
            to_front(top)?;
            return within(PATIENCE, move || {
                std::thread::sleep(Duration::from_millis(120)); // it is drawn in front
                let [x, y, w, h] = probe::raw_window(probe::hwnd(raw)).rect().map(|v| v.round() as i32);
                let middle = POINT {
                    x: x + w / 2,
                    y: y + h / 2,
                };
                let [l, t, r, b] = screen_at(Some(middle));
                // Not what hangs over the edge of the screen.
                keep_picture([x.max(l), y.max(t), (x + w).min(r), (y + h).min(b)])
            });
        }
        let h = sized_window(top, how);
        controllable(h)?;
        match how {
            WindowMove::Minimize => show(h, SW_MINIMIZE, &|| iconic(h)).map(|_| "Minimized".into()),
            WindowMove::Maximize => show(h, SW_MAXIMIZE, &|| zoomed(h.0 as isize)).map(|_| "Maximized".into()),
            WindowMove::Restore => show(h, SW_RESTORE, &|| !iconic(h)).map(|_| "Restored".into()),
            WindowMove::Left => snap(h, false).map(|_| "Moved to the left half".into()),
            WindowMove::Right => snap(h, true).map(|_| "Moved to the right half".into()),
            WindowMove::Close | WindowMove::Next | WindowMove::Screenshot => unreachable!("handled above"),
        }
    }
}

fn iconic(h: HWND) -> bool {
    // SAFETY: a plain query.
    unsafe { IsIconic(h) }.as_bool()
}

fn root_owner(h: HWND) -> HWND {
    // SAFETY: a plain query; null for a stale handle.
    let root = unsafe { GetAncestor(h, GA_ROOTOWNER) };
    if root.is_invalid() { h } else { root }
}

/// All bits of `style`: a title bar is two, of which a plain border has one.
fn has_style(h: HWND, style: u32) -> bool {
    // SAFETY: a plain query; 0 for a stale handle.
    unsafe { GetWindowLongPtrW(h, GWL_STYLE) as u32 & style == style }
}

/// A dialog cannot be minimized or halved itself: its app's window is meant.
fn sized_window(h: HWND, how: WindowMove) -> HWND {
    let needs = match how {
        WindowMove::Minimize => WS_MINIMIZEBOX.0,
        WindowMove::Maximize => WS_MAXIMIZEBOX.0,
        _ => WS_THICKFRAME.0,
    };
    let root = root_owner(h);
    // SAFETY: a plain query. Some apps own their windows with an invisible one.
    let seen = unsafe { IsWindowVisible(root) }.as_bool();
    if has_style(h, needs) || !seen || !has_style(root, needs) {
        h
    } else {
        root
    }
}

/// Windows ignores what a window of a hung or an elevated app is asked:
/// say so instead of reporting success.
fn controllable(h: HWND) -> Result<(), String> {
    if runs_above(probe::pid_of(h)) {
        return Err(ADMIN.into());
    }
    // SAFETY: a plain query.
    if unsafe { IsHungAppWindow(h) }.as_bool() {
        return Err(HUNG.into());
    }
    Ok(())
}

/// The process runs with more rights than this one, or cannot be asked, which
/// Windows answers for the same reason: its windows take no orders and say
/// nothing from here.
pub fn runs_above(pid: u32) -> bool {
    // SAFETY: the pseudo handle of this process needs no closing.
    let own = integrity(unsafe { GetCurrentProcess() });
    // SAFETY: the handle is closed below.
    let theirs = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }
        .ok()
        .and_then(|p| {
            let level = integrity(p);
            // SAFETY: opened above, closed once.
            let _ = unsafe { CloseHandle(p) };
            level
        });
    match (own, theirs) {
        (Some(own), Some(theirs)) => theirs > own,
        _ => true,
    }
}

/// The integrity level of a process: 0x2000 for an ordinary app, 0x3000 for
/// one running as administrator, 0x4000 for services.
fn integrity(process: HANDLE) -> Option<u32> {
    // SAFETY: the token is closed on every path; the buffer is aligned for and
    // at least as large as what Windows said it would write.
    unsafe {
        let mut token = HANDLE::default();
        OpenProcessToken(process, TOKEN_QUERY, &mut token).ok()?;
        let mut len = 0u32;
        let _ = GetTokenInformation(token, TokenIntegrityLevel, None, 0, &mut len);
        let mut buf = vec![0u64; (len as usize).div_ceil(8).max(1)];
        let read = GetTokenInformation(token, TokenIntegrityLevel, Some(buf.as_mut_ptr().cast()), len, &mut len);
        let _ = CloseHandle(token);
        read.ok()?;
        let sid = (*(buf.as_ptr() as *const TOKEN_MANDATORY_LABEL)).Label.Sid;
        let last = (*GetSidSubAuthorityCount(sid)).checked_sub(1)?;
        Some(*GetSidSubAuthority(sid, last as u32))
    }
}

fn show(h: HWND, how: SHOW_WINDOW_CMD, done: &dyn Fn() -> bool) -> Result<(), String> {
    // SAFETY: only asks the window's own thread; nothing waits in this call.
    let _ = unsafe { ShowWindowAsync(h, how) };
    if until(SETTLE, done) {
        return Ok(());
    }
    controllable(h)?;
    Err("The window did not follow. Its app may be busy, or may not allow that size".into())
}

fn edges(r: RECT) -> Edges {
    [r.left, r.top, r.right, r.bottom]
}

/// The window's rectangle and the part of it that is drawn.
fn bounds(h: HWND) -> Option<(Edges, Edges)> {
    let mut outer = RECT::default();
    let mut seen = RECT::default();
    // SAFETY: valid out pointers of the size stated.
    unsafe {
        GetWindowRect(h, &mut outer).ok()?;
        let drawn = DwmGetWindowAttribute(
            h,
            DWMWA_EXTENDED_FRAME_BOUNDS,
            (&raw mut seen).cast(),
            size_of::<RECT>() as u32,
        );
        if drawn.is_err() {
            seen = outer;
        }
    }
    Some((edges(outer), edges(seen)))
}

fn work_area(h: HWND) -> Option<Edges> {
    // SAFETY: a plain query; every window has a nearest monitor.
    monitor_info(unsafe { MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST) }).map(|m| edges(m.rcWork))
}

fn monitor_info(m: HMONITOR) -> Option<MONITORINFO> {
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: a sized struct; an invalid monitor fails.
    unsafe { GetMonitorInfoW(m, &mut info) }.as_bool().then_some(info)
}

/// The left or right half of the screen the window is on.
fn snap(h: HWND, right: bool) -> Result<(), String> {
    // SAFETY: a plain query.
    let zoomed = || unsafe { IsZoomed(h) }.as_bool();
    if iconic(h) || zoomed() {
        // A maximized window has other borders: measured once it is a normal one.
        show(h, SW_RESTORE, &|| !iconic(h) && !zoomed())?;
    }
    let lost = "The window closed meanwhile";
    let want = system::half(work_area(h).ok_or(lost)?, right);
    let (outer, seen) = bounds(h).ok_or(lost)?;
    let keep_size = !has_style(h, WS_THICKFRAME.0);
    let to = match keep_size {
        // A window of fixed size is only moved.
        true => [
            want[0],
            want[1],
            want[0] + seen[2] - seen[0],
            want[1] + seen[3] - seen[1],
        ],
        false => want,
    };
    place(h, system::around(to, outer, seen), keep_size)?;
    let there = || bounds(h).is_some_and(|(_, s)| s[1] == want[1] && (s[0] == want[0] || s[2] == want[2]));
    if !until(SETTLE, there) {
        controllable(h)?;
        return Err("The window did not move. Its app may not allow it".into());
    }
    // A window with a smallest size sticks out: it goes back onto the screen.
    let (outer, seen) = bounds(h).ok_or(lost)?;
    let by = system::overhang(want, seen, right);
    if by != 0 {
        place(h, [outer[0] + by, outer[1], outer[2] + by, outer[3]], true)?;
    }
    Ok(())
}

fn place(h: HWND, [l, t, r, b]: Edges, keep_size: bool) -> Result<(), String> {
    let mut flags = SWP_NOZORDER | SWP_NOOWNERZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS;
    if keep_size {
        flags |= SWP_NOSIZE;
    }
    // SAFETY: asks the window's own thread; nothing waits in this call.
    unsafe { SetWindowPos(h, None, l, t, r - l, b - t, flags) }
        .map_err(|e| refused("Windows did not move the window", &e))
}

/// WM_CLOSE, as the X button: the app may ask about unsaved work first.
fn close(h: HWND) -> Result<String, String> {
    // SAFETY: posts a message with no pointers in it.
    unsafe { PostMessageW(Some(h), WM_CLOSE, WPARAM(0), LPARAM(0)) }.map_err(|e| match e.code() {
        E_ACCESSDENIED => ADMIN.to_string(),
        _ => refused("Windows did not close the window", &e),
    })?;
    // SAFETY: plain queries; a closed window's handle is not a window.
    let gone = || unsafe { !IsWindow(Some(h)).as_bool() || !IsWindowVisible(h).as_bool() };
    Ok(match until(SETTLE, gone) {
        true => "Closed the window",
        false => "Asked the app to close its window. It may have a question first",
    }
    .into())
}

/// Brings a window to the front. Windows lets a program do that only when it
/// had the last input, so an empty, tagged mouse event goes first.
fn to_front(h: HWND) -> Result<(), String> {
    // SAFETY: plain requests on window handles; nothing waits in them.
    unsafe {
        let popup = GetLastActivePopup(h);
        let h = if popup.is_invalid() { h } else { popup };
        let nudge = INPUT {
            r#type: INPUT_MOUSE,
            Anonymous: INPUT_0 {
                mi: MOUSEINPUT {
                    dwExtraInfo: EXTRA_INFO,
                    ..Default::default()
                },
            },
        };
        send(&[nudge]);
        let _ = SetForegroundWindow(h);
        let front = || root_owner(GetForegroundWindow()) == root_owner(h);
        until(SETTLE, front)
            .then_some(())
            .ok_or_else(|| "Windows kept the other window in front. Click the one you want".into())
    }
}

/// As Win+D: everything away, and everything back the next time.
fn toggle_desktop() -> Result<(), String> {
    // SAFETY: COM is initialized on this thread by `within`.
    unsafe {
        let shell: IShellDispatch4 = CoCreateInstance(&Shell, None, CLSCTX_INPROC_SERVER)
            .map_err(|e| refused("Windows does not show the desktop", &e))?;
        shell
            .ToggleDesktop()
            .map_err(|e| refused("Windows does not show the desktop", &e))
    }
}

// -------------------------------------------------------------- screenshot

/// Take a picture of `area`, keep it with the user's other screenshots and put
/// it on the clipboard. What to tell them.
fn keep_picture(area: Edges) -> Result<String, String> {
    let (img, png) = shoot(area)?;
    save(&screenshots_folder()?, &png)?;
    Ok(match copy_picture(&png, &img) {
        Ok(()) => "Screenshot saved in Pictures",
        Err(_) => "Screenshot saved in Pictures. Another app was using the clipboard, so it is not there",
    }
    .to_string())
}

/// The screen the pointer is on.
fn screen_at_pointer() -> Edges {
    let mut p = POINT::default();
    // SAFETY: a valid out pointer.
    let known = unsafe { GetCursorPos(&mut p) }.is_ok();
    screen_at(known.then_some(p))
}

/// The screen a point is on; all of them when that cannot be told.
fn screen_at(p: Option<POINT>) -> Edges {
    // SAFETY: plain queries.
    unsafe {
        if let Some(p) = p
            && let Some(info) = monitor_info(MonitorFromPoint(p, MONITOR_DEFAULTTONULL))
        {
            return edges(info.rcMonitor);
        }
        let (x, y) = (GetSystemMetrics(SM_XVIRTUALSCREEN), GetSystemMetrics(SM_YVIRTUALSCREEN));
        [
            x,
            y,
            x + GetSystemMetrics(SM_CXVIRTUALSCREEN),
            y + GetSystemMetrics(SM_CYVIRTUALSCREEN),
        ]
    }
}

/// The picture of a part of the desktop, and the same as PNG.
pub fn shoot(area: Edges) -> Result<(Bgra, Vec<u8>), String> {
    let img = copy_screen(area)?;
    let png = jpeg::png(&img)?;
    Ok((img, png))
}

struct ScreenDc(HDC);

impl Drop for ScreenDc {
    fn drop(&mut self) {
        // SAFETY: from GetDC(None), released once.
        unsafe { ReleaseDC(None, self.0) };
    }
}

/// A memory DC with its bitmap, freed in the order GDI wants.
struct Canvas(HDC, HBITMAP);

impl Drop for Canvas {
    fn drop(&mut self) {
        // SAFETY: both made in `copy_screen`, freed once; the DC goes first,
        // so the bitmap is no longer selected into it.
        unsafe {
            let _ = DeleteDC(self.0);
            let _ = DeleteObject(self.1.into());
        }
    }
}

/// GDI and not the capture of `win::capture`: one picture needs no graphics
/// device and no yellow border, and it works in a remote session too.
fn copy_screen([l, t, r, b]: Edges) -> Result<Bgra, String> {
    const NOT_NOW: &str = "The screen cannot be captured right now. It may be locked, \
         or Windows may be showing a security prompt";
    let (w, h) = (r - l, b - t);
    if w <= 0 || h <= 0 {
        return Err("No screen is on".into());
    }
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h, // rows from the top down
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    // SAFETY: the bits belong to the bitmap and are read while `canvas` holds
    // it, after GdiFlush finished drawing into them.
    unsafe {
        let screen = ScreenDc(GetDC(None));
        if screen.0.is_invalid() {
            return Err(NOT_NOW.into());
        }
        let mut bits: *mut c_void = std::ptr::null_mut();
        let bitmap = CreateDIBSection(Some(screen.0), &info, DIB_RGB_COLORS, &mut bits, None, 0)
            .map_err(|e| refused("Not enough memory for a screenshot", &e))?;
        let canvas = Canvas(CreateCompatibleDC(Some(screen.0)), bitmap);
        if canvas.0.is_invalid() || bits.is_null() {
            return Err("Not enough memory for a screenshot".into());
        }
        SelectObject(canvas.0, bitmap.into());
        BitBlt(canvas.0, 0, 0, w, h, Some(screen.0), l, t, SRCCOPY | CAPTUREBLT).map_err(|_| NOT_NOW)?;
        let _ = GdiFlush();
        let row = w as usize * 4;
        let pixels = std::slice::from_raw_parts(bits as *const u8, row * h as usize);
        Bgra::from_rows(w as u32, h as u32, row, pixels)
    }
}

/// `Pictures\Screenshots`, where Windows keeps its own; made when missing.
fn screenshots_folder() -> Result<PathBuf, String> {
    let folder = |id: &GUID| {
        // SAFETY: the string is copied and then freed, as the call requires.
        unsafe {
            let p = SHGetKnownFolderPath(id, KF_FLAG_CREATE, None)?;
            let path = p.to_string().map(PathBuf::from);
            CoTaskMemFree(Some(p.as_ptr().cast()));
            path.map_err(|_| windows::core::Error::empty())
        }
    };
    let path = folder(&FOLDERID_Screenshots)
        .or_else(|_| folder(&FOLDERID_Pictures).map(|p| p.join("Screenshots")))
        .map_err(|e| refused("Windows does not say where your Pictures folder is", &e))?;
    std::fs::create_dir_all(&path).map_err(|e| format!("The Screenshots folder cannot be used: {e}"))?;
    Ok(path)
}

/// Writes the picture under a new name: an existing file is never replaced.
pub fn save(folder: &Path, png: &[u8]) -> Result<PathBuf, String> {
    // SAFETY: a plain read of the clock.
    let t = unsafe { GetLocalTime() };
    let at = Moment {
        year: t.wYear,
        month: t.wMonth,
        day: t.wDay,
        hour: t.wHour,
        minute: t.wMinute,
        second: t.wSecond,
    };
    let no = |e: std::io::Error| format!("The screenshot could not be saved: {e}");
    for nth in 1..=99 {
        let path = folder.join(system::screenshot_name(at, nth));
        match std::fs::OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(mut file) => {
                // A full disk leaves no half picture behind.
                return file.write_all(png).map(|_| path.clone()).map_err(|e| {
                    drop(file);
                    let _ = std::fs::remove_file(&path);
                    no(e)
                });
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(no(e)),
        }
    }
    Err("The screenshot could not be saved: too many in one second".into())
}

/// The picture on the clipboard, both as PNG and as the bitmap every app takes.
pub fn copy_picture(png: &[u8], img: &Bgra) -> Result<(), String> {
    let busy = "Another app is using the clipboard. Try again in a moment";
    // SAFETY: the clipboard is closed on every path once it was opened.
    unsafe {
        // Any app may hold it for a moment.
        if !until(Duration::from_millis(500), || OpenClipboard(None).is_ok()) {
            return Err(busy.into());
        }
        let put = EmptyClipboard().and_then(|_| {
            give(CF_DIB.0 as u32, &frame::to_dib(img))?;
            give(RegisterClipboardFormatW(w!("PNG")), png)
        });
        let _ = CloseClipboard();
        put.map_err(|e| refused("The clipboard did not take the picture", &e))
    }
}

/// Hands a copy of `data` to the open clipboard.
fn give(format: u32, data: &[u8]) -> windows::core::Result<()> {
    // SAFETY: the block is as large as `data` and locked while it is filled.
    // The clipboard owns it once it was taken; otherwise it is freed here.
    unsafe {
        let block: HGLOBAL = GlobalAlloc(GMEM_MOVEABLE, data.len())?;
        let to = GlobalLock(block);
        if to.is_null() {
            let e = windows::core::Error::from_thread();
            let _ = GlobalFree(Some(block));
            return Err(e);
        }
        std::ptr::copy_nonoverlapping(data.as_ptr(), to.cast::<u8>(), data.len());
        let _ = GlobalUnlock(block);
        SetClipboardData(format, Some(HANDLE(block.0)))
            .map(|_| ())
            .inspect_err(|_| {
                let _ = GlobalFree(Some(block));
            })
    }
}

// ------------------------------------------------------------------- power

/// Runs `job` with the right to shut down, which a program has but must
/// switch on. It is off again when this returns.
fn with_shutdown_right<T>(job: impl FnOnce() -> windows::core::Result<T>) -> Result<T, String> {
    const DENIED: &str = "This account may not do that. Ask whoever looks after this computer";
    // SAFETY: the token is this process's own and closed below.
    unsafe {
        let mut token = HANDLE::default();
        OpenProcessToken(GetCurrentProcess(), TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY, &mut token).map_err(|_| DENIED)?;
        let mut id = LUID::default();
        let switch = |id: LUID, on: TOKEN_PRIVILEGES_ATTRIBUTES| {
            let want = TOKEN_PRIVILEGES {
                PrivilegeCount: 1,
                Privileges: [LUID_AND_ATTRIBUTES {
                    Luid: id,
                    Attributes: on,
                }],
            };
            // The call succeeds even when the account lacks the right; the last error tells.
            SetLastError(WIN32_ERROR(0));
            AdjustTokenPrivileges(token, false, Some(&want), 0, None, None).is_ok() && GetLastError().is_ok()
        };
        let allowed =
            LookupPrivilegeValueW(None, SE_SHUTDOWN_NAME, &mut id).is_ok() && switch(id, SE_PRIVILEGE_ENABLED);
        let result = allowed.then(job);
        if allowed {
            switch(id, TOKEN_PRIVILEGES_ATTRIBUTES(0));
        }
        let _ = CloseHandle(token);
        result.ok_or(DENIED)?.map_err(|e| refused("Windows did not do it", &e))
    }
}

/// Never forced: every app may still ask about unsaved work, and Windows
/// shows which one holds it up.
fn leave(how: EXIT_WINDOWS_FLAGS, text: &str) -> Result<String, String> {
    // SAFETY: a request; Windows does the rest after this returns.
    with_shutdown_right(|| unsafe { ExitWindowsEx(how, SHTDN_REASON_MAJOR_OTHER | SHTDN_REASON_FLAG_PLANNED) })?;
    Ok(text.into())
}

/// The call returns only after the computer woke up again, so it has a thread
/// of its own, and only an early refusal is waited for.
fn sleep() -> Result<String, String> {
    let (tx, rx) = channel();
    std::thread::Builder::new()
        .name("freefall-sleep".into())
        .spawn(move || {
            let slept = with_shutdown_right(|| {
                // SAFETY: suspend, not hibernate; wake timers stay on.
                match unsafe { SetSuspendState(false, false, false) } {
                    true => Ok(()),
                    false => Err(windows::core::Error::from_thread()),
                }
            });
            let _ = tx.send(slept);
        })
        .map_err(|e| format!("Windows could not start a thread: {e}"))?;
    match rx.recv_timeout(Duration::from_millis(1500)) {
        Ok(Err(e)) => Err(e),
        _ => Ok("Going to sleep".into()),
    }
}

fn battery() -> Result<String, String> {
    let mut s = SYSTEM_POWER_STATUS::default();
    // SAFETY: a valid out pointer.
    unsafe { GetSystemPowerStatus(&mut s) }.map_err(|e| refused("Windows does not say how the battery is", &e))?;
    Ok(system::battery_text(Battery::read(
        s.ACLineStatus,
        s.BatteryFlag,
        s.BatteryLifePercent,
        s.BatteryLifeTime,
    )))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_job_that_hangs_costs_a_message_not_the_session() {
        let started = Instant::now();
        let slow = within(Duration::from_millis(50), || {
            std::thread::sleep(Duration::from_secs(2));
            Ok(())
        });
        assert!(slow.unwrap_err().contains("did not answer in time"));
        assert!(started.elapsed() < Duration::from_secs(1));
        assert_eq!(within(PATIENCE, || Ok(7)), Ok(7));
    }

    #[test]
    fn this_process_is_not_above_itself_and_a_protected_one_is() {
        assert!(!runs_above(std::process::id()));
        assert!(runs_above(4), "the System process");
        assert!(runs_above(0));
    }

    #[test]
    fn timers_are_the_engines() {
        let mut s = WinSystem::new(&[]);
        assert!(s.run(&SystemAction::TimerCancel, None).unwrap_err().contains("engine"));
    }

    #[test]
    fn an_app_that_was_closed_is_said_so() {
        let gone = TargetBinding {
            pid: std::process::id(),
            start_time: 1,
        };
        let e = WinSystem::new(&[])
            .run(&SystemAction::Window(WindowMove::Maximize), Some(gone))
            .unwrap_err();
        assert_eq!(e, "That app was closed");
    }
}
