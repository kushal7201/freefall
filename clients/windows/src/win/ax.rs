//! UI Automation on the bound target only: its own top-level windows, read
//! level by level in a bounded time ([`crate::uiread`]), then `uia::to_ax`.
//! Field values are read afterwards for plain text fields only; a password
//! field, and anything under one, is never read.
//!
//! A Store app is read from its CoreWindow (winlist::owner), never from the
//! frame host that draws every Store app.
//!
//! Nothing here hangs with an app that does: UI Automation waits up to 20
//! seconds for one by default, so every call gets its own short limit, a
//! window that does not answer a plain message is not asked at all, and a
//! read keeps what it has when its time is over.
//!
//! Acting never touches the pointer: InvokePattern, TogglePattern,
//! SelectionItemPattern, ExpandCollapsePattern, ValuePattern.SetValue and
//! SetFocus on the element the session picked from the table, and as the last
//! press choice LegacyIAccessible DoDefaultAction (classic Win32 controls with
//! none of those patterns). One action is chosen in `uia::plan_act`; never a
//! password field. Whether the app did it is checked where it can be told.

use std::collections::HashMap;
use std::ffi::c_void;
use std::time::{Duration, Instant};

use freefall_client_core::backend::{Accessibility, AxAction, Focus};
use freefall_client_core::privacy::{self, AxNode, TargetBinding};
use freefall_client_core::protocol::AxElement;
use windows::Win32::Foundation::{CloseHandle, E_FAIL, HANDLE, HWND, LPARAM, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{MONITOR_DEFAULTTONEAREST, MonitorFromRect};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Accessibility::{
    CUIAutomation8, ExpandCollapseState_Collapsed, ExpandCollapseState_Expanded, IUIAutomation2,
    IUIAutomationCacheRequest, IUIAutomationElement, IUIAutomationElementArray, IUIAutomationExpandCollapsePattern,
    IUIAutomationInvokePattern, IUIAutomationLegacyIAccessiblePattern, IUIAutomationSelectionItemPattern,
    IUIAutomationTextPattern, IUIAutomationTextRange, IUIAutomationTogglePattern, IUIAutomationTreeWalker,
    IUIAutomationValuePattern, TextPatternRangeEndpoint_End, TextPatternRangeEndpoint_Start, TreeScope,
    TreeScope_Children, TreeScope_Element, TreeScope_Subtree, UIA_AriaPropertiesPropertyId, UIA_AutomationIdPropertyId,
    UIA_BoundingRectanglePropertyId, UIA_ClassNamePropertyId, UIA_ControlTypePropertyId, UIA_E_ELEMENTNOTAVAILABLE,
    UIA_E_ELEMENTNOTENABLED, UIA_E_TIMEOUT, UIA_ExpandCollapseExpandCollapseStatePropertyId,
    UIA_ExpandCollapsePatternId, UIA_FrameworkIdPropertyId, UIA_HelpTextPropertyId, UIA_InvokePatternId,
    UIA_IsDialogPropertyId, UIA_IsEnabledPropertyId, UIA_IsExpandCollapsePatternAvailablePropertyId,
    UIA_IsInvokePatternAvailablePropertyId, UIA_IsOffscreenPropertyId, UIA_IsPasswordPropertyId,
    UIA_IsSelectionItemPatternAvailablePropertyId, UIA_IsTogglePatternAvailablePropertyId,
    UIA_IsValuePatternAvailablePropertyId, UIA_LegacyIAccessibleDefaultActionPropertyId,
    UIA_LegacyIAccessiblePatternId, UIA_NamePropertyId, UIA_PROPERTY_ID, UIA_ProcessIdPropertyId,
    UIA_ScrollVerticalScrollPercentPropertyId, UIA_ScrollVerticalViewSizePropertyId,
    UIA_SelectionItemIsSelectedPropertyId, UIA_SelectionItemPatternId, UIA_TextPatternId, UIA_TogglePatternId,
    UIA_ToggleToggleStatePropertyId, UIA_ValueIsReadOnlyPropertyId, UIA_ValuePatternId, UIA_ValueValuePropertyId,
    UIA_WindowIsModalPropertyId,
};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::WindowsAndMessaging::{
    CB_GETDROPPEDSTATE, CB_SHOWDROPDOWN, FindWindowExW, GetCursorPos, GetForegroundWindow, GetWindowRect, IsIconic,
    SMTO_ABORTIFHUNG, SendMessageTimeoutW, WM_NULL,
};
use windows::core::{BSTR, HRESULT, HSTRING, PCWSTR, w};

use super::{probe, system};
use crate::uia::{self, Patterns, UiaAct, UiaElement, control, property};
use crate::uiread::{self, Lost, Rect, Source, Step, Under};
use crate::uitext::{self, Took};
use crate::winlist;

// The pure module's ids are the SDK's: checked when this compiles for Windows.
const _: () = {
    assert!(UIA_BoundingRectanglePropertyId.0 == property::BOUNDING_RECTANGLE);
    assert!(UIA_ProcessIdPropertyId.0 == property::PROCESS_ID);
    assert!(UIA_ControlTypePropertyId.0 == property::CONTROL_TYPE);
    assert!(UIA_NamePropertyId.0 == property::NAME);
    assert!(UIA_IsEnabledPropertyId.0 == property::IS_ENABLED);
    assert!(UIA_AutomationIdPropertyId.0 == property::AUTOMATION_ID);
    assert!(UIA_HelpTextPropertyId.0 == property::HELP_TEXT);
    assert!(UIA_IsPasswordPropertyId.0 == property::IS_PASSWORD);
    assert!(UIA_IsOffscreenPropertyId.0 == property::IS_OFFSCREEN);
    assert!(UIA_FrameworkIdPropertyId.0 == property::FRAMEWORK_ID);
    assert!(UIA_ScrollVerticalScrollPercentPropertyId.0 == property::SCROLL_PERCENT);
    assert!(UIA_ScrollVerticalViewSizePropertyId.0 == property::SCROLL_VIEW_SIZE);
    assert!(UIA_ExpandCollapseExpandCollapseStatePropertyId.0 == property::EXPAND_STATE);
    assert!(UIA_SelectionItemIsSelectedPropertyId.0 == property::IS_SELECTED);
    assert!(UIA_ToggleToggleStatePropertyId.0 == property::TOGGLE_STATE);
    assert!(UIA_ClassNamePropertyId.0 == property::CLASS_NAME);
    assert!(UIA_WindowIsModalPropertyId.0 == property::WINDOW_IS_MODAL);
    assert!(UIA_IsDialogPropertyId.0 == property::IS_DIALOG);
    assert!(UIA_ValueValuePropertyId.0 == property::VALUE);
    assert!(UIA_ValueIsReadOnlyPropertyId.0 == property::VALUE_IS_READ_ONLY);
    assert!(UIA_IsExpandCollapsePatternAvailablePropertyId.0 == property::CAN_EXPAND_COLLAPSE);
    assert!(UIA_IsInvokePatternAvailablePropertyId.0 == property::CAN_INVOKE);
    assert!(UIA_IsSelectionItemPatternAvailablePropertyId.0 == property::CAN_SELECT);
    assert!(UIA_IsTogglePatternAvailablePropertyId.0 == property::CAN_TOGGLE);
    assert!(UIA_IsValuePatternAvailablePropertyId.0 == property::HAS_VALUE);
    assert!(UIA_LegacyIAccessibleDefaultActionPropertyId.0 == property::LEGACY_DEFAULT_ACTION);
    assert!(UIA_AriaPropertiesPropertyId.0 == property::ARIA_PROPERTIES);
    assert!(UIA_E_TIMEOUT == uia::code::TIMEOUT);
    assert!(UIA_E_ELEMENTNOTAVAILABLE == uia::code::ELEMENT_NOT_AVAILABLE);
    assert!(UIA_E_ELEMENTNOTENABLED == uia::code::ELEMENT_NOT_ENABLED);
};

/// How long UI Automation waits for an app (ms): to find its provider, for
/// the last step of a read that ran out of time (the others get what is left
/// of it), for the focused element, for an action, and for text the user
/// asked about.
const CONNECT_MS: u32 = 300;
const LAST_CALL_MS: u64 = 100;
const FOCUS_CALL_MS: u32 = 150;
const ACT_CALL_MS: u32 = 2_500;
const TEXT_CALL_MS: u32 = 1_500;
// Messages of a text box: select, and replace what is selected.
const EM_SETSEL: u32 = 0x00B1;
const EM_REPLACESEL: u32 = 0x00C2;
/// A window that pumps messages answers at once; a busy one gets this long.
const PING_MS: u32 = 200;
/// How long an app gets to show what it was told, before it counts as ignored.
const TOOK_TEXT: Duration = Duration::from_millis(800);
const TOOK_PRESS: Duration = Duration::from_millis(1_500);
const TOOK_FOCUS: Duration = Duration::from_millis(400);
/// How long the list of a combo box gets to close by itself.
const LIST_CLOSES: Duration = Duration::from_millis(150);
/// Pixels around a password field that are hidden with it.
const MARGIN: i64 = 4;
/// Elements asked around the focused one, for its name and its dialog.
const MAX_AROUND: usize = 16;

fn err(what: &'static str) -> impl Fn(windows::core::Error) -> String {
    move |e| format!("uia: {what}: {e}")
}

fn lost(e: windows::core::Error) -> Lost {
    match e.code().0 as u32 {
        uia::code::TIMEOUT => Lost::App,
        _ => Lost::Element,
    }
}

/// A cached boolean property; false when it is not cached, not supported or
/// not a boolean.
fn cached_bool(e: &IUIAutomationElement, id: i32) -> bool {
    // SAFETY: a cached read on an element from this thread's UIA client.
    unsafe { e.GetCachedPropertyValue(UIA_PROPERTY_ID(id)) }
        .ok()
        .and_then(|v| bool::try_from(&v).ok())
        .unwrap_or(false)
}

fn cached_text(e: &IUIAutomationElement, id: i32) -> Option<String> {
    // SAFETY: as above.
    let v = unsafe { e.GetCachedPropertyValue(UIA_PROPERTY_ID(id)) }.ok()?;
    BSTR::try_from(&v).ok().map(|s| s.to_string())
}

/// A cached pattern property; None when the element has no such pattern (the
/// plain call would answer with a default).
fn cached_state<T>(e: &IUIAutomationElement, id: i32) -> Option<T>
where
    T: for<'a> TryFrom<&'a VARIANT>,
{
    // SAFETY: as above.
    let v = unsafe { e.GetCachedPropertyValueEx(UIA_PROPERTY_ID(id), true) }.ok()?;
    T::try_from(&v).ok()
}

fn cached_number(e: &IUIAutomationElement, id: i32) -> Option<f64> {
    // SAFETY: as above.
    let v = unsafe { e.GetCachedPropertyValue(UIA_PROPERTY_ID(id)) }.ok()?;
    f64::try_from(&v).ok()
}

/// One cached element as the pure struct, without what is under it.
/// `handle`: where the live one is kept. The rect is in screen pixels.
fn element(e: &IUIAutomationElement, handle: usize) -> UiaElement {
    let text = |s: windows::core::Result<BSTR>| s.map(|s| s.to_string()).unwrap_or_default();
    // SAFETY: cached reads, answered from what the last call brought back.
    unsafe {
        let r = e.CachedBoundingRectangle().unwrap_or_default();
        // Unknown: a "group", never listed as a control.
        let control_type = e.CachedControlType().map(|c| c.0).unwrap_or(0);
        UiaElement {
            handle,
            control_type,
            on: uia::is_on(
                control_type,
                cached_state(e, property::TOGGLE_STATE),
                cached_state(e, property::IS_SELECTED),
            ),
            is_open: cached_state(e, property::EXPAND_STATE) == Some(ExpandCollapseState_Expanded.0),
            name: text(e.CachedName()),
            automation_id: text(e.CachedAutomationId()),
            help_text: text(e.CachedHelpText()),
            is_enabled: e.CachedIsEnabled().map(|b| b.as_bool()).unwrap_or(false),
            is_password: e.CachedIsPassword().map(|b| b.as_bool()).unwrap_or(true), // unknown: treat as secret
            is_offscreen: e.CachedIsOffscreen().map(|b| b.as_bool()).unwrap_or(false),
            framework: text(e.CachedFrameworkId()),
            // Percentages are negative for what does not scroll.
            scroll: cached_number(e, property::SCROLL_PERCENT)
                .filter(|p| *p >= 0.0)
                .zip(cached_number(e, property::SCROLL_VIEW_SIZE)),
            process_id: e.CachedProcessId().unwrap_or(0) as u32,
            class_name: text(e.CachedClassName()),
            is_dialog: cached_bool(e, property::IS_DIALOG),
            is_modal: cached_bool(e, property::WINDOW_IS_MODAL),
            rect: [
                r.left as i64,
                r.top as i64,
                (r.right - r.left) as i64,
                (r.bottom - r.top) as i64,
            ],
            ..Default::default()
        }
    }
}

fn items(found: IUIAutomationElementArray) -> impl Iterator<Item = IUIAutomationElement> {
    // SAFETY: reads of an array this thread owns.
    let n = unsafe { found.Length() }.unwrap_or(0);
    // SAFETY: as above, within its length.
    (0..n).filter_map(move |i| unsafe { found.GetElement(i) }.ok())
}

/// What one call brings back: the element, its children, all under it, a
/// field's value, what can be done with it.
struct Asks {
    one: IUIAutomationCacheRequest,
    level: IUIAutomationCacheRequest,
    whole: IUIAutomationCacheRequest,
    value: IUIAutomationCacheRequest,
    can: IUIAutomationCacheRequest,
}

impl Asks {
    fn new(uia: &IUIAutomation2) -> Result<Asks, String> {
        let request = |scope: TreeScope, needed: &[i32], wanted: &[i32]| {
            // SAFETY: plain setters on a new cache request.
            unsafe {
                let r = uia.CreateCacheRequest().map_err(err("cache request"))?;
                for id in needed {
                    r.AddProperty(UIA_PROPERTY_ID(*id)).map_err(err("cache property"))?;
                }
                for id in wanted {
                    // An older system refuses IsDialog: the others still tell a dialog.
                    let _ = r.AddProperty(UIA_PROPERTY_ID(*id));
                }
                r.SetTreeScope(scope).map_err(err("tree scope"))?;
                r.SetTreeFilter(&uia.ControlViewCondition().map_err(err("control view"))?)
                    .map_err(err("tree filter"))?;
                Ok::<_, String>(r)
            }
        };
        let level = TreeScope(TreeScope_Element.0 | TreeScope_Children.0);
        let about = |scope| request(scope, &property::CACHED, &property::DIALOG);
        Ok(Asks {
            one: about(TreeScope_Element)?,
            level: about(level)?,
            whole: about(TreeScope_Subtree)?,
            value: request(TreeScope_Element, &[property::VALUE], &[])?,
            can: request(TreeScope_Element, &property::PATTERNS, &[])?,
        })
    }
}

/// The password fields of one window, and where the window was then.
struct Hidden {
    window: isize,
    at: [i32; 2],
    rects: Vec<Rect>,
}

impl Hidden {
    /// Where they are now: they move with the window. None when it is gone.
    fn now(&self) -> Option<impl Iterator<Item = Rect>> {
        let [x, y] = corner(self.window)?;
        let by = [(x - self.at[0]) as i64, (y - self.at[1]) as i64];
        Some(self.rects.iter().map(move |r| [r[0] + by[0], r[1] + by[1], r[2], r[3]]))
    }
}

/// Top left of a window that is on screen.
fn corner(window: isize) -> Option<[i32; 2]> {
    let mut r = RECT::default();
    // SAFETY: plain queries with a valid out pointer; a closed window fails.
    unsafe {
        if IsIconic(probe::hwnd(window)).as_bool() {
            return None;
        }
        GetWindowRect(probe::hwnd(window), &mut r).ok()?;
    }
    Some([r.left, r.top])
}

/// The window's thread reads its messages. A frozen one would hold a UI
/// Automation call until its limit, so it is not asked.
fn answers(window: HWND) -> bool {
    // SAFETY: an empty message with a bounded wait.
    unsafe { SendMessageTimeoutW(window, WM_NULL, WPARAM(0), LPARAM(0), SMTO_ABORTIFHUNG, PING_MS, None).0 != 0 }
}

/// The desktop of this program has the screen: not the sign-in screen or an
/// administrator prompt, which show on one of their own. (Windows refuses the
/// pointer's place to a program on another desktop.)
pub fn on_our_desktop() -> bool {
    let mut p = POINT::default();
    // SAFETY: a valid out pointer.
    unsafe { GetCursorPos(&mut p) }.is_ok()
}

/// The process that started `pid`.
fn parent(pid: u32) -> Option<u32> {
    // The crate has this call and its struct in features this client does not use.
    windows::core::link!("ntdll.dll" "system" fn NtQueryInformationProcess(
        process: HANDLE, class: i32, info: *mut c_void, len: u32, written: *mut u32,
    ) -> i32);
    const BASIC_INFORMATION: i32 = 0;
    /// Six fields of pointer size, the last one is the parent.
    const PARENT: usize = 5;
    let mut info = [0usize; PARENT + 1];
    // SAFETY: the buffer has the size this class fills; the handle is closed once.
    let status = unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let len = size_of_val(&info) as u32;
        let status = NtQueryInformationProcess(
            process,
            BASIC_INFORMATION,
            info.as_mut_ptr().cast(),
            len,
            std::ptr::null_mut(),
        );
        let _ = CloseHandle(process);
        status
    };
    (status >= 0).then_some(info[PARENT] as u32)
}

/// Which processes draw pages for one app (`uia::draws_page_for`), asked once
/// per process.
struct Pages {
    app: TargetBinding,
    known: HashMap<u32, bool>,
}

impl Pages {
    fn of(app: TargetBinding) -> Pages {
        Pages {
            app,
            known: HashMap::new(),
        }
    }

    /// Whose element this is: the app's for its own pages, else as it says.
    fn owner(&mut self, pid: u32) -> u32 {
        let app = self.app;
        if pid == app.pid {
            return pid;
        }
        let ours = *self.known.entry(pid).or_insert_with(|| {
            // A process older than the app was started by another one with its number.
            let image = probe::image_path(pid).unwrap_or_default();
            uia::draws_page_for(&image, parent(pid), app.pid)
                && probe::start_time(pid).is_some_and(|t| t >= app.start_time)
        });
        if ours { app.pid } else { pid }
    }
}

/// Long lists met before, each with a child that was in sight.
type Places = Vec<(IUIAutomationElement, IUIAutomationElement)>;
const MAX_PLACES: usize = 12;

/// One read of the target's windows.
struct Reader<'a> {
    uia: &'a IUIAutomation2,
    walker: &'a IUIAutomationTreeWalker,
    asks: &'a Asks,
    places: &'a mut Places,
    pages: Pages,
    /// Live elements, indexed by `UiaElement::handle`.
    store: &'a mut Vec<IUIAutomationElement>,
    began: Instant,
    /// The element that came with its children already (the window).
    loaded: Option<usize>,
}

impl Reader<'_> {
    fn open(&mut self, window: HWND) -> Result<UiaElement, Lost> {
        self.hurry();
        // SAFETY: a window of the target, checked by the caller.
        let e = unsafe { self.uia.ElementFromHandleBuildCache(window, &self.asks.level) }.map_err(lost)?;
        let root = self.keep(&e);
        self.loaded = Some(root.handle);
        Ok(root)
    }

    /// The next call may take what is left of the time for the whole read.
    fn hurry(&self) {
        let left = uiread::READ_MS.saturating_sub(self.clock()).max(LAST_CALL_MS);
        // SAFETY: a plain setter.
        let _ = unsafe { self.uia.SetTransactionTimeout(left as u32) };
    }

    fn keep(&mut self, e: &IUIAutomationElement) -> UiaElement {
        self.store.push(e.clone());
        let mut about = element(e, self.store.len() - 1);
        about.process_id = self.pages.owner(about.process_id);
        about
    }

    fn cached_children(&mut self, e: &IUIAutomationElement) -> Vec<UiaElement> {
        // SAFETY: a cached read; an error means it has none.
        let Ok(found) = (unsafe { e.GetCachedChildren() }) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for c in items(found) {
            if self.store.len() >= 2 * uiread::MAX_NODES {
                break;
            }
            let mut child = self.keep(&c);
            if !child.is_password {
                child.children = self.cached_children(&c); // empty unless all levels were asked for
            }
            out.push(child);
        }
        out
    }
}

impl Source for Reader<'_> {
    fn under(&mut self, handle: usize, how: Under) -> Result<Vec<UiaElement>, Lost> {
        let e = self.store.get(handle).ok_or(Lost::Element)?.clone();
        let request = match how {
            Under::Children if self.loaded == Some(handle) => return Ok(self.cached_children(&e)),
            Under::Children | Under::Along => &self.asks.level,
            Under::Everything => &self.asks.whole,
        };
        self.hurry();
        // SAFETY: one bounded call on a live element of the target.
        let e = unsafe { e.BuildUpdatedCache(request) }.map_err(lost)?;
        Ok(self.cached_children(&e))
    }

    fn step(&mut self, step: Step) -> Result<Option<UiaElement>, Lost> {
        let (Step::First(h) | Step::Last(h) | Step::Next(h) | Step::Previous(h)) = step;
        self.hurry();
        let e = self.store.get(h).ok_or(Lost::Element)?;
        let one = &self.asks.one;
        // SAFETY: one bounded call on a live element of the target.
        let found = unsafe {
            match step {
                Step::First(_) => self.walker.GetFirstChildElementBuildCache(e, one),
                Step::Last(_) => self.walker.GetLastChildElementBuildCache(e, one),
                Step::Next(_) => self.walker.GetNextSiblingElementBuildCache(e, one),
                Step::Previous(_) => self.walker.GetPreviousSiblingElementBuildCache(e, one),
            }
        };
        match found {
            Ok(e) => Ok(Some(self.keep(&e))),
            Err(e) if e.code() == HRESULT(0) => Ok(None), // the end
            Err(e) => Err(lost(e)),
        }
    }

    fn remembered(&mut self, list: usize) -> Option<UiaElement> {
        let list = self.store.get(list)?;
        // SAFETY: compares two elements, then one bounded call.
        let now = unsafe {
            let (_, child) = self
                .places
                .iter()
                .find(|(l, _)| self.uia.CompareElements(l, list).is_ok_and(|b| b.as_bool()))?;
            child.BuildUpdatedCache(&self.asks.one).ok()?
        };
        Some(self.keep(&now))
    }

    fn remember(&mut self, list: usize, child: usize) {
        let (Some(list), Some(child)) = (self.store.get(list), self.store.get(child)) else {
            return;
        };
        let same = |l: &IUIAutomationElement| {
            // SAFETY: compares two elements.
            unsafe { self.uia.CompareElements(l, list) }.is_ok_and(|b| b.as_bool())
        };
        self.places.retain(|(l, _)| !same(l));
        if self.places.len() >= MAX_PLACES {
            self.places.remove(0);
        }
        self.places.push((list.clone(), child.clone()));
    }

    fn value(&mut self, handle: usize) -> Result<Option<String>, Lost> {
        let e = self.store.get(handle).ok_or(Lost::Element)?;
        self.hurry();
        // SAFETY: as above; `uiread` asks this of plain text fields only.
        let e = unsafe { e.BuildUpdatedCache(&self.asks.value) }.map_err(lost)?;
        Ok(cached_text(&e, property::VALUE))
    }

    fn clock(&self) -> u64 {
        self.began.elapsed().as_millis() as u64
    }
}

pub struct WinAx {
    /// Background mode (#747): actions that take the keyboard away from the
    /// app the user is in are refused.
    background: bool,
    uia: IUIAutomation2,
    parents: IUIAutomationTreeWalker,
    asks: Asks,
    /// Freefall's own processes: never reported as what the user is in.
    own: Vec<u32>,
    /// What the last read found, of whom, and its live elements.
    target: Option<TargetBinding>,
    last: Vec<UiaElement>,
    store: Vec<IUIAutomationElement>,
    hidden: Vec<Hidden>,
    places: Places,
    /// The last focused element of another app. While the user types to
    /// Freefall, this is where their selection still is.
    focused: Option<(TargetBinding, IUIAutomationElement)>,
    /// The focused password field, when there is one.
    focused_secret: Option<Rect>,
}

impl WinAx {
    pub fn new(background: bool) -> Result<WinAx, String> {
        // SAFETY: COM is initialized (MTA) by win::init.
        unsafe {
            let uia: IUIAutomation2 =
                CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER).map_err(err("CUIAutomation8"))?;
            uia.SetConnectionTimeout(CONNECT_MS)
                .map_err(err("connection timeout"))?;
            // Windows would focus an element before acting on it, and with it
            // bring its window to the front.
            let _ = uia.SetAutoSetFocus(!background);
            Ok(WinAx {
                background,
                parents: uia.ControlViewWalker().map_err(err("control view"))?,
                asks: Asks::new(&uia)?,
                uia,
                own: vec![std::process::id()],
                target: None,
                last: Vec::new(),
                store: Vec::new(),
                hidden: Vec::new(),
                places: Places::new(),
                focused: None,
                focused_secret: None,
            })
        }
    }

    /// The process ids of Freefall's windows (the app's), besides this
    /// process: `focus` skips them.
    pub fn set_own(&mut self, pids: &[u32]) {
        self.own = pids.to_vec();
        self.own.push(std::process::id());
    }

    /// How long the next calls wait for an app that does not answer.
    fn patience(&self, ms: u32) {
        // SAFETY: a plain setter.
        let _ = unsafe { self.uia.SetTransactionTimeout(ms) };
    }

    /// Read the target's windows that `region` (screen pixels) shows. Rects
    /// stay in screen pixels; `values`: also what the text fields hold.
    fn read(&mut self, target: TargetBinding, region: [f64; 4], values: bool) {
        self.store.clear();
        self.last.clear();
        let before = std::mem::take(&mut self.hidden);
        let before = if self.target == Some(target) {
            before
        } else {
            Vec::new()
        };
        self.target = Some(target);
        // Only the target's own top-level windows: no other process is read.
        // File Explorer's desktop and taskbars are left out (winlist::ax_windows).
        let windows = probe::windows();
        let shown: Vec<(isize, [f64; 4], String)> = winlist::paint_order(&windows, target)
            .into_iter()
            .rev()
            .map(|(hwnd, rect)| (hwnd, rect, probe::class_name(probe::hwnd(hwnd))))
            .collect();
        let classes: Vec<(isize, &str)> = shown.iter().map(|(h, _, c)| (*h, c.as_str())).collect();
        let mut reader = Reader {
            uia: &self.uia,
            walker: &self.parents,
            asks: &self.asks,
            places: &mut self.places,
            pages: Pages::of(target),
            store: &mut self.store,
            began: Instant::now(),
            loaded: None,
        };
        for window in winlist::ax_windows(&classes) {
            let rect = shown.iter().find(|(h, ..)| *h == window).map(|(_, r, _)| *r);
            let Some(visible) = rect.and_then(|r| overlap(r, region)) else {
                continue; // on another screen: nothing of it is in the frame
            };
            let known: Vec<Rect> = before
                .iter()
                .filter(|h| h.window == window)
                .filter_map(Hidden::now)
                .flatten()
                .collect();
            let mut hidden = Hidden {
                window,
                at: corner(window).unwrap_or_default(),
                rects: Vec::new(),
            };
            // A Store app is read from its CoreWindow: the frame around it
            // belongs to the frame host, and to_ax drops other processes' nodes.
            let (pid, root) = probe::owner_of(probe::hwnd(window));
            if pid != target.pid {
                continue; // changed owner between the list and the read
            }
            let in_time = reader.clock() < uiread::READ_MS && answers(probe::hwnd(window));
            let complete = match in_time.then(|| reader.open(probe::hwnd(root))) {
                Some(Ok(root)) => {
                    let (root, complete) = uiread::read_window(&mut reader, root, visible);
                    hidden.rects = uiread::secrets(std::slice::from_ref(&root), MARGIN);
                    self.last.push(root);
                    complete
                }
                _ => false, // closed, or it does not answer
            };
            if !complete {
                // What was not read again may still show the fields it had.
                hidden.rects.extend(known);
            }
            self.hidden.push(hidden);
        }
        uiread::once(&mut self.last);
        if values {
            uiread::read_values(&mut reader, &mut self.last);
        }
    }

    /// The height of a field's own box as it would be at 100 % scaling. One
    /// that does not say counts as high: then its text is kept.
    fn box_height(&self, live: &IUIAutomationElement, field: &UiaElement) -> f64 {
        // SAFETY: bounded calls on a live element, then plain queries about the
        // nearest monitor.
        unsafe {
            let Ok(r) = live.CurrentBoundingRectangle() else {
                return f64::INFINITY;
            };
            // Windows' own apps count the heading above a field to it.
            let heading = (field.framework == "XAML")
                .then(|| self.parents.GetFirstChildElementBuildCache(live, &self.asks.one).ok())
                .flatten()
                .map(|c| element(&c, 0))
                .filter(|c| c.control_type == control::TEXT && c.name == field.name);
            let top = heading.map_or(r.top as i64, |h| h.rect[1] + h.rect[3]);
            let (mut x, mut y) = (96u32, 96u32);
            let monitor = MonitorFromRect(&r, MONITOR_DEFAULTTONEAREST);
            let _ = GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut x, &mut y);
            (r.bottom as i64 - top) as f64 * 96.0 / y.max(1) as f64
        }
    }

    /// What can be done with an element, whether its text is fixed, and what a
    /// page says about it.
    fn patterns(&self, live: &IUIAutomationElement) -> Result<(Patterns, bool, String), String> {
        // SAFETY: one bounded call on a live element.
        let e = unsafe { live.BuildUpdatedCache(&self.asks.can) }.map_err(|e| {
            match uia::act_failed(e.code().0 as u32, &UiaAct::Invoke) {
                Err(why) => why,
                Ok(()) => "stale_target".into(), // no answer: look again
            }
        })?;
        let can = |id| cached_bool(&e, id);
        let expand_collapse = can(property::CAN_EXPAND_COLLAPSE);
        let patterns = Patterns {
            invoke: can(property::CAN_INVOKE),
            toggle: can(property::CAN_TOGGLE),
            selection_item: can(property::CAN_SELECT),
            expand_collapse,
            drop_down: !expand_collapse && classic_combo(live).is_some(),
            value: can(property::HAS_VALUE),
            default_action: cached_text(&e, property::LEGACY_DEFAULT_ACTION).is_some_and(|a| !a.is_empty()),
        };
        let aria = cached_text(&e, property::ARIA_PROPERTIES).unwrap_or_default();
        Ok((patterns, can(property::VALUE_IS_READ_ONLY), aria))
    }

    /// The app has the keyboard now: focusing inside it takes it from nobody.
    fn has_keyboard(&self, target: TargetBinding) -> bool {
        // SAFETY: a plain query.
        let front = unsafe { GetForegroundWindow() };
        !front.is_invalid() && probe::owner_of(front).0 == target.pid
    }

    /// The elements around `e`, nearest first, up to its window or the first
    /// dialog.
    fn around(&self, e: &IUIAutomationElement) -> Vec<(UiaElement, IUIAutomationElement)> {
        let mut out: Vec<(UiaElement, IUIAutomationElement)> = Vec::new();
        let mut at = e.clone();
        while out.len() < MAX_AROUND {
            // SAFETY: one bounded call on a live element.
            let Ok(up) = (unsafe { self.parents.GetParentElementBuildCache(&at, &self.asks.one) }) else {
                break;
            };
            let about = element(&up, 0);
            let last = about.control_type == control::WINDOW || uia::is_dialog(&about);
            out.push((about, up.clone()));
            if last {
                break;
            }
            at = up;
        }
        out
    }

    /// Title and text of a dialog, as the element table gives them.
    fn dialog_text(&self, dialog: &IUIAutomationElement, owner: TargetBinding) -> Option<String> {
        let (mut store, mut places) = (Vec::new(), Places::new());
        let mut reader = Reader {
            uia: &self.uia,
            walker: &self.parents,
            asks: &self.asks,
            places: &mut places,
            pages: Pages::of(owner),
            store: &mut store,
            began: Instant::now(),
            loaded: None,
        };
        let root = reader.keep(dialog);
        let visible = root.rect;
        let (root, _) = uiread::read_window(&mut reader, root, visible);
        let node = uia::to_ax(&root, &|pid| (pid == owner.pid).then_some(owner.start_time));
        Some(privacy::dialog_text(&node, owner)).filter(|t| !t.is_empty())
    }

    /// Never ask an element for text without this: a password field, or one
    /// that does not say, gives none.
    fn is_secret(e: &IUIAutomationElement) -> bool {
        // SAFETY: one bounded call on a live element.
        unsafe { e.CurrentIsPassword() }.map(|b| b.as_bool()).unwrap_or(true)
    }

    /// Where the user's text may be in `target`: what has the focus, what had
    /// it before Freefall was opened, then its pages and text fields, the
    /// largest first.
    fn text_places(&mut self, target: TargetBinding) -> Vec<Place> {
        let mut out = Vec::new();
        // SAFETY: bounded calls; the owner is checked before anything else is read.
        let now = unsafe { self.uia.GetFocusedElementBuildCache(&self.asks.one) }.ok();
        let remembered = self
            .focused
            .as_ref()
            .filter(|(t, _)| *t == target)
            .map(|(_, e)| e.clone());
        let mut pages = Pages::of(target);
        for e in [now, remembered].into_iter().flatten() {
            // SAFETY: as above.
            let Ok(e) = (unsafe { e.BuildUpdatedCache(&self.asks.one) }) else {
                continue;
            };
            let about = element(&e, 0);
            if pages.owner(about.process_id) == target.pid && !about.is_password {
                out.push(Place {
                    e,
                    page: about.control_type == control::DOCUMENT,
                    web: uiread::is_web(&about),
                    seen: None,
                });
            }
        }
        if self.target != Some(target) || self.last.is_empty() {
            self.read(target, everywhere(), false);
        }
        fn texts<'a>(e: &'a UiaElement, pid: u32, out: &mut Vec<&'a UiaElement>) {
            if e.is_password || e.process_id != pid {
                return;
            }
            if matches!(e.control_type, control::DOCUMENT | control::EDIT) {
                out.push(e);
            }
            e.children.iter().for_each(|c| texts(c, pid, out));
        }
        let mut found = Vec::new();
        self.last.iter().for_each(|e| texts(e, target.pid, &mut found));
        found.sort_by_key(|e| (e.control_type != control::DOCUMENT, -(e.rect[2] * e.rect[3])));
        out.extend(found.iter().take(6).filter_map(|e| {
            Some(Place {
                e: self.store.get(e.handle)?.clone(),
                page: e.control_type == control::DOCUMENT,
                web: uiread::is_web(e),
                seen: uiread::first_text(e).and_then(|h| self.store.get(h)).cloned(),
            })
        }));
        out
    }
}

/// An element that may hold the user's text.
struct Place {
    e: IUIAutomationElement,
    /// A page or document, not a text field.
    page: bool,
    web: bool,
    /// The first text of it that is on screen, when the last read saw one.
    seen: Option<IUIAutomationElement>,
}

/// The part of `a` inside `b`, in whole pixels.
fn overlap(a: [f64; 4], b: [f64; 4]) -> Option<Rect> {
    let (x1, y1) = (a[0].max(b[0]), a[1].max(b[1]));
    let (x2, y2) = ((a[0] + a[2]).min(b[0] + b[2]), (a[1] + a[3]).min(b[1] + b[3]));
    (x2 > x1 && y2 > y1).then_some([x1 as i64, y1 as i64, (x2 - x1) as i64, (y2 - y1) as i64])
}

/// Every place a window can be.
fn everywhere() -> [f64; 4] {
    [-100_000.0, -100_000.0, 200_000.0, 200_000.0]
}

fn map_rects(e: &mut UiaElement, region: [f64; 4], frame: [u32; 2]) {
    e.rect = uia::frame_rect(global(e.rect), region, frame);
    for c in &mut e.children {
        map_rects(c, region, frame);
    }
}

fn global(r: Rect) -> [f64; 4] {
    r.map(|v| v as f64)
}

/// Text of a range, at most `max` characters.
fn range_text(r: &IUIAutomationTextRange, max: i32) -> String {
    // SAFETY: one bounded call on a live range.
    unsafe { r.GetText(max) }.map(|t| t.to_string()).unwrap_or_default()
}

/// The text selected in `e` or, when nothing is there, in the page around it.
fn selection(parents: &IUIAutomationTreeWalker, e: &IUIAutomationElement, max: i32) -> Option<String> {
    let mut at = e.clone();
    for _ in 0..MAX_AROUND {
        if WinAx::is_secret(&at) {
            return None;
        }
        // SAFETY: bounded calls on live objects.
        unsafe {
            if let Ok(p) = at.GetCurrentPatternAs::<IUIAutomationTextPattern>(UIA_TextPatternId)
                && let Ok(ranges) = p.GetSelection()
            {
                // Several only in a table or with Ctrl held.
                let n = ranges.Length().unwrap_or(0).min(50);
                let parts: Vec<String> = (0..n)
                    .filter_map(|i| ranges.GetElement(i).ok())
                    .map(|r| range_text(&r, max))
                    .filter(|t| !t.trim().is_empty())
                    .collect();
                if !parts.is_empty() {
                    return Some(parts.join("\n"));
                }
            }
            at = parents.GetParentElement(&at).ok()?;
        }
    }
    None
}

/// The text of a document: all of it when it is short, else from what is on
/// screen on.
fn document(p: &IUIAutomationTextPattern, place: &Place, max: usize) -> Option<String> {
    let ask = uitext::ask_for(max);
    // SAFETY: bounded calls on live ranges.
    unsafe {
        let all = p.DocumentRange().ok()?;
        let start = range_text(&all, ask);
        if (start.chars().count() as i32) < ask {
            return uitext::tidy(&start, max);
        }
        // A browser goes through every line of a page to say which are on
        // screen, for seconds. The last read knows one that is.
        let first = match &place.seen {
            Some(e) => p.RangeFromChild(e),
            None if place.web => return uitext::tidy(&start, max),
            None => p.GetVisibleRanges().and_then(|v| v.GetElement(0)),
        };
        let seen = first.and_then(|first| {
            let (from, until) = (first.Clone()?, all.Clone()?);
            from.MoveEndpointByRange(TextPatternRangeEndpoint_End, &all, TextPatternRangeEndpoint_End)?;
            until.MoveEndpointByRange(TextPatternRangeEndpoint_End, &first, TextPatternRangeEndpoint_Start)?;
            Ok((from, until))
        });
        let Ok((from, until)) = seen else {
            return uitext::tidy(&start, max); // it does not say what is on screen
        };
        let text = range_text(&from, ask);
        if text.chars().count() as i32 >= ask {
            return uitext::tidy(&text, max);
        }
        // Near the end: fill up with what comes before, when that is not a book.
        const BOOK: i32 = 100_000;
        let before = Some(range_text(&until, BOOK)).filter(|b| (b.chars().count() as i32) < BOOK);
        uitext::excerpt(&before.unwrap_or_default(), &text, max)
    }
}

/// The classic text box behind a field, or in a combo box one can type in.
fn classic_edit(field: &IUIAutomationElement) -> Option<HWND> {
    // SAFETY: plain queries; a handle that just closed has no class.
    unsafe {
        let mut h = field.CurrentNativeWindowHandle().ok().filter(|h| !h.is_invalid())?;
        // ComboBoxEx32 > ComboBox > Edit
        for _ in 0..2 {
            let class = probe::class_name(h);
            if uitext::is_classic_edit(&class) {
                return Some(h);
            }
            if !class.to_lowercase().contains("combobox") {
                return None;
            }
            let inside = |class| FindWindowExW(Some(h), None, class, PCWSTR::null()).ok();
            h = inside(w!("Edit")).or_else(|| inside(w!("ComboBox")))?;
        }
        uitext::is_classic_edit(&probe::class_name(h)).then_some(h)
    }
}

/// The window of a classic combo box, whatever toolkit made it: it answers
/// the messages of the one in Windows.
fn classic_combo(list: &IUIAutomationElement) -> Option<HWND> {
    // SAFETY: plain queries; a handle that just closed has no class.
    let h = unsafe { list.CurrentNativeWindowHandle() }
        .ok()
        .filter(|h| !h.is_invalid())?;
    probe::class_name(h).to_lowercase().contains("combobox").then_some(h)
}

/// Ask a classic combo box; None when its app does not answer.
fn ask_combo(h: HWND, message: u32, on: bool) -> Option<usize> {
    let mut said = 0usize;
    // SAFETY: a message without pointers, to a window that may be gone; the
    // wait is bounded.
    let sent = unsafe {
        SendMessageTimeoutW(
            h,
            message,
            WPARAM(on as usize),
            LPARAM(0),
            SMTO_ABORTIFHUNG,
            ACT_CALL_MS,
            Some(&mut said),
        )
    };
    (sent.0 != 0).then_some(said)
}

/// Type into a classic text box, the way the keyboard does it. The app hears
/// of every change, so a dialog uses the new name and an editor asks to save
/// before it closes, and the user can undo it. UI Automation sets the text
/// behind the app's back: none of that happens then.
fn type_into(h: HWND, current: &str, want: &str) {
    let (text, at_end) = uitext::typed(current, want);
    let text = HSTRING::from(text);
    let send = |msg: u32, w: usize, l: isize| {
        // SAFETY: messages of the system, which carries their text over to the
        // app; the string outlives the bounded call.
        unsafe { SendMessageTimeoutW(h, msg, WPARAM(w), LPARAM(l), SMTO_ABORTIFHUNG, ACT_CALL_MS, None) }
    };
    match at_end {
        // Past the end is the end.
        true => send(EM_SETSEL, i32::MAX as usize, i32::MAX as isize),
        false => send(EM_SETSEL, 0, -1),
    };
    const CAN_UNDO: usize = 1;
    send(EM_REPLACESEL, CAN_UNDO, text.as_ptr() as isize);
}

/// Asks again for a while. None: never an answer worth keeping.
fn until<T>(limit: Duration, mut ask: impl FnMut() -> Option<T>) -> Option<T> {
    let end = Instant::now() + limit;
    loop {
        if let Some(v) = ask() {
            return Some(v);
        }
        if Instant::now() >= end {
            return None;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
}

impl WinAx {
    /// A click on an item closes the list of a combo box. Chosen through UI
    /// Automation it closes by itself only in some apps, and the open list
    /// would cover the page.
    fn close_list(&self) {
        let Some(open) = uia::open_box(&self.last).and_then(|b| self.store.get(b.handle)) else {
            return;
        };
        // SAFETY: bounded calls on a live element of the target.
        unsafe {
            let pattern = open.GetCurrentPatternAs::<IUIAutomationExpandCollapsePattern>(UIA_ExpandCollapsePatternId);
            let Ok(p) = pattern else { return };
            let is_open = || p.CurrentExpandCollapseState() == Ok(ExpandCollapseState_Expanded);
            if until(LIST_CLOSES, || (!is_open()).then_some(())).is_none() {
                let _ = p.Collapse();
            }
        }
    }

    /// Did the app do it? Told only by what Windows can say: a button that
    /// was invoked says nothing. `before` is the field's text or the state
    /// from before the action.
    fn check(&self, live: &IUIAutomationElement, act: &UiaAct, added: &str, before: &Before) -> Result<(), String> {
        let ignored = || Err(act.ignored().to_string());
        // SAFETY: bounded reads on a live element; never of a password field,
        // which `plan_act` refused.
        unsafe {
            match (act, before) {
                (UiaAct::SetValue(want), Before::Text(before)) => {
                    let Ok(p) = live.GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId) else {
                        return Ok(()); // it is gone, as after a search that started by itself
                    };
                    let mut last = None;
                    let took = until(TOOK_TEXT, || {
                        last = p
                            .CurrentValue()
                            .ok()
                            .map(|v| uitext::took(before, added, want, &v.to_string()));
                        // Some fields follow a moment later, others stop answering.
                        (last != Some(Took::Nothing) && last != Some(Took::Other)).then_some(())
                    });
                    match (took, last) {
                        (Some(()), _) => Ok(()),
                        (None, Some(Took::Other)) => Err("value_unverified: the field shows something else than what \
                                                          was typed. Look at it before typing again"
                            .into()),
                        (None, _) => ignored(),
                    }
                }
                (UiaAct::Toggle, Before::Toggle(before)) => {
                    let Ok(p) = live.GetCurrentPatternAs::<IUIAutomationTogglePattern>(UIA_TogglePatternId) else {
                        return Ok(());
                    };
                    until(TOOK_PRESS, || {
                        (p.CurrentToggleState().map(|s| s.0) != Ok(*before)).then_some(())
                    })
                    .map_or_else(ignored, Ok)
                }
                (UiaAct::Select, _) => {
                    let Ok(p) =
                        live.GetCurrentPatternAs::<IUIAutomationSelectionItemPattern>(UIA_SelectionItemPatternId)
                    else {
                        return Ok(());
                    };
                    let selected = || p.CurrentIsSelected().map(|b| b.as_bool()).unwrap_or(true);
                    until(TOOK_PRESS, || selected().then_some(())).map_or_else(ignored, Ok)
                }
                (UiaAct::Expand, _) => {
                    let Ok(p) =
                        live.GetCurrentPatternAs::<IUIAutomationExpandCollapsePattern>(UIA_ExpandCollapsePatternId)
                    else {
                        return Ok(());
                    };
                    let open = || p.CurrentExpandCollapseState() != Ok(ExpandCollapseState_Collapsed);
                    until(TOOK_PRESS, || open().then_some(())).map_or_else(ignored, Ok)
                }
                (UiaAct::DropDown, _) => {
                    let open = || classic_combo(live).and_then(|h| ask_combo(h, CB_GETDROPPEDSTATE, false)) != Some(0);
                    until(TOOK_PRESS, || open().then_some(())).map_or_else(ignored, Ok)
                }
                (UiaAct::Focus, _) => {
                    until(TOOK_FOCUS, || self.holds_focus(live).then_some(())).map_or_else(ignored, Ok)
                }
                _ => Ok(()),
            }
        }
    }

    /// The element has the keyboard, or something in it has (the text field
    /// of a combo box).
    fn holds_focus(&self, e: &IUIAutomationElement) -> bool {
        // SAFETY: bounded calls on live elements.
        unsafe {
            if e.CurrentHasKeyboardFocus().is_ok_and(|b| b.as_bool()) {
                return true;
            }
            let mut at = self.uia.GetFocusedElement().ok();
            for _ in 0..5 {
                let Some(f) = at else { return false };
                if self.uia.CompareElements(&f, e).is_ok_and(|b| b.as_bool()) {
                    return true;
                }
                at = self.parents.GetParentElement(&f).ok();
            }
            false
        }
    }
}

/// What an element was like before an action.
enum Before {
    Text(String),
    Toggle(i32),
    Unknown,
}

impl Accessibility for WinAx {
    fn tree(&mut self, target: TargetBinding, region: [f64; 4], frame: [u32; 2]) -> Result<Vec<AxNode>, String> {
        if probe::start_time(target.pid) != Some(target.start_time) {
            self.store.clear();
            self.last.clear();
            return Err("uia: the target app exited".into());
        }
        self.read(target, region, true);
        for e in &mut self.last {
            map_rects(e, region, frame);
        }
        let start = probe::memo_start_time();
        Ok(self.last.iter().map(|e| uia::to_ax(e, &start)).collect())
    }

    fn opens_lists(&self) -> bool {
        true
    }

    fn act(&mut self, target: TargetBinding, element: &AxElement, action: &AxAction) -> Result<&'static str, String> {
        let start = probe::memo_start_time();
        let mut e = uia::locate(&self.last, element, &start, target)
            .ok_or("stale_target")?
            .clone();
        let live = self.store.get(e.handle).ok_or("stale_target")?.clone();
        self.patience(ACT_CALL_MS);
        let (mut patterns, read_only, aria) = self.patterns(&live)?;
        if uia::in_classic_list(&self.last, e.handle) {
            patterns = Patterns::default(); // the session clicks it instead
        }
        e.patterns = patterns;
        // The current text, which may have to stay (never read for a password
        // field: plan_act refuses those before anything is read or written).
        let (current, added) = match action {
            AxAction::Insert(text) if !e.is_password && patterns.value => {
                if read_only {
                    return Err("bad_command: the field is read-only".into());
                }
                e.several_lines = uia::several_lines(e.control_type, self.box_height(&live, &e), &aria);
                // SAFETY: ValuePattern on a live, non-password element of the target.
                let value = unsafe {
                    live.GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId)
                        .and_then(|p| p.CurrentValue())
                };
                (value.ok().map(|v| v.to_string()), text.as_str())
            }
            _ => (None, ""),
        };
        let background = self.background && !self.has_keyboard(target);
        let act = uia::plan_act(&e, action, current.as_deref(), background)?;
        // SAFETY: pattern calls on a live element of the bound target.
        let (before, done) = unsafe {
            match &act {
                UiaAct::Invoke => (
                    Before::Unknown,
                    live.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId)
                        .and_then(|p| p.Invoke()),
                ),
                UiaAct::Toggle => {
                    let p = live.GetCurrentPatternAs::<IUIAutomationTogglePattern>(UIA_TogglePatternId);
                    let before = p.as_ref().ok().and_then(|p| p.CurrentToggleState().ok());
                    (
                        before.map_or(Before::Unknown, |s| Before::Toggle(s.0)),
                        p.and_then(|p| p.Toggle()),
                    )
                }
                UiaAct::Select => (
                    Before::Unknown,
                    live.GetCurrentPatternAs::<IUIAutomationSelectionItemPattern>(UIA_SelectionItemPatternId)
                        .and_then(|p| p.Select()),
                ),
                UiaAct::Expand => (
                    Before::Unknown,
                    live.GetCurrentPatternAs::<IUIAutomationExpandCollapsePattern>(UIA_ExpandCollapsePatternId)
                        .and_then(|p| p.Expand()),
                ),
                UiaAct::DropDown => (
                    Before::Unknown,
                    classic_combo(&live)
                        .and_then(|h| ask_combo(h, CB_SHOWDROPDOWN, true))
                        .map(|_| ())
                        .ok_or_else(|| windows::core::Error::from(E_FAIL)),
                ),
                UiaAct::DefaultAction => (
                    Before::Unknown,
                    live.GetCurrentPatternAs::<IUIAutomationLegacyIAccessiblePattern>(UIA_LegacyIAccessiblePatternId)
                        .and_then(|p| p.DoDefaultAction()),
                ),
                UiaAct::Focus => (Before::Unknown, live.SetFocus()),
                UiaAct::SetValue(v) => {
                    let current = current.unwrap_or_default();
                    let done = match classic_edit(&live) {
                        Some(h) => {
                            type_into(h, &current, v);
                            Ok(()) // `check` sees whether it took the text
                        }
                        None => live
                            .GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId)
                            .and_then(|p| p.SetValue(&BSTR::from(v.as_str()))),
                    };
                    (Before::Text(current), done)
                }
            }
        };
        let answered = match done {
            Ok(()) => true,
            Err(e) => {
                uia::act_failed(e.code().0 as u32, &act)?;
                false
            }
        };
        // An app that is still busy with the press cannot be asked about it.
        // Text is worth the wait: typing it again would write it twice.
        if answered || matches!(act, UiaAct::SetValue(_)) {
            self.check(&live, &act, added, &before)?;
        }
        if e.control_type == control::LIST_ITEM {
            self.close_list();
        }
        Ok(act.via())
    }

    fn focus(&mut self) -> Result<Option<Focus>, String> {
        self.focused_secret = None;
        let unsure = |why: &str| Err(format!("{why}, so Freefall cannot check it for a password field"));
        // SAFETY: a plain query.
        let front = unsafe { GetForegroundWindow() };
        if front.is_invalid() {
            return match on_our_desktop() {
                true => Ok(None), // nothing has the keyboard
                false => unsure("Windows shows a security prompt or the sign-in screen"),
            };
        }
        let (pid, _) = probe::owner_of(front);
        if self.own.contains(&pid) {
            return Ok(None);
        }
        // UI Automation answers for such a window, but only with an empty shell.
        if system::runs_above(pid) {
            return unsure("The app in front runs as administrator");
        }
        if !answers(front) {
            return unsure("The app in front is not responding");
        }
        self.patience(FOCUS_CALL_MS);
        // SAFETY: one bounded call.
        let e = match unsafe { self.uia.GetFocusedElementBuildCache(&self.asks.one) } {
            Ok(e) => e,
            Err(e) if e.code() == HRESULT(0) => return Ok(None), // it names none
            Err(_) => return unsure("The app in front does not say what has the keyboard"),
        };
        let mut about = element(&e, 0);
        if self.own.contains(&about.process_id) {
            return Ok(None);
        }
        let app = |pid| probe::start_time(pid).map(|start_time| TargetBinding { pid, start_time });
        if let Some(front) = app(pid) {
            about.process_id = Pages::of(front).owner(about.process_id);
        }
        let owner = app(about.process_id);
        let role = uia::role(about.control_type).to_string();
        if about.is_password {
            if about.rect[2] <= 0 || about.rect[3] <= 0 {
                return Err("A password field has the keyboard and does not say where it is".into());
            }
            let rect = uiread::padded(about.rect, MARGIN);
            self.focused_secret = Some(rect);
            return Ok(Some(Focus {
                role,
                secure: true,
                rect: global(rect),
                owner,
                ..Default::default()
            }));
        }
        // SAFETY: one bounded call, only for a page or a browser's window.
        let has_children = || unsafe { self.parents.GetFirstChildElement(&e) }.is_ok();
        if uia::hides_focus(&about, about.control_type != control::DOCUMENT || has_children()) {
            return unsure("The page in front does not show its content yet");
        }
        let around = self.around(&e);
        let dialog = around.last().filter(|(a, _)| uia::is_dialog(a));
        let context = match (dialog, owner) {
            (Some((_, d)), Some(owner)) => self.dialog_text(d, owner),
            _ => None,
        };
        let around: Vec<UiaElement> = around.into_iter().map(|(a, _)| a).collect();
        if let Some(owner) = owner {
            self.focused = Some((owner, e));
        }
        Ok(Some(Focus {
            role,
            title: uia::focus_title(&about, &around),
            context,
            secure: false,
            rect: global(about.rect),
            owner,
        }))
    }

    fn secure_rects(&mut self, target: TargetBinding) -> Vec<[f64; 4]> {
        let mut out: Vec<Rect> = Vec::new();
        if self.target == Some(target) {
            out.extend(self.hidden.iter().filter_map(Hidden::now).flatten());
        }
        if let Some(f) = self.focused_secret
            && !out.contains(&f)
        {
            out.push(f);
        }
        out.into_iter().map(global).collect()
    }

    fn selected_text(&mut self, target: TargetBinding, max: usize) -> Option<String> {
        if probe::start_time(target.pid) != Some(target.start_time) {
            return None;
        }
        self.patience(TEXT_CALL_MS);
        let places = self.text_places(target);
        self.patience(TEXT_CALL_MS); // a read in between sets its own
        let began = Instant::now();
        places
            .iter()
            .take_while(|_| began.elapsed() < 2 * Duration::from_millis(TEXT_CALL_MS as u64))
            .find_map(|p| selection(&self.parents, &p.e, uitext::ask_for(max)))
            .and_then(|t| uitext::tidy(&t, max))
    }

    fn document_text(&mut self, target: TargetBinding, max: usize) -> Option<String> {
        if probe::start_time(target.pid) != Some(target.start_time) {
            return None;
        }
        self.patience(TEXT_CALL_MS);
        let mut places = self.text_places(target);
        self.patience(TEXT_CALL_MS);
        // A page before a field: the address bar may have the focus.
        places.sort_by_key(|p| (!p.page, p.seen.is_none()));
        let began = Instant::now();
        places
            .iter()
            .take_while(|_| began.elapsed() < 2 * Duration::from_millis(TEXT_CALL_MS as u64))
            .filter(|place| !Self::is_secret(&place.e))
            .find_map(|place| {
                // SAFETY: bounded calls on a live element that is no password field.
                unsafe {
                    match place
                        .e
                        .GetCurrentPatternAs::<IUIAutomationTextPattern>(UIA_TextPatternId)
                    {
                        Ok(p) => document(&p, place, max),
                        // A plain text field only has its value.
                        Err(_) => place
                            .e
                            .GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId)
                            .and_then(|p| p.CurrentValue())
                            .ok()
                            .and_then(|v| uitext::tidy(&v.to_string(), max)),
                    }
                }
            })
    }
}
