//! UI Automation elements to the core's normalized accessibility nodes. Pure:
//! the real backend reads these fields with IUIAutomation (cached properties,
//! a cache request scoped to the target's top-level windows) and hands them
//! here, so the mapping and the privacy rules are tested on any OS.

use freefall_client_core::backend::AxAction;
use freefall_client_core::privacy::{AxNode, TargetBinding};
use freefall_client_core::protocol::AxElement;

/// UIA_*ControlTypeId values.
pub mod control {
    pub const BUTTON: i32 = 50000;
    pub const CHECK_BOX: i32 = 50002;
    pub const COMBO_BOX: i32 = 50003;
    pub const EDIT: i32 = 50004;
    pub const HYPERLINK: i32 = 50005;
    pub const IMAGE: i32 = 50006;
    pub const LIST_ITEM: i32 = 50007;
    pub const LIST: i32 = 50008;
    pub const MENU: i32 = 50009;
    pub const MENU_ITEM: i32 = 50011;
    pub const PROGRESS_BAR: i32 = 50012;
    pub const RADIO_BUTTON: i32 = 50013;
    pub const SCROLL_BAR: i32 = 50014;
    pub const SLIDER: i32 = 50015;
    pub const SPINNER: i32 = 50016;
    pub const TAB_ITEM: i32 = 50019;
    pub const TEXT: i32 = 50020;
    pub const TREE_ITEM: i32 = 50024;
    pub const CUSTOM: i32 = 50025;
    pub const GROUP: i32 = 50026;
    pub const THUMB: i32 = 50027;
    pub const DATA_ITEM: i32 = 50029;
    pub const DOCUMENT: i32 = 50030;
    pub const SPLIT_BUTTON: i32 = 50031;
    pub const WINDOW: i32 = 50032;
    pub const PANE: i32 = 50033;
    pub const SEPARATOR: i32 = 50038;
}

pub fn role(control_type: i32) -> &'static str {
    use control::*;
    match control_type {
        BUTTON | SPLIT_BUTTON => "button",
        EDIT => "field",
        DOCUMENT => "document", // a whole page or document: not a text field for the focus floor
        HYPERLINK => "link",
        TAB_ITEM => "tab",
        MENU_ITEM => "menuitem",
        DATA_ITEM => "cell",
        LIST_ITEM | TREE_ITEM => "row",
        CHECK_BOX => "checkbox",
        RADIO_BUTTON => "radio",
        COMBO_BOX => "combobox",
        SLIDER | SPINNER => "slider",
        TEXT => "text",
        IMAGE => "image",
        WINDOW => "window",
        _ => "group",
    }
}

/// UIA_*PropertyId values every read asks for. The value (ValuePattern.Value)
/// is deliberately not among them: it is read afterwards for text fields
/// only, and never for a password field or anything under it.
pub mod property {
    pub const BOUNDING_RECTANGLE: i32 = 30001;
    pub const PROCESS_ID: i32 = 30002;
    pub const CONTROL_TYPE: i32 = 30003;
    pub const NAME: i32 = 30005;
    pub const IS_ENABLED: i32 = 30010;
    pub const AUTOMATION_ID: i32 = 30011;
    pub const HELP_TEXT: i32 = 30013;
    pub const IS_PASSWORD: i32 = 30019;
    pub const IS_OFFSCREEN: i32 = 30022;
    /// "Chrome", "Gecko", "WPF", "XAML", "Win32", ...
    pub const FRAMEWORK_ID: i32 = 30024;
    /// ScrollPattern: how far down, and how much of the content is in view,
    /// both in percent.
    pub const SCROLL_PERCENT: i32 = 30055;
    pub const SCROLL_VIEW_SIZE: i32 = 30056;
    /// ExpandCollapsePattern.ExpandCollapseState, SelectionItemPattern.IsSelected
    /// and TogglePattern.ToggleState.
    pub const EXPAND_STATE: i32 = 30070;
    pub const IS_SELECTED: i32 = 30079;
    pub const TOGGLE_STATE: i32 = 30086;
    pub const CLASS_NAME: i32 = 30012;
    /// ValuePattern.Value and IsReadOnly, asked for one plain field at a time.
    pub const VALUE: i32 = 30045;
    pub const VALUE_IS_READ_ONLY: i32 = 30046;
    /// WindowPattern.IsModal.
    pub const WINDOW_IS_MODAL: i32 = 30077;
    /// Windows 10 1809 and later; added to the cache request when the
    /// system knows it (an older one refuses the id).
    pub const IS_DIALOG: i32 = 30174;

    pub const CACHED: [i32; 15] = [
        BOUNDING_RECTANGLE,
        PROCESS_ID,
        CONTROL_TYPE,
        NAME,
        IS_ENABLED,
        AUTOMATION_ID,
        HELP_TEXT,
        IS_PASSWORD,
        IS_OFFSCREEN,
        FRAMEWORK_ID,
        SCROLL_PERCENT,
        SCROLL_VIEW_SIZE,
        EXPAND_STATE,
        IS_SELECTED,
        TOGGLE_STATE,
    ];

    /// Cached too, each only when the system accepts it: they tell a dialog
    /// (`uia::is_dialog`), and an unknown one reads as "not a dialog".
    pub const DIALOG: [i32; 3] = [CLASS_NAME, WINDOW_IS_MODAL, IS_DIALOG];

    /// Is*PatternAvailable and the legacy default action: what `Patterns`
    /// needs, in one call.
    pub const CAN_EXPAND_COLLAPSE: i32 = 30028;
    pub const CAN_INVOKE: i32 = 30031;
    pub const CAN_SELECT: i32 = 30036;
    pub const CAN_TOGGLE: i32 = 30041;
    pub const HAS_VALUE: i32 = 30043;
    pub const LEGACY_DEFAULT_ACTION: i32 = 30100;
    /// What a page says about an element ("multiline=false;readonly=false").
    pub const ARIA_PROPERTIES: i32 = 30102;
    pub const PATTERNS: [i32; 8] = [
        CAN_EXPAND_COLLAPSE,
        CAN_INVOKE,
        CAN_SELECT,
        CAN_TOGGLE,
        HAS_VALUE,
        LEGACY_DEFAULT_ACTION,
        VALUE_IS_READ_ONLY,
        ARIA_PROPERTIES,
    ];
}

/// The window class of a classic Win32 dialog box (MessageBox, the common
/// dialogs, DialogBox).
pub const DIALOG_CLASS: &str = "#32770";

/// A dialog or alert: UIA's IsDialog (set by apps and browsers for
/// role="dialog" and role="alertdialog"), a modal window (WindowPattern
/// IsModal), or a classic Win32 dialog box window. Its name and text are the
/// `dialog` of every element in it. Windows' own apps call a combo box modal
/// while its list is open; that asks nothing.
pub fn is_dialog(e: &UiaElement) -> bool {
    let modal = e.is_modal && e.control_type != control::COMBO_BOX;
    e.is_dialog || modal || (e.control_type == control::WINDOW && e.class_name == DIALOG_CLASS)
}

/// Longest field value put in an element table.
pub const MAX_VALUE_CHARS: usize = 200;

/// Is the value of this element read for the table? Text fields and combo
/// boxes only, never a password field, never anything under one.
pub fn reads_value(control_type: i32, is_password: bool, under_password: bool) -> bool {
    !is_password && !under_password && matches!(control_type, control::EDIT | control::COMBO_BOX)
}

/// A field value as the table holds it: at most MAX_VALUE_CHARS characters.
pub fn clip_value(v: &str) -> String {
    v.chars().take(MAX_VALUE_CHARS).collect()
}

/// Longest name of the focused element, in characters (as on macOS).
pub const MAX_TITLE_CHARS: usize = 120;

/// The focused element's name for the safety gate: its own, else its
/// description, else the nearest named thing around it (`around`, nearest
/// first). Never a window's title, which says nothing about a button in it.
pub fn focus_title(own: &UiaElement, around: &[UiaElement]) -> String {
    let name = |e: &UiaElement| {
        let text = [&e.name, &e.help_text].into_iter().find(|t| !t.trim().is_empty())?;
        Some(text.trim().chars().take(MAX_TITLE_CHARS).collect::<String>())
    };
    name(own)
        .or_else(|| {
            around
                .iter()
                .filter(|e| e.control_type != control::WINDOW)
                .find_map(name)
        })
        .unwrap_or_default()
}

/// Windows names this element as the focused one, but what really has the
/// focus is inside it and not shown: browsers and Electron apps build the
/// elements of a page only after they were asked once. Until then a password
/// field in it cannot be told from anything else.
pub fn hides_focus(e: &UiaElement, has_children: bool) -> bool {
    let browser_window = ["Chrome_WidgetWin_", "Chrome_RenderWidgetHostHWND", "MozillaWindowClass"]
        .iter()
        .any(|c| e.class_name.starts_with(c));
    let page = e.control_type == control::DOCUMENT && matches!(e.framework.as_str(), "Chrome" | "Gecko");
    browser_window || (page && !has_children)
}

/// Whether a check box, a switch (a button that toggles) or a radio button is
/// on, from TogglePattern.ToggleState and SelectionItemPattern.IsSelected;
/// None for each the element does not have. A box that is neither on nor off
/// says nothing.
pub fn is_on(control_type: i32, toggle: Option<i32>, selected: Option<bool>) -> Option<bool> {
    let toggled = match toggle {
        Some(0) => Some(false),
        Some(1) => Some(true),
        _ => None,
    };
    match role(control_type) {
        "checkbox" | "button" => toggled,
        "radio" => selected.or(toggled),
        _ => None,
    }
}

/// The control patterns an element supports, asked at act time.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Patterns {
    pub invoke: bool,
    pub toggle: bool,
    pub selection_item: bool,
    pub expand_collapse: bool,
    /// A classic combo box without that pattern: its window opens it.
    pub drop_down: bool,
    pub value: bool,
    /// LegacyIAccessiblePattern: classic Win32 controls that offer none of
    /// the patterns above still have a default action (from public #75).
    pub default_action: bool,
}

/// The UIA properties the backend caches for each element.
#[derive(Debug, Clone, Default)]
pub struct UiaElement {
    /// Index of the live IUIAutomationElement in the backend's store.
    pub handle: usize,
    pub patterns: Patterns,
    /// A field for more than one line ([`several_lines`]), asked at act time.
    pub several_lines: bool,
    pub control_type: i32,
    pub name: String,
    pub automation_id: String,
    pub help_text: String,
    /// ValuePattern.Value; never read for password fields.
    pub value: Option<String>,
    /// The state of a check box, a switch or a radio button ([`is_on`]).
    pub on: Option<bool>,
    /// Unfolded: a combo box that shows its list.
    pub is_open: bool,
    pub is_enabled: bool,
    /// UIA_IsPasswordPropertyId.
    pub is_password: bool,
    /// UIA_IsOffscreenPropertyId: scrolled out of view, or hidden.
    pub is_offscreen: bool,
    /// UIA_FrameworkIdPropertyId.
    pub framework: String,
    /// Scrolls up and down: (how far down, how much is in view), in percent.
    pub scroll: Option<(f64, f64)>,
    pub process_id: u32,
    /// BoundingRectangle mapped to frame pixels by the backend.
    pub rect: [i64; 4],
    /// UIA_ClassNamePropertyId.
    pub class_name: String,
    /// UIA_IsDialogPropertyId.
    pub is_dialog: bool,
    /// UIA_WindowIsModalPropertyId.
    pub is_modal: bool,
    pub children: Vec<UiaElement>,
}

fn non_empty(s: &str) -> Option<String> {
    (!s.trim().is_empty()).then(|| s.to_string())
}

/// A closed combo box of Windows' own apps has no value; the one item in it is
/// what was chosen.
fn chosen(e: &UiaElement) -> Option<&UiaElement> {
    let closed = e.control_type == control::COMBO_BOX && !e.is_open;
    let mut items = e.children.iter().filter(|c| c.control_type == control::LIST_ITEM);
    items.next().filter(|_| closed && items.next().is_none())
}

/// The combo box that shows its list now; an app has one at most.
pub fn open_box(found: &[UiaElement]) -> Option<&UiaElement> {
    found.iter().find_map(|e| match e.control_type {
        control::COMBO_BOX if e.is_open => Some(e),
        _ => open_box(&e.children),
    })
}

/// The window class of the open list of a classic combo box.
const CLASSIC_LIST: &str = "ComboLBox";

/// An item of a classic list box or of the open list of a classic combo box.
/// Windows can "select" it, but the app never hears of it: only a click
/// chooses it.
pub fn in_classic_list(found: &[UiaElement], handle: usize) -> bool {
    let classic = |e: &UiaElement| {
        let class = e.class_name.to_lowercase(); // also TListBox, WindowsForms10.LISTBOX.app
        matches!(e.framework.as_str(), "Win32" | "WinForm") && (class.contains("listbox") || class == "combolbox")
    };
    found
        .iter()
        .any(|e| in_classic_list(&e.children, handle) || classic(e) && e.children.iter().any(|c| c.handle == handle))
}

/// What an element opens on top of the app, with all that is in it: "menu"
/// for a menu and for the open list of a combo box, which is in the box
/// (`parent`) or, for a classic one, in a window of its own.
pub fn layer(e: &UiaElement, parent: Option<&UiaElement>) -> Option<&'static str> {
    let of_open_box = parent.is_some_and(|p| p.control_type == control::COMBO_BOX && p.is_open);
    match e.control_type {
        control::MENU => Some("menu"),
        control::LIST | control::LIST_ITEM if of_open_box || e.class_name == CLASSIC_LIST => Some("menu"),
        _ => None,
    }
}

/// What the table shows as an element's value: "on" or "off" for what can be
/// switched, so "turn it off" can see that it is off already.
fn shown_value(e: &UiaElement) -> Option<String> {
    if e.is_password {
        return None;
    }
    match e.on {
        Some(on) => Some(if on { "on" } else { "off" }.into()),
        None => match (&e.value, chosen(e)) {
            (Some(v), _) if !v.is_empty() => Some(v.clone()),
            (_, Some(item)) => Some(clip_value(&item.name)),
            (v, None) => v.clone(),
        },
    }
}

/// `start_time` answers the start time of a pid (GetProcessTimes), so each
/// node carries the app instance it belongs to and the core can drop nodes
/// of any other process.
pub fn to_ax(e: &UiaElement, start_time: &dyn Fn(u32) -> Option<u64>) -> AxNode {
    AxNode {
        role: role(e.control_type).to_string(),
        title: non_empty(&e.name),
        label: non_empty(&e.help_text),
        placeholder: None,
        id: non_empty(&e.automation_id),
        value: shown_value(e),
        enabled: e.is_enabled,
        secure: e.is_password,
        owner: start_time(e.process_id).map(|start_time| TargetBinding {
            pid: e.process_id,
            start_time,
        }),
        rect: e.rect,
        dialog: !e.is_password && is_dialog(e),
        layer: layer(e, None).map(str::to_string),
        children: if e.is_password {
            Vec::new()
        } else {
            let said = chosen(e).map(|c| c.handle); // the value says it
            let more = e.children.iter().filter(|c| said != Some(c.handle));
            more.map(|c| AxNode {
                layer: layer(c, Some(e)).map(str::to_string),
                ..to_ax(c, start_time)
            })
            .collect()
        },
    }
}

/// The program that draws the pages of apps built on the WebView2 runtime
/// (chat, mail and many others).
pub const PAGE_HOST_IMAGE: &str = "msedgewebview2.exe";

/// An element of process `image` inside an app's own window is the app's:
/// the app started this process to draw its page. Like the pixels there, it
/// belongs to the window. Any other process in a window keeps its own name
/// and is dropped by the core, so a program cannot lend itself an app.
pub fn draws_page_for(image: &str, parent: Option<u32>, app: u32) -> bool {
    let file = image.rsplit(['\\', '/']).next().unwrap_or_default();
    file.eq_ignore_ascii_case(PAGE_HOST_IMAGE) && parent == Some(app)
}

/// A BoundingRectangle (`[left, top, width, height]` in screen pixels) to
/// pixels of the frame that shows `region` (global points; on Windows the
/// client is per-monitor DPI aware, so points are physical pixels) at `frame`.
pub fn frame_rect(screen: [f64; 4], region: [f64; 4], frame: [u32; 2]) -> [i64; 4] {
    let sx = frame[0] as f64 / region[2];
    let sy = frame[1] as f64 / region[3];
    [
        ((screen[0] - region[0]) * sx).round() as i64,
        ((screen[1] - region[1]) * sy).round() as i64,
        (screen[2] * sx).round() as i64,
        (screen[3] * sy).round() as i64,
    ]
}

/// The live element the session picked from the table: walked with the same
/// rules as the table (other processes and password subtrees skipped), same
/// role and names, rect within a pixel. None when it is gone.
pub fn locate<'a>(
    roots: &'a [UiaElement],
    el: &AxElement,
    start_time: &dyn Fn(u32) -> Option<u64>,
    target: TargetBinding,
) -> Option<&'a UiaElement> {
    fn walk<'a>(
        e: &'a UiaElement,
        el: &AxElement,
        start_time: &dyn Fn(u32) -> Option<u64>,
        target: TargetBinding,
    ) -> Option<&'a UiaElement> {
        if e.is_password || start_time(e.process_id) != Some(target.start_time) || e.process_id != target.pid {
            return None;
        }
        let n = to_ax(
            &UiaElement {
                children: Vec::new(),
                ..e.clone()
            },
            start_time,
        );
        let close = |a: i64, b: i64| (a - b).abs() <= 1;
        if n.role == el.role
            && (n.title.as_ref(), n.label.as_ref(), n.id.as_ref())
                == (el.title.as_ref(), el.label.as_ref(), el.id.as_ref())
            && close(n.rect[0], el.x)
            && close(n.rect[1], el.y)
            && close(n.rect[2], el.w)
            && close(n.rect[3], el.h)
        {
            return Some(e);
        }
        e.children.iter().find_map(|c| walk(c, el, start_time, target))
    }
    roots.iter().find_map(|r| walk(r, el, start_time, target))
}

/// What the session knows as "nothing to press (or to type into) here": it
/// then uses the element's place instead. Also the answer when the app
/// ignored the request, so nothing is done twice.
pub const NO_PRESS: &str = "bad_command: element has no press action";
pub const NO_TEXT: &str = "bad_command: element takes no text";

/// HRESULTs UI Automation calls fail with.
pub mod code {
    pub const E_ACCESSDENIED: u32 = 0x8007_0005;
    pub const ELEMENT_NOT_ENABLED: u32 = 0x8004_0200;
    pub const ELEMENT_NOT_AVAILABLE: u32 = 0x8004_0201;
    pub const TIMEOUT: u32 = 0x8013_1505;
    /// The process on the other side ended.
    pub const SERVER_UNAVAILABLE: u32 = 0x8007_06BA;
    pub const DISCONNECTED: u32 = 0x8001_0108;
}

/// What a failed action means for the caller, from its HRESULT. A timeout is
/// not a failure: an app that opens a dialog from a button often answers only
/// when the dialog is closed. What can be checked is checked afterwards.
pub fn act_failed(hresult: u32, act: &UiaAct) -> Result<(), String> {
    Err(match hresult {
        code::TIMEOUT => return Ok(()),
        code::ELEMENT_NOT_AVAILABLE | code::SERVER_UNAVAILABLE | code::DISCONNECTED => "stale_target",
        code::ELEMENT_NOT_ENABLED => "element_disabled",
        code::E_ACCESSDENIED => "bad_command: that app runs as administrator, so Windows does not let Freefall use it",
        _ => act.ignored(),
    }
    .into())
}

/// What the backend does through UI Automation for one action.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UiaAct {
    Invoke,
    Toggle,
    Select,
    Expand,
    /// CB_SHOWDROPDOWN: a classic list that says nothing of opening.
    DropDown,
    /// LegacyIAccessiblePattern.DoDefaultAction: the last press fallback.
    DefaultAction,
    Focus,
    /// ValuePattern.SetValue with the whole new value.
    SetValue(String),
}

impl UiaAct {
    /// `observed.via` for the result.
    pub fn via(&self) -> &'static str {
        match self {
            UiaAct::Invoke
            | UiaAct::Toggle
            | UiaAct::Select
            | UiaAct::Expand
            | UiaAct::DropDown
            | UiaAct::DefaultAction => "ax-press",
            UiaAct::Focus => "ax-focus",
            UiaAct::SetValue(_) => "ax-value",
        }
    }
    /// The error for an action the app took no notice of.
    pub fn ignored(&self) -> &'static str {
        match self {
            UiaAct::SetValue(_) => NO_TEXT,
            _ => NO_PRESS,
        }
    }
}

/// A box taller than this at 100 % scaling shows more than one line.
const ONE_LINE: f64 = 48.0;

/// Is a field made for more than one line? A page says it outright in `aria`
/// (AriaProperties): there a field for one line can be as high as the design
/// wants, and one for a long text as low as its first line. Elsewhere the
/// `height` of its box tells, in pixels at 100 % scaling.
pub fn several_lines(control_type: i32, height: f64, aria: &str) -> bool {
    let says = |what: &str| aria.split(';').any(|p| p == what);
    match control_type {
        control::DOCUMENT => true,
        control::COMBO_BOX => false,
        _ => says("multiline=true") || height > ONE_LINE && !says("multiline=false"),
    }
}

/// The field is where a message is written, by its name or description: what
/// is in it is the user's draft. Not a box to search messages with, nor a
/// post code.
fn is_message(e: &UiaElement) -> bool {
    const WRITTEN: [&str; 6] = ["message", "reply", "comment", "post", "chat", "note"];
    [&e.name, &e.help_text].into_iter().any(|text| {
        let text = text.to_lowercase();
        let words: Vec<&str> = text
            .split(|c: char| !c.is_alphanumeric())
            .filter(|w| !w.is_empty())
            .collect();
        let looks_for = words.iter().any(|w| matches!(*w, "search" | "find" | "filter"));
        let written = words.iter().enumerate().any(|(i, w)| {
            let one = w.strip_suffix('s').unwrap_or(w);
            let code = matches!(words.get(i + 1), Some(&"code" | &"office"));
            WRITTEN.contains(&one) && !(one == "post" && code)
        });
        written && !looks_for
    })
}

/// What a field holds after `text` was typed into it, from what it holds now.
///
/// A one-line field (an address, a search, "File name:") gets the new text
/// alone, as for a person who tabs into it: Windows selects what is there. A
/// document or a field of several lines keeps its text and gets the new one
/// at its end, and so does a message the user has begun, with a space between.
/// Text of several lines (a poem) begins on a line of its own.
fn after_typing(e: &UiaElement, current: &str, text: &str) -> String {
    // An editable part of a page reports a line break when it is empty.
    if matches!(current, "" | "\n") {
        return text.into();
    }
    let lines = e.control_type == control::DOCUMENT || e.several_lines || current.contains(['\r', '\n']);
    if is_message(e) {
        let apart = current.ends_with(char::is_whitespace) || text.starts_with(char::is_whitespace);
        format!("{current}{}{text}", if apart { "" } else { " " })
    } else if lines {
        let own_line = text.contains('\n') && !current.ends_with(['\r', '\n']);
        format!("{current}{}{text}", if own_line { "\n" } else { "" })
    } else {
        text.into()
    }
}

/// Pick the pattern for an action, without the pointer. `current` is the
/// field's ValuePattern.Value read just before (never for a password field);
/// [`after_typing`] says what becomes of it. `background`: focusing would take
/// the keyboard from the app the user is in, which Background mode must not do
/// (#747), so actions whose whole point is focusing are refused with a
/// recoverable `background_focus` error the planner can work around (invoke by
/// coordinate, or switch modes). Invoke/SetValue still run: refusing
/// them would break background element work entirely, and whether the
/// target window incidentally activates is the app's doing, reported
/// honestly in the issue thread for the maintainer's call.
pub fn plan_act(e: &UiaElement, action: &AxAction, current: Option<&str>, background: bool) -> Result<UiaAct, String> {
    if e.is_password {
        return Err("bad_command: secure text fields are never read or typed by element".into());
    }
    if background {
        let wants_focus = match action {
            AxAction::Focus => true,
            // Press on a field plans to Focus (below): same refusal. A list
            // that can be opened takes no keyboard from anybody.
            AxAction::Press if e.control_type == control::COMBO_BOX => {
                !(e.patterns.expand_collapse || e.patterns.drop_down)
            }
            AxAction::Press => matches!(role(e.control_type), "field" | "combobox" | "document"),
            AxAction::Insert(_) => false,
        };
        if wants_focus {
            return Err("background_focus: focusing would steal the foreground in Background mode; use coordinates or Drive mode".into());
        }
    }
    let p = e.patterns;
    let field = matches!(role(e.control_type), "field" | "combobox" | "document");
    Ok(match action {
        AxAction::Focus => UiaAct::Focus,
        AxAction::Press if p.invoke => UiaAct::Invoke,
        AxAction::Press if p.toggle => UiaAct::Toggle,
        AxAction::Press if p.selection_item => UiaAct::Select,
        AxAction::Press if p.expand_collapse => UiaAct::Expand,
        AxAction::Press if p.drop_down => UiaAct::DropDown,
        // "press #N" on a text field focuses it (the planner prompt says so).
        AxAction::Press if field => UiaAct::Focus,
        // Only when no modern pattern is there: one action, chosen here, never a try-and-fall-through.
        AxAction::Press if p.default_action => UiaAct::DefaultAction,
        AxAction::Press => return Err(NO_PRESS.into()),
        AxAction::Insert(text) if p.value => {
            let current = current.ok_or("bad_command: could not read the current field value")?;
            UiaAct::SetValue(after_typing(e, current, text))
        }
        AxAction::Insert(_) => return Err(NO_TEXT.into()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use freefall_client_core::privacy::element_table;

    #[test]
    fn a_document_is_not_a_text_field() {
        // The brain treats "field" as a text field that keeps focus; a
        // Document is a whole web page or document.
        assert_eq!(role(control::DOCUMENT), "document");
        assert_eq!(role(control::EDIT), "field");
    }

    #[test]
    fn maps_controls_and_never_lists_password_fields_or_other_processes() {
        let me = TargetBinding {
            pid: 10,
            start_time: 99,
        };
        let el = |control_type, name: &str, pid, rect| UiaElement {
            control_type,
            name: name.into(),
            is_enabled: true,
            process_id: pid,
            rect,
            ..Default::default()
        };
        let mut pw = el(control::EDIT, "Password", 10, [0, 40, 100, 20]);
        pw.is_password = true;
        pw.value = Some("hunter2".into());
        let mut window = el(control::WINDOW, "Sign in", 10, [0, 0, 400, 300]);
        window.children = vec![
            el(control::EDIT, "User", 10, [0, 10, 100, 20]),
            pw,
            el(control::BUTTON, "OK", 10, [0, 80, 50, 20]),
            el(control::BUTTON, "Injected", 11, [0, 120, 50, 20]),
        ];
        let start = |pid: u32| Some(if pid == 10 { 99 } else { 1 });
        let node = to_ax(&window, &start);
        assert_eq!(node.children[1].value, None);
        let (table, _) = element_table(&[node], me, [400, 300]);
        let names: Vec<_> = table
            .iter()
            .map(|e| (e.role.as_str(), e.title.clone().unwrap()))
            .collect();
        assert_eq!(names, vec![("field", "User".to_string()), ("button", "OK".to_string())]);
        assert_eq!(role(control::SPLIT_BUTTON), "button");
        assert_eq!(role(12345), "group");
    }

    #[test]
    fn a_button_in_a_dialog_carries_its_text() {
        let me = TargetBinding {
            pid: 10,
            start_time: 99,
        };
        let start = |pid: u32| (pid == 10).then_some(99);
        let el = |control_type, name: &str, rect| UiaElement {
            control_type,
            name: name.into(),
            is_enabled: true,
            process_id: 10,
            rect,
            ..Default::default()
        };
        type Mark = fn(&mut UiaElement);
        let dialogs: [(&str, Mark); 4] = [
            ("IsDialog", |d| d.is_dialog = true),
            ("modal window", |d| d.is_modal = true),
            ("Win32 dialog box", |d| d.class_name = DIALOG_CLASS.into()),
            ("pane with IsDialog (a web dialog)", |d| {
                d.control_type = 50033; // Pane
                d.is_dialog = true;
            }),
        ];
        for (what, mark) in dialogs {
            let mut d = el(control::WINDOW, "Delete report?", [50, 50, 300, 200]);
            mark(&mut d);
            d.children = vec![
                el(control::TEXT, "This cannot be undone.", [60, 60, 200, 20]),
                el(control::BUTTON, "OK", [60, 150, 50, 20]),
            ];
            let mut main = el(control::WINDOW, "Reports", [0, 0, 400, 300]);
            main.children = vec![el(control::BUTTON, "New", [10, 10, 50, 20]), d];
            let (table, _) = element_table(&[to_ax(&main, &start)], me, [400, 300]);
            let dialog = |t: &str| {
                table
                    .iter()
                    .find(|e| e.title.as_deref() == Some(t))
                    .unwrap()
                    .dialog
                    .clone()
            };
            assert_eq!(
                dialog("OK").as_deref(),
                Some("Delete report? This cannot be undone."),
                "{what}"
            );
            assert_eq!(dialog("New"), None, "{what}: outside the dialog");
        }
        // An ordinary window, and a pane that only has the dialog class name, are not dialogs.
        let mut pane = el(50033, "x", [0, 0, 1, 1]);
        pane.class_name = DIALOG_CLASS.into();
        assert!(!is_dialog(&el(control::WINDOW, "Reports", [0, 0, 1, 1])) && !is_dialog(&pane));
    }

    #[test]
    fn a_page_belongs_to_the_app_that_started_its_process() {
        let image = r"C:\Program Files (x86)\Microsoft\EdgeWebView\Application\1\msedgewebview2.exe";
        assert!(draws_page_for(image, Some(10), 10));
        assert!(!draws_page_for(image, Some(11), 10), "another app's page");
        assert!(!draws_page_for(image, None, 10));
        assert!(
            !draws_page_for(r"C:\x\helper.exe", Some(10), 10),
            "any other child process"
        );
        assert!(!draws_page_for("", Some(10), 10));
    }

    #[test]
    fn rects_map_into_the_frame() {
        // A 2560-wide region shown in a 1280-wide frame, offset by its origin.
        assert_eq!(
            frame_rect([300.0, 200.0, 100.0, 40.0], [100.0, 100.0, 2560.0, 1600.0], [1280, 800]),
            [100, 50, 50, 20]
        );
        assert_eq!(
            frame_rect([0.0, 0.0, 10.0, 10.0], [0.0, 0.0, 100.0, 100.0], [100, 100]),
            [0, 0, 10, 10]
        );
    }

    fn fixture() -> (UiaElement, TargetBinding) {
        let me = TargetBinding {
            pid: 10,
            start_time: 99,
        };
        let mut field = UiaElement {
            handle: 1,
            control_type: control::EDIT,
            name: "Name".into(),
            is_enabled: true,
            process_id: 10,
            rect: [10, 20, 200, 24],
            ..Default::default()
        };
        field.patterns.value = true;
        let mut button = UiaElement {
            handle: 2,
            control_type: control::BUTTON,
            name: "Press me".into(),
            is_enabled: true,
            process_id: 10,
            rect: [10, 100, 90, 30],
            ..Default::default()
        };
        button.patterns.invoke = true;
        let mut pw = UiaElement {
            handle: 3,
            control_type: control::EDIT,
            name: "Press me".into(),
            is_password: true,
            is_enabled: true,
            process_id: 10,
            rect: [10, 100, 90, 30],
            ..Default::default()
        };
        pw.patterns = Patterns {
            invoke: true,
            value: true,
            ..Default::default()
        };
        let window = UiaElement {
            handle: 0,
            control_type: control::WINDOW,
            name: "Fixture".into(),
            is_enabled: true,
            process_id: 10,
            rect: [0, 0, 400, 300],
            children: vec![pw, field, button],
            ..Default::default()
        };
        (window, me)
    }

    #[test]
    fn locate_finds_the_table_element_and_never_a_password_field() {
        let (window, me) = fixture();
        let start = |pid: u32| (pid == 10).then_some(99);
        let (table, _) = element_table(&[to_ax(&window, &start)], me, [400, 300]);
        let button = table.iter().find(|e| e.role == "button").unwrap();
        // The password field has the same name and rect; it is skipped, the button found.
        assert_eq!(
            locate(std::slice::from_ref(&window), button, &start, me)
                .unwrap()
                .handle,
            2
        );
        let mut moved = button.clone();
        moved.y += 5;
        assert!(locate(std::slice::from_ref(&window), &moved, &start, me).is_none());
        let reused = TargetBinding { pid: 10, start_time: 1 };
        assert!(
            locate(std::slice::from_ref(&window), button, &start, reused).is_none(),
            "pid reused"
        );
    }

    #[test]
    fn actions_pick_a_pattern_without_the_pointer() {
        let (window, _) = fixture();
        let [pw, field, button] = [&window.children[0], &window.children[1], &window.children[2]];
        assert_eq!(plan_act(button, &AxAction::Press, None, false).unwrap(), UiaAct::Invoke);
        assert_eq!(
            plan_act(button, &AxAction::Focus, None, false).unwrap().via(),
            "ax-focus"
        );
        assert!(plan_act(button, &AxAction::Insert("x".into()), None, false).is_err());
        assert_eq!(plan_act(field, &AxAction::Press, None, false).unwrap(), UiaAct::Focus);
        let insert = AxAction::Insert("lo".into());
        let set = plan_act(field, &insert, Some("hel"), false).unwrap();
        assert_eq!((set.via(), set), ("ax-value", UiaAct::SetValue("lo".into())));
        let empty = plan_act(field, &insert, Some(""), false).unwrap();
        assert_eq!(empty, UiaAct::SetValue("lo".into()));
        assert!(plan_act(field, &insert, None, false).is_err());
        assert!(plan_act(pw, &AxAction::Insert("secret".into()), None, false).is_err());
        assert!(plan_act(pw, &AxAction::Press, None, false).is_err());
        let mut check = UiaElement {
            control_type: control::CHECK_BOX,
            ..Default::default()
        };
        check.patterns.toggle = true;
        assert_eq!(plan_act(&check, &AxAction::Press, None, false).unwrap(), UiaAct::Toggle);
        let text = UiaElement {
            control_type: control::TEXT,
            ..Default::default()
        };
        assert!(plan_act(&text, &AxAction::Press, None, false).is_err());
    }

    /// What a field of this name and height, which holds `held`, holds after
    /// `text` was typed into it.
    fn typed(control_type: i32, name: &str, height: f64, held: &str, text: &str) -> String {
        let mut e = UiaElement {
            control_type,
            name: name.into(),
            several_lines: several_lines(control_type, height, ""),
            ..Default::default()
        };
        e.patterns.value = true;
        match plan_act(&e, &AxAction::Insert(text.into()), Some(held), true).unwrap() {
            UiaAct::SetValue(v) => v,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn typing_into_a_one_line_field_replaces_what_is_there() {
        use control::*;
        for (control_type, name, height, held, text) in [
            (EDIT, "Address and search bar", 34.0, "https://example.com/a", "cats"),
            (EDIT, "File name:", 23.0, "*.txt", "notes.txt"),
            (COMBO_BOX, "File name:", 23.0, "*.txt", "notes.txt"),
            (EDIT, "Search", 32.0, "dogs", "cats"),
            (EDIT, "", 48.0, "dogs", "cats"),
            (COMBO_BOX, "Font, with a heading above it", 55.0, "Arial", "Calibri"),
            // These only look like a message.
            (EDIT, "Search messages", 32.0, "dogs", "cats"),
            (EDIT, "Post code", 24.0, "110001", "560001"),
            (EDIT, "Notebook", 24.0, "old", "new"),
        ] {
            assert_eq!(typed(control_type, name, height, held, text), text, "{name}");
        }
    }

    #[test]
    fn typing_into_a_begun_message_keeps_the_draft() {
        for (name, height, held, text, want) in [
            ("Type a message", 40.0, "Hi Ada,", "see you", "Hi Ada, see you"),
            ("Type a message", 40.0, "Hi Ada, ", "see you", "Hi Ada, see you"),
            ("Type a message", 40.0, "Hi Ada,", " see you", "Hi Ada, see you"),
            ("Type a message", 90.0, "Hi Ada,", "see you", "Hi Ada, see you"),
            ("Type a message", 90.0, "Hi\nAda,\n", "see you", "Hi\nAda,\nsee you"),
            ("Type a message", 40.0, "", "see you", "see you"),
            ("Type a message", 40.0, "\n", "see you", "see you"),
            ("Reply to Ada", 30.0, "a", "b", "a b"),
            ("Chat", 30.0, "a", "b", "a b"),
            ("Create a POST", 30.0, "a", "b", "a b"),
            ("Comments", 30.0, "a", "b", "a b"),
            ("Add a note", 30.0, "a", "b", "a b"),
        ] {
            assert_eq!(typed(control::EDIT, name, height, held, text), want, "{name}");
        }
        let described = UiaElement {
            control_type: control::EDIT,
            help_text: "Write a comment...".into(),
            ..Default::default()
        };
        assert_eq!(after_typing(&described, "I think", "so"), "I think so");
    }

    #[test]
    fn typing_into_several_lines_adds_at_the_end() {
        use control::*;
        for (control_type, height, held, text, want) in [
            (EDIT, 120.0, "one", " two", "one two"),
            (EDIT, 120.0, "one", "two", "onetwo"),
            (EDIT, 24.0, "one\r\ntwo", "three", "one\r\ntwothree"),
            (DOCUMENT, 20.0, "one", "two", "onetwo"),
            (DOCUMENT, 20.0, "\r\n\r\n", "two", "\r\n\r\ntwo"),
            // A poem begins on a line of its own.
            (DOCUMENT, 20.0, "one", "two\nthree", "one\ntwo\nthree"),
            (DOCUMENT, 20.0, "one\r\n", "two\nthree", "one\r\ntwo\nthree"),
        ] {
            assert_eq!(typed(control_type, "Description", height, held, text), want);
        }
        // A page knows better than the height of its design.
        assert!(!several_lines(
            EDIT,
            56.0,
            "readonly=false;multiline=false;required=false"
        ));
        assert!(several_lines(EDIT, 24.0, "readonly=false;multiline=true"));
        assert!(several_lines(EDIT, 56.0, "") && !several_lines(EDIT, 24.0, ""));
        assert!(
            !several_lines(COMBO_BOX, 56.0, "multiline=true"),
            "a search with suggestions"
        );
    }

    #[test]
    fn a_closed_combo_box_shows_what_was_chosen() {
        let item = |name: &&str| UiaElement {
            control_type: control::LIST_ITEM,
            name: name.to_string(),
            ..Default::default()
        };
        for (value, is_open, items, want) in [
            (Some(""), false, &["Sleep"][..], Some("Sleep")),
            (None, false, &["Sleep"], Some("Sleep")),
            (Some("Italy"), false, &["India"], Some("Italy")),
            (Some(""), true, &["Sleep"], Some("")), // a list to choose from
            (Some(""), false, &["Sleep", "Off"], Some("")),
            (None, false, &[], None),
        ] {
            let e = UiaElement {
                control_type: control::COMBO_BOX,
                value: value.map(str::to_string),
                is_open,
                children: items.iter().map(item).collect(),
                ..Default::default()
            };
            let node = to_ax(&e, &|_| None);
            assert_eq!(node.value.as_deref(), want, "{value:?} {items:?}");
            let repeated = !is_open && items.len() == 1;
            assert_eq!(node.children.len(), if repeated { 0 } else { items.len() });
        }
    }

    #[test]
    fn an_open_list_is_a_menu_on_top_of_the_app() {
        let el = |control_type, is_open, class: &str, children| UiaElement {
            control_type,
            is_open,
            class_name: class.into(),
            children,
            ..Default::default()
        };
        let item = || el(control::LIST_ITEM, false, "", Vec::new());
        let open = el(control::COMBO_BOX, true, "", vec![item()]);
        let closed = el(control::COMBO_BOX, false, "", vec![item()]);
        assert_eq!(layer(&item(), Some(&open)), Some("menu"));
        assert_eq!(layer(&item(), Some(&closed)), None);
        assert_eq!(layer(&item(), None), None, "in a list of the page");
        assert_eq!(layer(&open, None), None, "the box itself is in the page");
        let button = el(control::BUTTON, false, "", Vec::new());
        assert_eq!(layer(&button, Some(&open)), None, "the arrow of the box");
        assert_eq!(
            layer(&el(control::LIST, false, "ComboLBox", vec![item()]), None),
            Some("menu")
        );
        assert_eq!(layer(&el(control::LIST, false, "ListBox", vec![item()]), None), None);
        assert_eq!(
            layer(&el(control::MENU, false, "#32768", Vec::new()), None),
            Some("menu")
        );
        let page = el(control::WINDOW, false, "", vec![closed, open.clone()]);
        assert!(open_box(&[page]).is_some_and(|b| b.is_open));
        assert!(open_box(&open.children).is_none());
    }

    #[test]
    fn a_classic_list_hears_only_clicks() {
        let found = |framework: &str, class: &str| {
            let item = UiaElement {
                handle: 7,
                control_type: control::LIST_ITEM,
                ..Default::default()
            };
            let list = UiaElement {
                control_type: control::LIST,
                framework: framework.into(),
                class_name: class.into(),
                children: vec![item],
                ..Default::default()
            };
            let window = UiaElement {
                children: vec![list],
                ..Default::default()
            };
            in_classic_list(&[window], 7)
        };
        for class in ["ListBox", "ComboLBox", "TListBox"] {
            assert!(found("Win32", class), "{class}");
        }
        assert!(found("WinForm", "WindowsForms10.LISTBOX.app.0.1"));
        assert!(!found("Win32", "SysListView32"), "it tells the app itself");
        assert!(!found("WPF", "ListBox") && !found("XAML", "ListBox"));
    }

    #[test]
    fn an_open_list_is_not_a_dialog() {
        let modal = |control_type| {
            is_dialog(&UiaElement {
                control_type,
                is_modal: true,
                ..Default::default()
            })
        };
        assert!(modal(control::WINDOW) && !modal(control::COMBO_BOX));
    }

    #[test]
    fn a_switch_shows_whether_it_is_on() {
        use control::*;
        assert_eq!(is_on(CHECK_BOX, Some(1), None), Some(true));
        assert_eq!(
            is_on(BUTTON, Some(0), None),
            Some(false),
            "a switch in Windows Settings"
        );
        assert_eq!(is_on(BUTTON, None, None), None, "an ordinary button");
        assert_eq!(is_on(CHECK_BOX, Some(2), None), None, "neither");
        assert_eq!(is_on(RADIO_BUTTON, None, Some(true)), Some(true));
        assert_eq!(
            is_on(RADIO_BUTTON, Some(0), None),
            Some(false),
            "a toolkit that toggles them"
        );
        assert_eq!(is_on(LIST_ITEM, None, Some(true)), None, "selected, not switched on");
        let value = |on, is_password| {
            let e = UiaElement {
                control_type: CHECK_BOX,
                value: Some("x".into()),
                on,
                is_password,
                ..Default::default()
            };
            to_ax(&e, &|_| None).value
        };
        assert_eq!(value(Some(true), false).as_deref(), Some("on"));
        assert_eq!(value(Some(false), false).as_deref(), Some("off"));
        assert_eq!(value(None, false).as_deref(), Some("x"));
        assert_eq!(value(Some(true), true), None);
    }

    #[test]
    fn default_action_is_the_last_press_fallback_and_never_for_passwords() {
        // A classic Win32 control with only LegacyIAccessible: pressable without the pointer.
        let mut legacy = UiaElement {
            control_type: control::BUTTON,
            ..Default::default()
        };
        legacy.patterns.default_action = true;
        let act = plan_act(&legacy, &AxAction::Press, None, false).unwrap();
        assert_eq!((act.via(), act), ("ax-press", UiaAct::DefaultAction));
        // A modern pattern always wins; a text field is still focused, not "pressed".
        legacy.patterns.invoke = true;
        assert_eq!(
            plan_act(&legacy, &AxAction::Press, None, false).unwrap(),
            UiaAct::Invoke
        );
        let mut field = UiaElement {
            control_type: control::EDIT,
            ..Default::default()
        };
        field.patterns.default_action = true;
        assert_eq!(plan_act(&field, &AxAction::Press, None, false).unwrap(), UiaAct::Focus);
        // Never on a password field, and never for typing.
        let mut pw = UiaElement {
            control_type: control::EDIT,
            is_password: true,
            ..Default::default()
        };
        pw.patterns.default_action = true;
        assert!(plan_act(&pw, &AxAction::Press, None, false).is_err());
        let mut other = UiaElement {
            control_type: control::BUTTON,
            ..Default::default()
        };
        other.patterns.default_action = true;
        assert!(plan_act(&other, &AxAction::Insert("x".into()), None, false).is_err());
    }

    #[test]
    fn the_focused_element_is_named_by_itself_or_what_is_around_it() {
        let el = |control_type, name: &str, help: &str| UiaElement {
            control_type,
            name: name.into(),
            help_text: help.into(),
            ..Default::default()
        };
        let window = el(control::WINDOW, "Blog post draft", "");
        let group = el(50026, "Delete account", "");
        let around = [el(50026, " ", ""), group, window.clone()];
        assert_eq!(focus_title(&el(control::BUTTON, "OK", "Saves"), &around), "OK");
        assert_eq!(focus_title(&el(control::BUTTON, "", "Saves"), &around), "Saves");
        assert_eq!(focus_title(&el(control::BUTTON, "", ""), &around), "Delete account");
        assert_eq!(
            focus_title(&el(control::BUTTON, "", ""), &[window]),
            "",
            "not the window's title"
        );
        let long = focus_title(&el(control::BUTTON, &"x".repeat(500), ""), &[]);
        assert_eq!(long.len(), MAX_TITLE_CHARS);
    }

    #[test]
    fn a_page_that_shows_nothing_may_hide_a_password_field() {
        let el = |control_type, class: &str, framework: &str| UiaElement {
            control_type,
            class_name: class.into(),
            framework: framework.into(),
            ..Default::default()
        };
        assert!(hides_focus(
            &el(control::PANE, "Chrome_RenderWidgetHostHWND", "Win32"),
            false
        ));
        assert!(
            hides_focus(&el(control::WINDOW, "Chrome_WidgetWin_1", "Chrome"), true),
            "the focus is inside"
        );
        assert!(hides_focus(&el(control::WINDOW, "MozillaWindowClass", "Gecko"), true));
        assert!(hides_focus(&el(control::DOCUMENT, "", "Chrome"), false));
        assert!(
            !hides_focus(&el(control::DOCUMENT, "", "Chrome"), true),
            "the page itself has the focus"
        );
        assert!(!hides_focus(&el(control::DOCUMENT, "Edit", "Win32"), false), "Notepad");
        assert!(!hides_focus(&el(control::EDIT, "OmniboxViewViews", "Chrome"), false));
    }

    #[test]
    fn a_failed_action_says_what_to_do_next() {
        let set = UiaAct::SetValue("x".into());
        assert_eq!(
            act_failed(code::TIMEOUT, &UiaAct::Invoke),
            Ok(()),
            "busy with what it was told"
        );
        assert_eq!(
            act_failed(code::ELEMENT_NOT_AVAILABLE, &set),
            Err("stale_target".into())
        );
        assert_eq!(
            act_failed(code::SERVER_UNAVAILABLE, &UiaAct::Focus),
            Err("stale_target".into())
        );
        assert_eq!(
            act_failed(code::ELEMENT_NOT_ENABLED, &set),
            Err("element_disabled".into())
        );
        assert!(
            act_failed(code::E_ACCESSDENIED, &set)
                .unwrap_err()
                .contains("administrator")
        );
        // Anything else did nothing: the caller may click or type at its place.
        assert_eq!(act_failed(0x8000_4005, &set), Err(NO_TEXT.into()));
        assert_eq!(act_failed(0x8013_1509, &UiaAct::Toggle), Err(NO_PRESS.into()));
    }

    #[test]
    fn values_are_read_for_plain_fields_only() {
        assert!(reads_value(control::EDIT, false, false));
        assert!(!reads_value(control::EDIT, true, false), "password field");
        assert!(!reads_value(control::EDIT, false, true), "under a password field");
        assert!(!reads_value(control::BUTTON, false, false));
        assert!(!reads_value(control::DOCUMENT, false, false), "documents can be huge");
        assert_eq!(clip_value(&"x".repeat(500)).len(), MAX_VALUE_CHARS);
        assert!(
            !property::CACHED.contains(&30045) && !property::DIALOG.contains(&30045),
            "the value is never in the cache request"
        );
    }
    #[test]
    fn background_refuses_focus_stealing_actions() {
        // #747: in Background mode, Focus and Press-on-a-field (which plans
        // to Focus) would steal the foreground window. Refuse recoverably.
        let button = UiaElement {
            control_type: control::BUTTON,
            patterns: Patterns {
                invoke: true,
                ..Default::default()
            },
            ..Default::default()
        };
        let field = UiaElement {
            control_type: control::EDIT,
            patterns: Patterns {
                value: true,
                ..Default::default()
            },
            ..Default::default()
        };
        let err = plan_act(&button, &AxAction::Focus, None, true).unwrap_err();
        assert!(err.starts_with("background_focus"), "{err}");
        let err = plan_act(&field, &AxAction::Press, None, true).unwrap_err();
        assert!(err.starts_with("background_focus"), "{err}");
        // A list opens without the keyboard, unless it can only be focused.
        let mut list = UiaElement {
            control_type: control::COMBO_BOX,
            patterns: Patterns {
                expand_collapse: true,
                value: true,
                ..Default::default()
            },
            ..Default::default()
        };
        assert_eq!(plan_act(&list, &AxAction::Press, None, true).unwrap(), UiaAct::Expand);
        list.patterns.expand_collapse = false;
        list.patterns.drop_down = true;
        assert_eq!(plan_act(&list, &AxAction::Press, None, true).unwrap(), UiaAct::DropDown);
        list.patterns.drop_down = false;
        let err = plan_act(&list, &AxAction::Press, None, true).unwrap_err();
        assert!(err.starts_with("background_focus"), "{err}");
        // Invoke and SetValue still run in Background.
        assert_eq!(plan_act(&button, &AxAction::Press, None, true).unwrap(), UiaAct::Invoke);
        assert!(matches!(
            plan_act(&field, &AxAction::Insert("x".into()), Some(""), true).unwrap(),
            UiaAct::SetValue(_)
        ));
        // Drive mode (background=false) keeps Focus.
        assert_eq!(plan_act(&button, &AxAction::Focus, None, false).unwrap(), UiaAct::Focus);
    }
}
