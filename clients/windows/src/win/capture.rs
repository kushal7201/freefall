//! Windows.Graphics.Capture. Full screen (the default): one capture item for
//! the chosen monitor. Only one app (Private mode, or a frame of the app
//! worked in while it is behind another): one item per top-level window of
//! that app instance, composited on black; no window means no frame, and a
//! failed window capture means no frame (never a fallback to the monitor).
//! Password fields are blacked out of both before scaling. D3D11 staging
//! readback, then JPEG through WIC; a picture that did not change is neither
//! read back nor encoded again.
//!
//! While the desktop is out of reach (locked, a security prompt, the screen
//! off) there is no frame but an error that says so, and what was captured
//! before is dropped. The next frame after that starts afresh, as after a
//! lost graphics device.
//!
//! Capture sessions stay open between frames, so Windows keeps its yellow
//! capture border around what is being shared for the whole run: the
//! system's own live indicator, next to the client's disclosure line.

use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use freefall_client_core::backend::{Capture, Frame};
use freefall_client_core::privacy::{CapturePlan, TargetBinding, WindowInfo};
use freefall_client_core::protocol::DisplayInfo;
use windows::Graphics::Capture::{
    Direct3D11CaptureFrame, Direct3D11CaptureFramePool, GraphicsCaptureItem, GraphicsCaptureSession,
};
use windows::Graphics::DirectX::Direct3D11::IDirect3DDevice;
use windows::Graphics::DirectX::DirectXPixelFormat;
use windows::Graphics::SizeInt32;
use windows::Win32::Foundation::{E_INVALIDARG, HANDLE, HMODULE, LPARAM, RECT};
use windows::Win32::Graphics::Direct3D::{D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP};
use windows::Win32::Graphics::Direct3D11::{
    D3D11_CPU_ACCESS_READ, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_MAP_READ, D3D11_MAPPED_SUBRESOURCE,
    D3D11_SDK_VERSION, D3D11_TEXTURE2D_DESC, D3D11_USAGE_STAGING, D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext,
    ID3D11Multithread, ID3D11Texture2D,
};
use windows::Win32::Graphics::Dxgi::IDXGIDevice;
use windows::Win32::Graphics::Gdi::{EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFO};
use windows::Win32::System::Power::{
    DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS, HPOWERNOTIFY, POWERBROADCAST_SETTING, PowerSettingRegisterNotification,
    PowerSettingUnregisterNotification,
};
use windows::Win32::System::RemoteDesktop::{
    ProcessIdToSessionId, WTS_CURRENT_SESSION, WTS_SESSIONSTATE_LOCK, WTSFreeMemory, WTSINFOEXW,
    WTSQuerySessionInformationW, WTSSessionInfoEx,
};
use windows::Win32::System::Threading::GetCurrentProcessId;
use windows::Win32::System::WinRT::Direct3D11::{CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess};
use windows::Win32::System::WinRT::Graphics::Capture::IGraphicsCaptureItemInterop;
use windows::Win32::UI::WindowsAndMessaging::{DEVICE_NOTIFY_CALLBACK, MONITORINFOF_PRIMARY, PBT_POWERSETTINGCHANGE};
use windows::core::{BOOL, GUID, Interface, PWSTR};

use super::jpeg::Jpeg;
use super::{ax, probe};
use crate::frame::{self, Bgra, Desk, Layer};
use crate::winlist;

const FORMAT: DirectXPixelFormat = DirectXPixelFormat::B8G8R8A8UIntNormalized;
const FIRST_FRAME_WAIT: Duration = Duration::from_secs(2);
/// Windows captures no tool windows: tips, palettes, some menus.
const NOT_CAPTURABLE: &str = "capture: Windows does not capture this kind of window";
/// Pictures Windows keeps ready for a stream.
const QUEUE: i32 = 2;
/// Two refreshes of a 60 Hz screen: how long a newer picture than the queued
/// ones takes to come.
const NEWER_WAIT: Duration = Duration::from_millis(34);

fn err(what: &'static str) -> impl Fn(windows::core::Error) -> String {
    move |e| format!("capture: {what}: {e}")
}

struct D3d {
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    winrt: IDirect3DDevice,
}

/// A texture the processor can read, kept for the next frame of that size.
struct Staging {
    texture: ID3D11Texture2D,
    size: [u32; 2],
}

impl D3d {
    fn new() -> Result<D3d, String> {
        let mut device: Option<ID3D11Device> = None;
        let mut context: Option<ID3D11DeviceContext> = None;
        let mut create = |driver| {
            // SAFETY: out pointers are valid for the call.
            unsafe {
                D3D11CreateDevice(
                    None,
                    driver,
                    HMODULE::default(),
                    D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                    None,
                    D3D11_SDK_VERSION,
                    Some(&mut device),
                    None,
                    Some(&mut context),
                )
            }
        };
        // A remote session or a driver that is being replaced has no hardware
        // device; Windows' software one captures too.
        create(D3D_DRIVER_TYPE_HARDWARE)
            .or_else(|_| create(D3D_DRIVER_TYPE_WARP))
            .map_err(err("D3D11 device"))?;
        let device = device.ok_or("capture: no D3D11 device")?;
        let context = context.ok_or("capture: no D3D11 context")?;
        // The frame pools are free-threaded: Windows uses this device from its
        // capture thread while ours copies and maps on the immediate context.
        // The immediate context is not thread-safe on its own.
        let guard: ID3D11Multithread = context.cast().map_err(err("D3D11 multithread"))?;
        // SAFETY: a valid context; the call only sets a flag.
        let _ = unsafe { guard.SetMultithreadProtected(true) };
        let dxgi: IDXGIDevice = device.cast().map_err(err("DXGI device"))?;
        // SAFETY: a valid DXGI device.
        let winrt: IDirect3DDevice = unsafe { CreateDirect3D11DeviceFromDXGIDevice(&dxgi) }
            .and_then(|i| i.cast())
            .map_err(err("WinRT device"))?;
        Ok(D3d { device, context, winrt })
    }

    /// Read a captured texture into `picture`; whether anything changed.
    fn read(
        &self,
        texture: &ID3D11Texture2D,
        size: SizeInt32,
        kept: &mut Option<Staging>,
        picture: &mut Bgra,
    ) -> Result<bool, String> {
        let mut desc = D3D11_TEXTURE2D_DESC::default();
        // SAFETY: valid out pointer; the staging texture is created, copied,
        // mapped and unmapped on this thread, and read only while mapped.
        unsafe {
            texture.GetDesc(&mut desc);
            let full = [desc.Width, desc.Height];
            if kept.as_ref().is_none_or(|k| k.size != full) {
                desc.Usage = D3D11_USAGE_STAGING;
                desc.BindFlags = 0;
                desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
                desc.MiscFlags = 0;
                let mut staging: Option<ID3D11Texture2D> = None;
                self.device
                    .CreateTexture2D(&desc, None, Some(&mut staging))
                    .map_err(err("staging texture"))?;
                *kept = Some(Staging {
                    texture: staging.ok_or("capture: no staging texture")?,
                    size: full,
                });
            }
            let staging = &kept.as_ref().ok_or("capture: no staging texture")?.texture;
            self.context.CopyResource(staging, texture);
            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            self.context
                .Map(staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped))
                .map_err(err("map"))?;
            let w = (size.Width.max(1) as u32).min(desc.Width);
            let h = (size.Height.max(1) as u32).min(desc.Height);
            let pitch = mapped.RowPitch as usize;
            let row = w as usize * 4;
            // D3D11 guarantees `pitch` bytes per row except the last, which
            // may end right after its pixels: never claim more than that.
            let changed = if mapped.pData.is_null() || h == 0 || row == 0 || pitch < row {
                Err("capture: short texture readback".into())
            } else {
                let len = pitch * (h as usize - 1) + row;
                let bytes = std::slice::from_raw_parts(mapped.pData as *const u8, len);
                picture.refill(w, h, pitch, bytes)
            };
            self.context.Unmap(staging, 0);
            changed
        }
    }

    /// The graphics driver was restarted or updated: everything made on this
    /// device is useless.
    fn lost(&self) -> bool {
        // SAFETY: a plain query on a live object.
        unsafe { self.device.GetDeviceRemovedReason() }.is_err()
    }
}

/// One open capture: an item (monitor or window), its frame pool and session,
/// and the last picture (Windows only sends one when something changed).
struct Stream {
    pool: Direct3D11CaptureFramePool,
    session: GraphicsCaptureSession,
    size: SizeInt32,
    staging: Option<Staging>,
    picture: Bgra,
    /// Counts the different pictures; 0 before the first one.
    serial: u64,
}

impl Stream {
    fn open(d3d: &D3d, item: GraphicsCaptureItem) -> Result<Stream, String> {
        let size = item.Size().map_err(err("item size"))?;
        let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(&d3d.winrt, FORMAT, QUEUE, size)
            .map_err(err("frame pool"))?;
        let session = pool.CreateCaptureSession(&item).map_err(err("session"))?;
        session.StartCapture().map_err(err("start"))?;
        Ok(Stream {
            pool,
            session,
            size,
            staging: None,
            picture: Bgra::black(0, 0),
            serial: 0,
        })
    }

    /// The newest queued frame and how many were waiting; the older ones are
    /// given back.
    fn take(&self) -> (Option<Direct3D11CaptureFrame>, i32) {
        let (mut newest, mut n) = (None::<Direct3D11CaptureFrame>, 0);
        while let Ok(f) = self.pool.TryGetNextFrame() {
            n += 1;
            if let Some(old) = newest.replace(f) {
                let _ = old.Close();
            }
        }
        (newest, n)
    }

    /// Bring `picture` up to date. Waits for the very first one; later, an
    /// unchanged screen sends nothing and the last one stands.
    fn update(&mut self, d3d: &D3d) -> Result<(), String> {
        let began = Instant::now();
        loop {
            let (mut newest, waiting) = self.take();
            // A full queue takes no more: these are the first changes since
            // the last look, not the latest. Now that there is room again,
            // Windows sends the screen as it is.
            let full = waiting >= QUEUE;
            let until = Instant::now() + NEWER_WAIT;
            while full && Instant::now() < until {
                std::thread::sleep(Duration::from_millis(4));
                if let (Some(newer), _) = self.take() {
                    if let Some(old) = newest.replace(newer) {
                        let _ = old.Close();
                    }
                    break;
                }
            }
            if let Some(f) = newest {
                self.read(d3d, f)?;
            }
            if self.serial > 0 {
                return Ok(());
            }
            if began.elapsed() >= FIRST_FRAME_WAIT {
                return Err("capture: Windows sent no picture of it".into());
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    fn read(&mut self, d3d: &D3d, f: Direct3D11CaptureFrame) -> Result<(), String> {
        let content = f.ContentSize().map_err(err("content size"))?;
        if !frame::has_pixels(content.Width, content.Height) {
            // A minimized or mid-resize window sends an empty frame: skip it
            // (Recreate would fail with E_INVALIDARG) and keep the last
            // picture, as for an unchanged screen.
            let _ = f.Close();
            return Ok(());
        }
        let surface = f.Surface().map_err(err("surface"))?;
        let access: IDirect3DDxgiInterfaceAccess = surface.cast().map_err(err("surface access"))?;
        // SAFETY: the surface wraps a D3D11 texture on our device.
        let texture: ID3D11Texture2D = unsafe { access.GetInterface() }.map_err(err("texture"))?;
        let changed = d3d.read(&texture, content, &mut self.staging, &mut self.picture);
        let _ = f.Close();
        if content.Width != self.size.Width || content.Height != self.size.Height {
            // The window or monitor changed size: new buffers for the next frames.
            self.pool
                .Recreate(&d3d.winrt, FORMAT, QUEUE, content)
                .map_err(err("recreate"))?;
            self.size = content;
        }
        if changed? || self.serial == 0 {
            self.serial += 1;
        }
        Ok(())
    }
}

impl Drop for Stream {
    fn drop(&mut self) {
        let _ = self.session.Close();
        let _ = self.pool.Close();
    }
}

/// The screen of this session is switched off, as Windows last said.
static DARK: AtomicBool = AtomicBool::new(false);
/// GUID_SESSION_DISPLAY_STATUS: 0 off, 1 on, 2 dimmed.
const DISPLAY_STATUS: GUID = GUID::from_u128(0x2b84c20e_ad23_4ddf_93db_05ffbd7efca5);

unsafe extern "system" fn display_changed(_: *const c_void, event: u32, setting: *const c_void) -> u32 {
    if event == PBT_POWERSETTINGCHANGE && !setting.is_null() {
        // SAFETY: this event carries a POWERBROADCAST_SETTING.
        let s = unsafe { &*(setting as *const POWERBROADCAST_SETTING) };
        if s.PowerSetting == DISPLAY_STATUS && s.DataLength >= 1 {
            DARK.store(s.Data[0] == 0, Ordering::SeqCst);
        }
    }
    0
}

/// Windows' news about the screen going off and on, for as long as this lives.
struct ScreenWatch {
    handle: isize,
    _how: Box<DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS>,
}

impl ScreenWatch {
    /// None when Windows does not tell: the screen then counts as on.
    fn start() -> Option<ScreenWatch> {
        let how = Box::new(DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS {
            Callback: Some(display_changed),
            Context: std::ptr::null_mut(),
        });
        let mut handle: *mut c_void = std::ptr::null_mut();
        // SAFETY: `how` outlives the registration; the callback only stores a flag.
        let status = unsafe {
            PowerSettingRegisterNotification(
                &DISPLAY_STATUS,
                DEVICE_NOTIFY_CALLBACK,
                HANDLE((&raw const *how) as *mut c_void),
                &mut handle,
            )
        };
        status.is_ok().then_some(ScreenWatch {
            handle: handle as isize,
            _how: how,
        })
    }
}

impl Drop for ScreenWatch {
    fn drop(&mut self) {
        // SAFETY: registered in `start`, ended once.
        let _ = unsafe { PowerSettingUnregisterNotification(HPOWERNOTIFY(self.handle)) };
    }
}

/// The user locked this session.
fn locked() -> bool {
    let mut buf = PWSTR::null();
    let mut len = 0u32;
    // SAFETY: Windows allocates the buffer; it is read within its length and
    // freed once.
    unsafe {
        if WTSQuerySessionInformationW(None, WTS_CURRENT_SESSION, WTSSessionInfoEx, &mut buf, &mut len).is_err()
            || buf.is_null()
        {
            return false;
        }
        let info = buf.0 as *const WTSINFOEXW;
        let locked = len as usize >= size_of::<WTSINFOEXW>()
            && (*info).Level == 1
            && (*info).Data.WTSInfoExLevel1.SessionFlags as u32 == WTS_SESSIONSTATE_LOCK;
        WTSFreeMemory(buf.0.cast());
        locked
    }
}

/// Whether there is a desktop to capture right now.
fn desk() -> Desk {
    Desk {
        locked: locked(),
        away: !ax::on_our_desktop(),
        dark: DARK.load(Ordering::SeqCst),
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Monitor {
    handle: HMONITOR,
    /// `[left, top, right, bottom]`, physical pixels.
    rect: [i32; 4],
}

unsafe extern "system" fn collect_monitor(m: HMONITOR, _: HDC, _: *mut RECT, lparam: LPARAM) -> BOOL {
    // SAFETY: lparam is the &mut Vec<(HMONITOR, bool, RECT)> passed below.
    let out = unsafe { &mut *(lparam.0 as *mut Vec<(HMONITOR, bool, RECT)>) };
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: valid monitor handle from the enumeration and a sized struct.
    if unsafe { GetMonitorInfoW(m, &mut info) }.as_bool() {
        out.push((m, info.dwFlags & MONITORINFOF_PRIMARY != 0, info.rcMonitor));
    }
    BOOL(1)
}

/// Monitors, the primary first: display 1 is the primary monitor.
fn monitors() -> Vec<Monitor> {
    let mut found: Vec<(HMONITOR, bool, RECT)> = Vec::new();
    // SAFETY: the callback only pushes into `found`, which outlives the call.
    let _ = unsafe { EnumDisplayMonitors(None, None, Some(collect_monitor), LPARAM(&mut found as *mut _ as isize)) };
    found.sort_by_key(|(_, primary, r)| (!primary, r.left, r.top));
    found
        .into_iter()
        .map(|(handle, _, r)| Monitor {
            handle,
            rect: [r.left, r.top, r.right, r.bottom],
        })
        .collect()
}

/// What a frame was made of. The same again is the same picture.
#[derive(Clone, PartialEq)]
struct Recipe {
    region: [f64; 4],
    hide: Vec<[f64; 4]>,
    owner: Option<TargetBinding>,
    parts: Vec<Part>,
}

/// One stream's share of a frame: where its picture sits, what is kept of it,
/// and which of its pictures it was.
#[derive(Clone, Copy, PartialEq)]
struct Part {
    stream: isize,
    rect: [f64; 4],
    keep: [f64; 4],
    serial: u64,
}

pub struct WinCapture {
    /// None after the graphics device was lost: the next frame makes a new one.
    d3d: Option<D3d>,
    jpeg: Jpeg,
    monitors: Vec<Monitor>,
    /// Open streams: monitors keyed by -(display id), windows by HWND.
    streams: HashMap<isize, Stream>,
    /// The app instance of a plan that names none.
    target: Option<TargetBinding>,
    last: Option<(Recipe, Frame)>,
    blank: Option<(u32, u32, Vec<u8>)>,
    _watch: Option<ScreenWatch>,
}

impl WinCapture {
    /// `target`: the bound app instance of Private mode, for a plan without
    /// its own (`CapturePlan::of`).
    pub fn new(target: Option<TargetBinding>) -> Result<WinCapture, String> {
        let mut session = 0u32;
        // SAFETY: a plain out-parameter call on this process's own id.
        let session = unsafe { ProcessIdToSessionId(GetCurrentProcessId(), &mut session) }
            .ok()
            .map(|_| session);
        let supported =
            GraphicsCaptureSession::IsSupported().map_err(|e| format!("{} ({:#010x})", e.message(), e.code().0));
        if let Some(why) = frame::capture_unavailable(session, supported) {
            return Err(why);
        }
        let monitors = monitors();
        if monitors.is_empty() {
            return Err("capture: no monitor".into());
        }
        Ok(WinCapture {
            d3d: Some(D3d::new()?),
            jpeg: Jpeg::new()?,
            monitors,
            streams: HashMap::new(),
            target,
            last: None,
            blank: None,
            _watch: ScreenWatch::start(),
        })
    }

    fn interop() -> Result<IGraphicsCaptureItemInterop, String> {
        windows::core::factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>().map_err(err("interop"))
    }

    /// Re-enumerate monitors and drop streams whose layout moved (#748).
    /// The session calls this at the top of every capture cycle, so
    /// bounds, the display list and the frame crop can never disagree
    /// with live window/input coordinates. Cheap (EnumDisplayMonitors
    /// only); a failed enumeration keeps the last known layout.
    fn refresh_layout(&mut self) {
        let fresh = monitors();
        if fresh.is_empty() {
            return;
        }
        let old_pairs: Vec<(isize, [i32; 4])> = self.monitors.iter().map(|m| (m.handle.0 as isize, m.rect)).collect();
        let new_pairs: Vec<(isize, [i32; 4])> = fresh.iter().map(|m| (m.handle.0 as isize, m.rect)).collect();
        for key in winlist::stale_monitor_keys(&old_pairs, &new_pairs) {
            self.streams.remove(&key);
        }
        self.monitors = fresh;
    }

    /// The stream's picture as it is now. `item` is asked for only when the
    /// stream is not open yet.
    fn look(&mut self, key: isize, item: impl FnOnce() -> Result<GraphicsCaptureItem, String>) -> Result<u64, String> {
        if self.d3d.is_none() {
            self.d3d = Some(D3d::new()?);
        }
        let d3d = self.d3d.as_ref().ok_or("capture: no graphics device")?;
        if let Entry::Vacant(place) = self.streams.entry(key) {
            place.insert(Stream::open(d3d, item()?)?);
        }
        let stream = self.streams.get_mut(&key).ok_or("capture: no stream")?;
        stream.update(d3d)?;
        Ok(stream.serial)
    }

    /// Let go of everything captured so far; the next frame starts afresh.
    fn start_over(&mut self) {
        self.streams.clear();
        self.last = None;
        if self.d3d.as_ref().is_none_or(D3d::lost) {
            self.d3d = None;
        }
    }

    /// The frame of `recipe`: the last one when nothing in it changed.
    fn frame(&mut self, recipe: Recipe) -> Result<Frame, String> {
        if let Some((made_of, frame)) = &self.last
            && *made_of == recipe
        {
            return Ok(frame.clone());
        }
        let picture = |p: &Part| {
            self.streams
                .get(&p.stream)
                .map(|s| &s.picture)
                .ok_or("capture: no stream")
        };
        let mut img = match (recipe.owner, &recipe.parts[..]) {
            (None, [screen]) => {
                let at = [screen.rect[0], screen.rect[1]];
                frame::full_screen(picture(screen)?, at, recipe.region, &recipe.hide)?
            }
            (None, _) => return Err("capture: no picture of the screen".into()),
            (Some(_), parts) => {
                let layers = parts
                    .iter()
                    .map(|p| {
                        Ok(Layer {
                            image: picture(p)?,
                            origin: [p.rect[0], p.rect[1]],
                            keep: p.keep,
                        })
                    })
                    .collect::<Result<Vec<Layer>, String>>()?;
                let mut img = frame::composite(recipe.region, &layers);
                frame::black_out(&mut img, [recipe.region[0], recipe.region[1]], &recipe.hide);
                img
            }
        };
        img = frame::fit(img, frame::MAX_EDGE);
        let frame = Frame {
            jpeg: self.jpeg.encode(&img)?,
            width: img.width,
            height: img.height,
            owner: recipe.owner,
        };
        self.last = Some((recipe, frame.clone()));
        Ok(frame)
    }

    /// The monitor, cropped to the plan's region.
    fn screen(&mut self, display: u32, plan: &CapturePlan) -> Result<Frame, String> {
        self.refresh_layout();
        let m = *self
            .monitors
            .get(display.wrapping_sub(1) as usize)
            .ok_or("capture: unknown display")?;
        let stream = -(display as isize);
        let serial = self.look(stream, || {
            // SAFETY: a monitor handle from EnumDisplayMonitors.
            unsafe { Self::interop()?.CreateForMonitor(m.handle) }.map_err(err("monitor item"))
        })?;
        let rect = [
            m.rect[0] as f64,
            m.rect[1] as f64,
            (m.rect[2] - m.rect[0]) as f64,
            (m.rect[3] - m.rect[1]) as f64,
        ];
        self.frame(Recipe {
            region: plan.region,
            hide: plan.hide.clone(),
            owner: None,
            parts: vec![Part {
                stream,
                rect,
                keep: plan.region,
                serial,
            }],
        })
    }

    /// Only `target`'s own windows, each from its own capture item. Anything
    /// missing fails closed.
    fn windows_of(&mut self, target: TargetBinding, keep: &[[f64; 4]], plan: &CapturePlan) -> Result<Frame, String> {
        // The app the window belongs to (a Store app frame: the app, not the frame host).
        let theirs = |hwnd: isize| {
            let (pid, _) = probe::owner_of(probe::hwnd(hwnd));
            pid == target.pid && probe::start_time(pid) == Some(target.start_time)
        };
        let windows = probe::windows();
        let mut parts: Vec<Part> = Vec::new();
        for (hwnd, rect) in winlist::paint_order(&windows, target) {
            if !theirs(hwnd) {
                return Err("capture: a window changed owner".into());
            }
            parts.extend(keep.iter().filter_map(|k| intersect(rect, *k)).map(|keep| Part {
                stream: hwnd,
                rect,
                keep,
                serial: 0,
            }));
        }
        // Close streams of windows that are gone; the monitor streams stay.
        self.streams
            .retain(|k, _| *k < 0 || parts.iter().any(|p| p.stream == *k));
        let mut seen: Vec<Part> = Vec::new();
        for mut part in parts {
            let serial = self.look(part.stream, || {
                // SAFETY: a top-level window handle of the target, checked above.
                unsafe { Self::interop()?.CreateForWindow(probe::hwnd(part.stream)) }.map_err(|e| match e.code() {
                    E_INVALIDARG => NOT_CAPTURABLE.into(),
                    _ => err("window item")(e),
                })
            });
            // Left out, the picture shows the app's window under it: nothing
            // of another app, and better than no picture while a tip is open.
            if serial.as_ref().is_err_and(|e| e == NOT_CAPTURABLE) {
                continue;
            }
            part.serial = serial?;
            // Checked again after the read: a Store frame can be handed to
            // another app between the check above and the capture. Its pixels
            // are dropped, never composited.
            if theirs(part.stream) {
                seen.push(part);
            } else {
                self.streams.remove(&part.stream);
            }
        }
        seen.retain(|p| self.streams.contains_key(&p.stream));
        if seen.is_empty() {
            return Err("capture: no window of the target app on screen".into());
        }
        self.frame(Recipe {
            region: plan.region,
            hide: plan.hide.clone(),
            owner: Some(target),
            parts: seen,
        })
    }

    fn take(&mut self, display: u32, plan: &CapturePlan) -> Result<Frame, String> {
        match &plan.keep {
            None => self.screen(display, plan),
            Some(keep) => {
                let target = plan
                    .of
                    .or(self.target)
                    .ok_or("capture: Private mode without a bound target")?;
                self.windows_of(target, keep, plan)
            }
        }
    }
}

fn intersect(a: [f64; 4], b: [f64; 4]) -> Option<[f64; 4]> {
    let x1 = a[0].max(b[0]);
    let y1 = a[1].max(b[1]);
    let x2 = (a[0] + a[2]).min(b[0] + b[2]);
    let y2 = (a[1] + a[3]).min(b[1] + b[3]);
    (x2 > x1 && y2 > y1).then_some([x1, y1, x2 - x1, y2 - y1])
}

impl Capture for WinCapture {
    fn refresh(&mut self) {
        self.refresh_layout();
    }

    fn displays(&self) -> Vec<DisplayInfo> {
        // Per-monitor DPI aware: points are physical pixels on Windows.
        self.monitors
            .iter()
            .enumerate()
            .map(|(i, m)| DisplayInfo {
                id: i as u32 + 1,
                width_pt: (m.rect[2] - m.rect[0]) as f64,
                height_pt: (m.rect[3] - m.rect[1]) as f64,
                scale: 1.0,
                origin: [m.rect[0] as f64, m.rect[1] as f64],
            })
            .collect()
    }

    fn display_bounds(&self, display: u32) -> Option<[f64; 4]> {
        // Layout is refreshed by the session (refresh()) before this read
        // each capture cycle; never the startup layout (#748).
        let m = self.monitors.get(display.checked_sub(1)? as usize)?;
        Some([
            m.rect[0] as f64,
            m.rect[1] as f64,
            (m.rect[2] - m.rect[0]) as f64,
            (m.rect[3] - m.rect[1]) as f64,
        ])
    }

    fn windows(&self) -> Vec<WindowInfo> {
        probe::windows().into_iter().map(|(_, w)| w).collect()
    }

    fn grab(&mut self, display: u32, plan: &CapturePlan) -> Result<Frame, String> {
        if let Some(why) = frame::paused(desk()) {
            // What the streams hold is from before, and stays out of any frame.
            self.start_over();
            return Err(why);
        }
        self.take(display, plan).or_else(|first| {
            let device_lost = self.d3d.as_ref().is_none_or(D3d::lost);
            self.start_over();
            // Nothing is wrong with the plan: a new device shows the same.
            if device_lost {
                self.take(display, plan)
            } else {
                Err(first)
            }
        })
    }

    fn blank(&mut self, width: u32, height: u32) -> Option<Vec<u8>> {
        const GRAY: u8 = 128;
        if let Some((w, h, jpeg)) = &self.blank
            && (*w, *h) == (width, height)
        {
            return Some(jpeg.clone());
        }
        if width == 0 || height == 0 {
            return None;
        }
        let mut img = Bgra::black(width, height);
        for px in img.data.chunks_exact_mut(4) {
            px[..3].fill(GRAY);
        }
        let jpeg = self.jpeg.encode(&img).ok()?;
        self.blank = Some((width, height, jpeg.clone()));
        Some(jpeg)
    }
}
