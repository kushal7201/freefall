//! The OS seams. Each client implements these for its platform; `fakes`
//! implements them for tests on any OS.

use crate::lines::SystemAction;
use crate::opener::Opener;
use crate::plan::PlannedEvent;
use crate::privacy::{AxNode, CapturePlan, ProcessProbe, TargetBinding, WindowInfo};
use crate::protocol::{AxElement, DisplayInfo, Mode, Point};

/// One encoded frame.
#[derive(Debug, Clone)]
pub struct Frame {
    pub jpeg: Vec<u8>,
    pub width: u32,
    pub height: u32,
    /// The process the pixels came from: Some(binding) for a Private-mode
    /// frame built only from that process's windows, None for full screen.
    pub owner: Option<TargetBinding>,
}

pub trait Capture {
    /// Re-read the display layout before bounds are used for a frame
    /// (#748). Default: no-op for backends that already read live
    /// coordinates (X11) or cannot change (portal snapshots). The session
    /// calls this at the top of every capture cycle.
    fn refresh(&mut self) {}
    fn displays(&self) -> Vec<DisplayInfo>;
    /// `[x, y, w, h]` of a display in global points.
    fn display_bounds(&self, display: u32) -> Option<[f64; 4]>;
    /// Top-level windows with their owning process (for Private mode).
    fn windows(&self) -> Vec<WindowInfo>;
    /// Capture what `plan` allows: its region, masked to `plan.keep` when set.
    /// Windows: Windows.Graphics.Capture (per window in Private mode).
    /// Linux: X11 per-window capture, or the ScreenCast portal on Wayland.
    fn grab(&mut self, display: u32, plan: &CapturePlan) -> Result<Frame, String>;
    /// A plain gray JPEG of this size, sent while the screen cannot be
    /// captured (a locked screen, a remote session): requests that need no
    /// picture still work. None: this client sends nothing then.
    fn blank(&mut self, _width: u32, _height: u32) -> Option<Vec<u8>> {
        None
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum AxAction {
    Press,
    Focus,
    Insert(String),
}

pub trait Accessibility {
    /// The bound target's accessibility tree, rects in pixels of the frame
    /// that shows `region` at `frame` size. Reads only that process.
    /// Windows: UI Automation. Linux: AT-SPI.
    fn tree(&mut self, target: TargetBinding, region: [f64; 4], frame: [u32; 2]) -> Result<Vec<AxNode>, String>;
    /// Act on an element without the pointer (invoke, focus, set value).
    /// Returns the `observed.via` value: ax-press, ax-focus, ax-insert, ax-value.
    fn act(&mut self, target: TargetBinding, element: &AxElement, action: &AxAction) -> Result<&'static str, String>;
    /// `act` opens a list ("combobox") without the keyboard, and refuses in
    /// Background mode the ones it cannot open that way.
    fn opens_lists(&self) -> bool {
        false
    }
    /// The element with keyboard focus, wherever it is. Err when it cannot
    /// be told: a frame may then show a password, so none is sent.
    fn focus(&mut self) -> Result<Option<Focus>, String> {
        Ok(None)
    }
    /// Rects (global points) of the target's password fields, from the last
    /// `tree`: blacked out in every frame.
    fn secure_rects(&mut self, _target: TargetBinding) -> Vec<[f64; 4]> {
        Vec::new()
    }
    /// The text the user selected in `target`, at most `max` characters.
    /// None: nothing selected, or the app does not say. Never from a password field.
    fn selected_text(&mut self, _target: TargetBinding, _max: usize) -> Option<String> {
        None
    }
    /// The readable text of `target`'s document or page, at most `max`
    /// characters. Never from a password field.
    fn document_text(&mut self, _target: TargetBinding, _max: usize) -> Option<String> {
        None
    }
}

/// The focused element, for `client.state` `ax_focus` (the safety gate reads
/// what Space or Return would press) and for hiding a focused password field.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Focus {
    /// Normalized role, as in an element table.
    pub role: String,
    /// Its name. Never its value.
    pub title: String,
    /// Title and text of the dialog around it.
    pub context: Option<String>,
    /// A password field: its rect is blacked out and nothing else is read.
    pub secure: bool,
    /// Global points.
    pub rect: [f64; 4],
    pub owner: Option<TargetBinding>,
}

pub trait Input {
    /// `input_backend` in session.create.
    fn name(&self) -> &'static str;
    /// Post events. Background mode delivers to `target` only (no pointer
    /// takeover); drive mode posts system input. Returns `observed.via`.
    fn post(
        &mut self,
        events: &[PlannedEvent],
        mode: Mode,
        target: Option<TargetBinding>,
    ) -> Result<&'static str, String>;
    /// Keys and buttons the agent holds down now (`plan::Held::names`). A
    /// backend that posts system input tracks them, leaves them out of its
    /// "user holds a modifier" check, and lets go of them in `release_all`.
    fn held(&self) -> Vec<String> {
        Vec::new()
    }
    /// Let go of everything the agent holds; returns what was released. The
    /// session calls it on Esc twice, user takeover, a failed post, `release
    /// all` and exit. A backend whose post fails part way through also
    /// releases before returning the error.
    fn release_all(&mut self) -> Result<Vec<String>, String> {
        Ok(Vec::new())
    }
    /// Let go as a stop does (Esc twice, takeover, a failed post, exit): a
    /// held mouse button first goes back to where it went down
    /// (`Held::let_go_events`), so the control it was dragged onto does not
    /// fire. Backends that hold a button override it.
    fn let_go(&mut self) -> Result<Vec<String>, String> {
        self.release_all()
    }
}

/// What `open "NAME"` opens: `observed.open` in the result.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpenKind {
    App,
    Folder,
    Url,
    /// A `mailto:` link: a draft in the default mail app, never sent.
    Draft,
}

impl OpenKind {
    pub fn as_str(self) -> &'static str {
        match self {
            OpenKind::App => "app",
            OpenKind::Folder => "folder",
            OpenKind::Url => "url",
            OpenKind::Draft => "draft",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Opened {
    pub kind: OpenKind,
    /// The app's name as the user knows it, when an app was opened.
    pub app: Option<String>,
    /// The app instance that has the new window (the browser for a link, the
    /// file manager for a folder): what is worked in next. None: not known.
    pub target: Option<TargetBinding>,
}

/// How a window that is opened comes up.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Show {
    /// Behind the window the user works in. The keyboard stays there.
    Behind,
    /// In front, unless the user types or clicks meanwhile: then behind.
    Front,
    /// In front, or the opening failed: real input follows (Drive).
    Must,
}

/// Opens apps, folders and links by name. Errors start with the code the
/// brain knows: `open_not_found`, `open_scheme_refused`, `open_invalid_url`,
/// `open_failed`, `open_timeout`.
pub trait Launcher {
    /// What `name` is, opening nothing (dry-run).
    fn find(&mut self, name: &str) -> Result<OpenKind, String>;
    /// Open it and wait (bounded) for its window.
    fn open(&mut self, name: &str, show: Show) -> Result<Opened, String>;
}

/// Runs `system ...` lines (volume, windows, screenshot, timers, power).
pub trait System {
    /// Text to show the user, if the action has any ("Volume 40%").
    /// `target`: the app window actions are for.
    fn run(&mut self, action: &SystemAction, target: Option<TargetBinding>) -> Result<Option<String>, String>;
    /// Whether it changes between dark and light colors (`system theme`).
    fn themes(&self) -> bool {
        false
    }
}

/// A running app with a window, as the user knows it.
#[derive(Debug, Clone, PartialEq)]
pub struct AppRef {
    pub binding: TargetBinding,
    /// "Notepad": the product or Store app name, else the file name.
    pub name: String,
    /// "notepad": the executable's file name without `.exe`.
    pub exe: String,
    /// Its topmost window's title. Shown to the user only, never sent.
    pub title: String,
}

/// Which apps are open and which one the user is in. Freefall's own windows
/// are never reported.
pub trait Desktop {
    /// Apps with a visible window, topmost first, each app instance once.
    fn apps(&mut self) -> Vec<AppRef>;
    /// The app the user is in: the topmost one on screen.
    fn front(&mut self) -> Option<AppRef> {
        self.apps().into_iter().next()
    }
    /// `target`'s window has the keyboard now.
    fn has_keyboard(&mut self, _target: TargetBinding) -> bool {
        false
    }
    /// The app whose window is topmost at a global point.
    fn at(&mut self, _x: f64, _y: f64) -> Option<AppRef> {
        None
    }
    /// The user asks or answers now: what they did before is no sign that
    /// they work on something else ([`Show::Front`]).
    fn asked_now(&mut self) {}
    /// Bring `target` to the front (Drive mode, or the user asked).
    fn activate(&mut self, _target: TargetBinding) -> Result<(), String> {
        Err("cannot bring an app to the front here".into())
    }
    /// The topmost window of `target` in global points, as it looks on
    /// screen. Drawings follow it. None: none is on screen.
    fn window_rect(&mut self, _target: TargetBinding) -> Option<[f64; 4]> {
        None
    }
    /// The pointer, global points.
    fn pointer(&mut self) -> Point {
        Point { x: 0.0, y: 0.0 }
    }
    /// Put a PNG on the clipboard (`copy X Y W H`).
    fn copy_image(&mut self, _png: &[u8]) -> Result<(), String> {
        Err("cannot copy pictures here".into())
    }
}

/// Seams a client may have. A client without one never advertises what it
/// is for, and refuses the lines that need it.
#[derive(Default)]
pub struct Extras {
    pub launcher: Option<Opener>,
    pub system: Option<Box<dyn System>>,
    pub desktop: Option<Box<dyn Desktop>>,
}

/// Every OS seam a client needs, boxed so the session is OS-neutral.
pub struct Backends {
    pub capture: Box<dyn Capture>,
    pub ax: Box<dyn Accessibility>,
    pub input: Box<dyn Input>,
    pub probe: Box<dyn ProcessProbe>,
    pub extras: Extras,
}
