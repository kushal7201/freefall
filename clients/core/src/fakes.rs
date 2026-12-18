//! Fake OS backends: a fixture frame, a scripted accessibility tree, an input
//! recorder. They run on any OS and never touch the real screen, pointer or
//! keyboard, so the whole client is testable on a Mac.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::backend::{
    Accessibility, AppRef, AxAction, Backends, Capture, Desktop, Extras, Focus, Frame, Input, Launcher, OpenKind,
    Opened, Show, System,
};
use crate::lines::SystemAction;
use crate::opener::Opener;
use crate::plan::{Held, PlannedEvent};
use crate::privacy::{AxNode, CapturePlan, ProcessProbe, TargetBinding, WindowInfo};
use crate::protocol::{AxElement, DisplayInfo, Mode, Point};

/// 1280x800 JPEG: white, a blue button-sized block in the middle.
pub const FIXTURE_JPEG: &[u8] = include_bytes!("../fixtures/frame.jpg");
pub const FIXTURE_SIZE: [u32; 2] = [1280, 800];

pub struct FakeCapture {
    pub display: DisplayInfo,
    pub windows: Vec<WindowInfo>,
    /// The owner the next frames report (Private mode). None = full screen.
    pub owner: Option<TargetBinding>,
    pub grabs: Rc<RefCell<u32>>,
    /// What each frame was allowed to show.
    pub plans: Rc<RefCell<Vec<CapturePlan>>>,
    /// The next grabs fail with this (locked screen).
    pub broken: Rc<RefCell<Option<String>>>,
}

impl FakeCapture {
    pub fn new() -> Self {
        FakeCapture {
            display: DisplayInfo {
                id: 1,
                width_pt: 1280.0,
                height_pt: 800.0,
                scale: 1.0,
                origin: [0.0, 0.0],
            },
            windows: Vec::new(),
            owner: None,
            grabs: Rc::new(RefCell::new(0)),
            plans: Rc::default(),
            broken: Rc::default(),
        }
    }
}

impl Default for FakeCapture {
    fn default() -> Self {
        Self::new()
    }
}

impl Capture for FakeCapture {
    fn displays(&self) -> Vec<DisplayInfo> {
        vec![self.display.clone()]
    }
    fn display_bounds(&self, display: u32) -> Option<[f64; 4]> {
        (display == self.display.id).then_some([
            self.display.origin[0],
            self.display.origin[1],
            self.display.width_pt,
            self.display.height_pt,
        ])
    }
    fn windows(&self) -> Vec<WindowInfo> {
        self.windows.clone()
    }
    fn grab(&mut self, _display: u32, plan: &CapturePlan) -> Result<Frame, String> {
        if let Some(e) = self.broken.borrow().clone() {
            return Err(e);
        }
        *self.grabs.borrow_mut() += 1;
        self.plans.borrow_mut().push(plan.clone());
        // The fixture stands in for whatever the plan allows; Private-mode
        // frames report the owner the test set, else the app asked for.
        let owner = plan.keep.as_ref().and(self.owner.or(plan.of));
        Ok(Frame {
            jpeg: FIXTURE_JPEG.to_vec(),
            width: FIXTURE_SIZE[0],
            height: FIXTURE_SIZE[1],
            owner,
        })
    }
    fn blank(&mut self, _width: u32, _height: u32) -> Option<Vec<u8>> {
        Some(FIXTURE_JPEG.to_vec())
    }
}

#[derive(Default)]
pub struct FakeAccessibility {
    pub tree: Rc<RefCell<Vec<AxNode>>>,
    pub acted: Rc<RefCell<Vec<(String, AxAction)>>>,
    pub reads: Rc<RefCell<Vec<TargetBinding>>>,
    pub seen: Rc<RefCell<FakeSight>>,
}

/// What the fake accessibility reports besides the tree.
pub struct FakeSight {
    pub focus: Result<Option<Focus>, String>,
    pub secure: Vec<[f64; 4]>,
    pub selection: Option<String>,
    pub document: Option<String>,
    /// The next `act` fails with this.
    pub refuse: Option<String>,
}

impl Default for FakeSight {
    fn default() -> Self {
        FakeSight {
            focus: Ok(None),
            secure: Vec::new(),
            selection: None,
            document: None,
            refuse: None,
        }
    }
}

impl Accessibility for FakeAccessibility {
    fn tree(&mut self, target: TargetBinding, _region: [f64; 4], _frame: [u32; 2]) -> Result<Vec<AxNode>, String> {
        self.reads.borrow_mut().push(target);
        Ok(self.tree.borrow().clone())
    }
    fn focus(&mut self) -> Result<Option<Focus>, String> {
        self.seen.borrow().focus.clone()
    }
    fn secure_rects(&mut self, _target: TargetBinding) -> Vec<[f64; 4]> {
        self.seen.borrow().secure.clone()
    }
    fn selected_text(&mut self, _target: TargetBinding, max: usize) -> Option<String> {
        self.seen
            .borrow()
            .selection
            .as_ref()
            .map(|t| t.chars().take(max).collect())
    }
    fn document_text(&mut self, _target: TargetBinding, max: usize) -> Option<String> {
        self.seen
            .borrow()
            .document
            .as_ref()
            .map(|t| t.chars().take(max).collect())
    }
    fn act(&mut self, _target: TargetBinding, element: &AxElement, action: &AxAction) -> Result<&'static str, String> {
        if let Some(why) = self.seen.borrow_mut().refuse.take() {
            return Err(why);
        }
        let name = element.title.clone().or(element.label.clone()).unwrap_or_default();
        self.acted.borrow_mut().push((name, action.clone()));
        Ok(match action {
            AxAction::Press => "ax-press",
            AxAction::Focus => "ax-focus",
            AxAction::Insert(_) => "ax-insert",
        })
    }
}

/// Records what would be posted and what the agent would hold. `fail_after`
/// makes the next post stop after that many events, like a SendInput call
/// that Windows cuts short; the fake then releases, as a real backend must.
#[derive(Default)]
pub struct FakeInput {
    pub posted: Rc<RefCell<Vec<(Mode, PlannedEvent)>>>,
    pub held: Rc<RefCell<Held>>,
    /// Every release, with what it let go of.
    pub released: Rc<RefCell<Vec<Vec<String>>>>,
    pub fail_after: Rc<RefCell<Option<usize>>>,
}

impl Input for FakeInput {
    fn name(&self) -> &'static str {
        "fake"
    }
    fn post(
        &mut self,
        events: &[PlannedEvent],
        mode: Mode,
        target: Option<TargetBinding>,
    ) -> Result<&'static str, String> {
        assert!(
            !mode.posts_nothing(),
            "dry-run and guide must never reach an input backend"
        );
        let cut = self.fail_after.borrow_mut().take();
        for e in events.iter().take(cut.unwrap_or(usize::MAX)) {
            self.posted.borrow_mut().push((mode, e.clone()));
            self.held.borrow_mut().apply(e);
        }
        if cut.is_some_and(|n| n < events.len()) {
            self.release_all()?;
            return Err("input: blocked part way (fake)".into());
        }
        Ok(if mode == Mode::Background && target.is_some() {
            "pid-events"
        } else {
            "hid-events"
        })
    }
    fn held(&self) -> Vec<String> {
        self.held.borrow().names()
    }
    fn release_all(&mut self) -> Result<Vec<String>, String> {
        let ups = self.held.borrow().release_events();
        self.release_with(ups)
    }
    fn let_go(&mut self) -> Result<Vec<String>, String> {
        let ups = self.held.borrow().let_go_events();
        self.release_with(ups)
    }
}

impl FakeInput {
    fn release_with(&mut self, ups: Vec<PlannedEvent>) -> Result<Vec<String>, String> {
        let names = self.held.borrow().names();
        let mode = self.posted.borrow().last().map(|(m, _)| *m).unwrap_or(Mode::Drive);
        self.posted.borrow_mut().extend(ups.into_iter().map(|e| (mode, e)));
        self.held.borrow_mut().clear();
        self.released.borrow_mut().push(names.clone());
        Ok(names)
    }
}

#[derive(Default, Clone)]
pub struct FakeProbe {
    pub alive: Rc<RefCell<HashMap<u32, u64>>>,
}

impl ProcessProbe for FakeProbe {
    fn start_time(&self, pid: u32) -> Option<u64> {
        self.alive.borrow().get(&pid).copied()
    }
}

/// Scripted open apps, topmost first.
#[derive(Default, Clone)]
pub struct FakeDesktop {
    pub apps: Rc<RefCell<Vec<AppRef>>>,
    /// The app under every point; None: the topmost.
    pub under: Rc<RefCell<Option<AppRef>>>,
    pub pointer: Rc<RefCell<[f64; 2]>>,
    pub copied: Rc<RefCell<Vec<Vec<u8>>>>,
    pub rect: Rc<RefCell<Option<[f64; 4]>>>,
    pub activated: Rc<RefCell<Vec<TargetBinding>>>,
}

impl Desktop for FakeDesktop {
    fn apps(&mut self) -> Vec<AppRef> {
        self.apps.borrow().clone()
    }
    fn has_keyboard(&mut self, target: TargetBinding) -> bool {
        self.apps.borrow().first().is_some_and(|a| a.binding == target)
    }
    fn at(&mut self, _x: f64, _y: f64) -> Option<AppRef> {
        self.under
            .borrow()
            .clone()
            .or_else(|| self.apps.borrow().first().cloned())
    }
    fn activate(&mut self, target: TargetBinding) -> Result<(), String> {
        self.activated.borrow_mut().push(target);
        Ok(())
    }
    fn window_rect(&mut self, _target: TargetBinding) -> Option<[f64; 4]> {
        *self.rect.borrow()
    }
    fn pointer(&mut self) -> Point {
        let [x, y] = *self.pointer.borrow();
        Point { x, y }
    }
    fn copy_image(&mut self, png: &[u8]) -> Result<(), String> {
        self.copied.borrow_mut().push(png.to_vec());
        Ok(())
    }
}

/// Opens the names it knows, after `takes`.
#[derive(Default, Clone)]
pub struct FakeLauncher {
    pub knows: Arc<Mutex<HashMap<String, Opened>>>,
    pub takes: Duration,
    pub opened: Arc<Mutex<Vec<(String, Show)>>>,
}

impl Launcher for FakeLauncher {
    fn find(&mut self, name: &str) -> Result<OpenKind, String> {
        let known = self.knows.lock().unwrap().get(name).map(|o| o.kind);
        known.ok_or_else(|| format!("open_not_found: No app or folder named \"{name}\""))
    }
    fn open(&mut self, name: &str, show: Show) -> Result<Opened, String> {
        self.find(name)?;
        std::thread::sleep(self.takes);
        self.opened.lock().unwrap().push((name.into(), show));
        Ok(self.knows.lock().unwrap()[name].clone())
    }
}

/// What a [`FakeSystem`] was asked to do, and for which app.
pub type Ran = Rc<RefCell<Vec<(SystemAction, Option<TargetBinding>)>>>;

#[derive(Default, Clone)]
pub struct FakeSystem {
    pub ran: Ran,
}

impl System for FakeSystem {
    fn run(&mut self, action: &SystemAction, target: Option<TargetBinding>) -> Result<Option<String>, String> {
        self.ran.borrow_mut().push((action.clone(), target));
        Ok(Some("Done".into()))
    }
}

/// Everything an app client adds, with the handles to script and inspect it.
pub struct FakeApp {
    pub desktop: FakeDesktop,
    pub launcher: FakeLauncher,
    pub system: FakeSystem,
}

/// An app as the fake desktop lists it; pid and start time from `n`.
pub fn app(name: &str, n: u32) -> AppRef {
    AppRef {
        binding: TargetBinding {
            pid: n,
            start_time: n as u64 * 10,
        },
        name: name.into(),
        exe: name.to_lowercase(),
        title: format!("{name} window"),
    }
}

/// Fake backends for an app client: `apps` are open, topmost first, each with
/// one window, and all alive.
pub fn app_backends(apps: &[AppRef]) -> (Backends, FakeHandles, FakeApp) {
    let (mut b, h) = backends(None);
    let mut capture = FakeCapture::new();
    capture.grabs = h.grabs.clone();
    capture.plans = h.plans.clone();
    capture.broken = h.broken.clone();
    for a in apps {
        capture.windows.push(WindowInfo {
            owner: a.binding,
            rect: [100.0, 100.0, 800.0, 500.0],
            on_screen: true,
        });
        h.alive.borrow_mut().insert(a.binding.pid, a.binding.start_time);
    }
    b.capture = Box::new(capture);
    let x = FakeApp {
        desktop: FakeDesktop::default(),
        launcher: FakeLauncher::default(),
        system: FakeSystem::default(),
    };
    x.desktop.apps.borrow_mut().extend(apps.iter().cloned());
    let launcher = x.launcher.clone();
    b.extras = Extras {
        launcher: Some(Opener::new(move || Ok(Box::new(launcher)))),
        system: Some(Box::new(x.system.clone())),
        desktop: Some(Box::new(x.desktop.clone())),
    };
    (b, h, x)
}

/// Handles to inspect the fakes after they are boxed into `Backends`.
pub struct FakeHandles {
    pub grabs: Rc<RefCell<u32>>,
    pub plans: Rc<RefCell<Vec<CapturePlan>>>,
    pub broken: Rc<RefCell<Option<String>>>,
    pub seen: Rc<RefCell<FakeSight>>,
    pub tree: Rc<RefCell<Vec<AxNode>>>,
    pub acted: Rc<RefCell<Vec<(String, AxAction)>>>,
    pub ax_reads: Rc<RefCell<Vec<TargetBinding>>>,
    pub posted: Rc<RefCell<Vec<(Mode, PlannedEvent)>>>,
    pub held: Rc<RefCell<Held>>,
    pub released: Rc<RefCell<Vec<Vec<String>>>>,
    pub fail_after: Rc<RefCell<Option<usize>>>,
    pub alive: Rc<RefCell<HashMap<u32, u64>>>,
}

/// Fake backends. `target` makes the fake capture report frames from that
/// app instance and lists one window for it; it is also alive in the probe.
pub fn backends(target: Option<TargetBinding>) -> (Backends, FakeHandles) {
    let mut capture = FakeCapture::new();
    let probe = FakeProbe::default();
    if let Some(t) = target {
        capture.owner = Some(t);
        capture.windows.push(WindowInfo {
            owner: t,
            rect: [100.0, 100.0, 800.0, 500.0],
            on_screen: true,
        });
        probe.alive.borrow_mut().insert(t.pid, t.start_time);
    }
    let ax = FakeAccessibility::default();
    let input = FakeInput::default();
    let handles = FakeHandles {
        grabs: capture.grabs.clone(),
        plans: capture.plans.clone(),
        broken: capture.broken.clone(),
        seen: ax.seen.clone(),
        tree: ax.tree.clone(),
        acted: ax.acted.clone(),
        ax_reads: ax.reads.clone(),
        posted: input.posted.clone(),
        held: input.held.clone(),
        released: input.released.clone(),
        fail_after: input.fail_after.clone(),
        alive: probe.alive.clone(),
    };
    (
        Backends {
            capture: Box::new(capture),
            ax: Box::new(ax),
            input: Box::new(input),
            probe: Box::new(probe),
            extras: Default::default(),
        },
        handles,
    )
}
