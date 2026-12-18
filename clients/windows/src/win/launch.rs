//! `open "NAME"`: apps, folders and links (`backend::Launcher`). What a name
//! means is decided in [`crate::links`] and [`crate::apps`], which window an
//! app's is and whose keyboard it is in [`crate::opening`]; this reads the
//! Start menu, asks Windows to start things and watches what comes of it.
//!
//! Only entries of the Start menu, a few programs of Windows and the pages of
//! its Settings ([`crate::settings`]) are started, by their own id, path or
//! address. A name never becomes a command line. Of files only the newest
//! download or screenshot is opened, when it is of a kind that cannot run.
//!
//! In Background mode the user goes on working: the new window goes behind the
//! one they are in, and an app that takes the keyboard gives it back at once,
//! unless the user went to it.

use std::collections::{HashMap, HashSet};
use std::ffi::c_void;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use freefall_client_core::backend::{Launcher, OpenKind, Opened, Show};
use freefall_client_core::privacy::TargetBinding;
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::Storage::EnhancedStorage::{PKEY_Link_Arguments, PKEY_Link_TargetParsingPath};
use windows::Win32::System::Com::{
    CLSCTX_ALL, CLSCTX_LOCAL_SERVER, COINIT_APARTMENTTHREADED, COINIT_MULTITHREADED, CoAllowSetForegroundWindow,
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, IDispatch,
};
use windows::Win32::System::SystemInformation::GetSystemTimeAsFileTime;
use windows::Win32::System::Threading::GetProcessId;
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, VK_LBUTTON, VK_LWIN, VK_MBUTTON, VK_MENU, VK_RBUTTON, VK_RWIN, VK_XBUTTON1, VK_XBUTTON2,
};
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::{
    AO_NOERRORUI, ASSOCF, ASSOCF_IS_PROTOCOL, ASSOCF_NONE, ASSOCSTR, ASSOCSTR_APPID, ASSOCSTR_EXECUTABLE,
    ApplicationActivationManager, AssocQueryStringW, BHID_EnumItems, FOLDERID_AppsFolder, FOLDERID_ComputerFolder,
    FOLDERID_Desktop, FOLDERID_Documents, FOLDERID_Downloads, FOLDERID_Music, FOLDERID_Pictures, FOLDERID_Profile,
    FOLDERID_RecycleBinFolder, FOLDERID_Screenshots, FOLDERID_Videos, IApplicationActivationManager, IEnumShellItems,
    IShellItem, IShellItem2, IShellItemArray, IShellWindows, IWebBrowser2, KF_FLAG_DEFAULT, KF_FLAG_DONT_VERIFY,
    PathCreateFromUrlW, SEE_MASK_FLAG_NO_UI, SEE_MASK_IDLIST, SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS,
    SHCreateItemFromParsingName, SHCreateShellItemArrayFromShellItem, SHELLEXECUTEINFOW, SHGetKnownFolderIDList,
    SHGetKnownFolderItem, SHGetNameFromIDList, SHParseDisplayName, SIGDN, SIGDN_FILESYSPATH, SIGDN_NORMALDISPLAY,
    SIGDN_PARENTRELATIVEPARSING, ShellExecuteExW, ShellWindows,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetForegroundWindow, IsIconic, IsWindowVisible, SHOW_WINDOW_CMD, SW_SHOWNOACTIVATE, SW_SHOWNORMAL,
    SWP_ASYNCWINDOWPOS, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SetWindowPos, ShowWindowAsync,
};
use windows::core::{BOOL, GUID, HSTRING, Interface, PCWSTR, PWSTR, w};

use super::{desktop, monitor, probe};
use crate::apps::{self, App, Files, Folder, Index, Start};
use crate::links::{self, Link};
use crate::opening::{self, Facts, Guard, Look, Pick, Started, Sure};
use crate::settings::{self, Asked, Page};
use crate::winlist::{self, RawWindow};

/// How long `open` waits for the window: a first start from a hard disk.
const WINDOW_WAIT: Duration = Duration::from_secs(10);
/// How long the first `open` waits for the Start menu to be read.
const MENU_WAIT: Duration = Duration::from_secs(8);
/// The Start menu is read again behind the scenes when the list is this old.
const MENU_OLD: Duration = Duration::from_secs(300);
/// A name that is not in a list younger than this is not there.
const MENU_FRESH: Duration = Duration::from_secs(5);
/// A program may still take the front a moment after its window is there.
const KEEP_WATCH: Duration = Duration::from_secs(3);
/// Between two looks at whose keyboard it is, and at all windows.
const TICK: Duration = Duration::from_millis(15);
const LOOK_EVERY: f64 = 0.06;
/// A link in a browser that is open already shows no new window: after this
/// the tab is there.
const TAB_WAIT: f64 = 1.2;

/// Counts openings and switches of the front window. One that is under way
/// stops looking after the keyboard when the next one begins.
static TURN: AtomicU64 = AtomicU64::new(0);

/// Something else decides what is in front from now on.
pub(super) fn new_turn() -> u64 {
    TURN.fetch_add(1, Ordering::SeqCst) + 1
}

pub struct WinLauncher {
    /// Freefall's own processes: the engine and the app.
    own: Vec<u32>,
    menu: Arc<Menu>,
}

/// What a name turned out to be.
enum Wanted {
    App(App),
    /// A page of Settings.
    Page(&'static Page),
    Folder(Place),
    /// Words to look for in the user's folders.
    Search(String),
    /// Full path of a file that only shows something.
    File(String),
    Link {
        url: String,
        draft: bool,
    },
}

#[derive(Debug, Clone)]
enum Place {
    Known(Folder),
    Path(String),
}

impl WinLauncher {
    /// `own`: the process ids of Freefall itself. Starts reading the Start
    /// menu in the background. Call it on the thread that will use it.
    pub fn new(own: Vec<u32>) -> Result<WinLauncher, String> {
        // SAFETY: COM for this thread, for as long as it lives. An error means
        // that it is initialized in the other way, which is fine too.
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        let menu = Arc::new(Menu::default());
        menu.read();
        Ok(WinLauncher { own, menu })
    }

    /// How many apps can be opened and how long reading them took, once they
    /// are read (the diagnostic report).
    pub fn listed(&self) -> Option<(usize, Duration)> {
        let state = self.menu.lock();
        state.list.as_ref().map(|l| (l.index.len(), l.took))
    }

    fn wanted(&self, name: &str) -> Result<Wanted, String> {
        match links::parse(name)? {
            Some(Link::Draft(url)) => return Ok(Wanted::Link { url, draft: true }),
            Some(Link::Web { url, bare }) => {
                // An installed app can be called like a site: Paint.NET.
                let app = self.menu.now().filter(|_| bare).and_then(|i| i.exactly(name).cloned());
                return Ok(app.map_or(Wanted::Link { url, draft: false }, Wanted::App));
            }
            None => {}
        }
        if let Some(path) = apps::folder_path(name, &home()) {
            return existing_folder(path?).map(|p| Wanted::Folder(Place::Path(p)));
        }
        if let Some(folder) = apps::known_folder(name) {
            return Ok(Wanted::Folder(Place::Known(folder)));
        }
        match apps::files(name) {
            Some(Files::Called(what)) => return Ok(Wanted::Search(what.into())),
            Some(Files::LastDownload) => return newest_file(&FOLDERID_Downloads, "download").map(Wanted::File),
            Some(Files::LastScreenshot) => return newest_file(&FOLDERID_Screenshots, "screenshot").map(Wanted::File),
            None => {}
        }
        let page = settings::find(name, probe::windows_build());
        if let Some(Asked::Settings(page)) = page {
            let app = self.menu.now().and_then(|i| i.exactly(name).cloned());
            return Ok(app.map_or(Wanted::Page(page), Wanted::App));
        }
        let (index, age) = self.menu.get()?;
        if let Some(Asked::Title(page)) = page
            && index.exactly(name).is_none()
        {
            return Ok(Wanted::Page(page));
        }
        if let Ok(app) = index.find(name) {
            return Ok(Wanted::App(app.clone()));
        }
        if age > MENU_FRESH {
            self.menu.read_again(); // it may have been installed since
        }
        match self.menu.now().unwrap_or(index).find(name) {
            Ok(app) => Ok(Wanted::App(app.clone())),
            Err(near) => Err(apps::not_found(name, &near)),
        }
    }

    pub(super) fn open_app(&self, app: App, show: Show) -> Result<Opened, String> {
        let name = app.name.clone();
        let mut watch = Watch::new(app.clone(), &self.own, show);
        let window = match watch.open_already() {
            Some(open) => watch.take_up(open),
            None => {
                let starting = aside(move || start(&app, command(show)));
                watch.wait(starting, None)?
            }
        };
        Ok(Opened {
            kind: OpenKind::App,
            app: Some(name),
            target: watch.finish(window)?,
        })
    }

    /// Settings has one window: when it is open, it changes its page.
    fn open_page(&self, page: &'static Page, show: Show) -> Result<Opened, String> {
        let app = App::settings();
        let name = app.name.clone();
        let mut watch = Watch::new(app, &self.own, show);
        let open = watch.open_already();
        let starting = aside(move || start_page(page, command(show)));
        let window = watch.wait(starting, open)?;
        if let Some(h) = window
            && watch.minimized(h)
        {
            watch.take_up(h);
        }
        Ok(Opened {
            kind: OpenKind::App,
            app: Some(name),
            target: watch.finish(window)?,
        })
    }

    fn open_folder(&self, place: Place, show: Show) -> Result<Opened, String> {
        // A folder window is Explorer's, whatever it shows.
        let explorer = App {
            name: match &place {
                Place::Known(folder) => format!("the {} folder", folder.name()),
                Place::Path(_) => "that folder".into(),
            },
            start: Start::Id(String::new()),
            program: None,
            arguments: false,
            place: true,
            also: Vec::new(),
        };
        let name = explorer.name.clone();
        let shown = || {
            let place = place.clone();
            let found = aside(move || folder_window(&place)).recv_timeout(Duration::from_millis(1500));
            found.ok().flatten()
        };
        let mut watch = Watch::new(explorer, &self.own, show);
        let window = match shown() {
            Some(open) => watch.take_up(open),
            None => {
                let place = place.clone();
                let starting = aside(move || open_place(&place, &name, command(show)));
                // None: Explorer may have used a window that was there.
                watch.wait(starting, None)?.or_else(shown)
            }
        };
        Ok(Opened {
            kind: OpenKind::Folder,
            app: None,
            target: watch.finish(window)?,
        })
    }

    /// A window of Explorer with what it finds.
    fn open_search(&self, what: &str, show: Show) -> Result<Opened, String> {
        let address = apps::search_address(what, &home());
        let mut watch = Watch::new(App::explorer(), &self.own, show);
        let starting = aside(move || execute("the search", What::Address(&address), command(show)).map(|_| None));
        let window = watch.wait(starting, None)?;
        Ok(Opened {
            kind: OpenKind::Folder,
            app: None,
            target: watch.finish(window)?,
        })
    }

    /// The file in the app the user has for it.
    fn open_file(&self, path: String, show: Show) -> Result<Opened, String> {
        let file = Path::new(&path).file_name().unwrap_or_default();
        let name = file.to_string_lossy().into_owned();
        let ending = format!(
            ".{}",
            Path::new(&path).extension().unwrap_or_default().to_string_lossy()
        );
        let (program, id) = opener_of(&ending, ASSOCF_NONE);
        let viewer = App {
            name: name.clone(),
            start: Start::Id(id.unwrap_or_default()),
            program,
            arguments: false,
            place: false,
            also: Vec::new(),
        };
        let mut watch = Watch::new(viewer, &self.own, show);
        // It may come up in a window that is open already.
        let open = watch.open_already();
        let called = name.clone();
        let starting = aside(move || execute(&called, What::File(&path), command(show)));
        let window = watch.wait(starting, open)?;
        Ok(Opened {
            kind: OpenKind::App,
            app: Some(name),
            target: watch.finish(window)?,
        })
    }

    fn open_link(&self, url: String, draft: bool, show: Show) -> Result<Opened, String> {
        let scheme = url.split(':').next().unwrap_or("https").to_lowercase();
        let (program, id) = handler(&scheme);
        if program.is_none() && id.is_none() {
            let what = if draft { "mail app" } else { "browser" };
            return Err(format!(
                "open_failed: No {what} is set up on this PC. Choose one in Settings, under Apps, Default apps"
            ));
        }
        let browser = App {
            name: browser_name(draft).into(),
            start: Start::Id(id.unwrap_or_default()),
            program,
            arguments: false,
            place: false,
            also: Vec::new(),
        };
        let mut watch = Watch::new(browser, &self.own, show);
        // A draft always has a window of its own; a link may go to a new tab.
        let open = watch.open_already().filter(|_| !draft);
        let name = browser_name(draft);
        let starting = aside(move || execute(name, What::Address(&url), command(show)));
        let window = watch.wait(starting, open)?;
        Ok(Opened {
            kind: if draft { OpenKind::Draft } else { OpenKind::Url },
            app: None,
            target: watch.finish(window)?,
        })
    }
}

impl Launcher for WinLauncher {
    fn find(&mut self, name: &str) -> Result<OpenKind, String> {
        Ok(match self.wanted(name)? {
            Wanted::App(_) | Wanted::Page(_) | Wanted::File(_) => OpenKind::App,
            Wanted::Folder(_) | Wanted::Search(_) => OpenKind::Folder,
            Wanted::Link { draft: true, .. } => OpenKind::Draft,
            Wanted::Link { .. } => OpenKind::Url,
        })
    }

    fn open(&mut self, name: &str, show: Show) -> Result<Opened, String> {
        match self.wanted(name)? {
            Wanted::App(app) => self.open_app(app, show),
            Wanted::Page(page) => self.open_page(page, show),
            Wanted::Folder(place) => self.open_folder(place, show),
            Wanted::Search(what) => self.open_search(&what, show),
            Wanted::File(path) => self.open_file(path, show),
            Wanted::Link { url, draft } => self.open_link(url, draft, show),
        }
    }
}

fn browser_name(draft: bool) -> &'static str {
    if draft { "your mail app" } else { "your browser" }
}

fn command(show: Show) -> SHOW_WINDOW_CMD {
    match show {
        Show::Behind => SW_SHOWNOACTIVATE,
        Show::Front | Show::Must => SW_SHOWNORMAL,
    }
}

fn home() -> String {
    std::env::var("USERPROFILE").unwrap_or_else(|_| r"C:\Users\Public".into())
}

/// `path`, when it is a folder that is there. A drive that is gone can take
/// half a minute to say so.
fn existing_folder(path: String) -> Result<String, String> {
    let asked = path.clone();
    match aside(move || std::fs::metadata(&asked).map(|m| m.is_dir())).recv_timeout(Duration::from_secs(5)) {
        Ok(Ok(true)) => Ok(path),
        Ok(Ok(false)) => Err("open_not_found: That is a file, not a folder. Open an app, then the file in it".into()),
        Ok(Err(_)) => Err("open_not_found: There is no such folder on this PC".into()),
        Err(_) => Err("open_timeout: That drive does not answer".into()),
    }
}

/// The newest file in a folder, when it is one that only shows something.
fn newest_file(folder: &'static GUID, what: &str) -> Result<String, String> {
    let look = move || -> Option<(String, Option<(String, bool)>)> {
        // SAFETY: the list and the name are owned and freed by Item and text.
        let path = unsafe {
            let item = SHGetKnownFolderIDList(folder, KF_FLAG_DEFAULT.0 as u32, None)
                .map(Item)
                .ok()?;
            text(SHGetNameFromIDList(item.0, SIGDN_FILESYSPATH))?
        };
        let files = std::fs::read_dir(&path).ok()?.flatten().filter_map(|f| {
            let about = f.metadata().ok().filter(|m| m.is_file())?;
            // A download can keep the date it had on its server.
            let at = about.modified().ok().max(about.created().ok())?;
            Some((f.file_name().into_string().ok()?, at))
        });
        Some((path, apps::newest(files)))
    };
    match aside(look).recv_timeout(Duration::from_secs(5)) {
        Ok(Some((path, Some((file, true))))) => Ok(format!("{}\\{file}", path.trim_end_matches('\\'))),
        Ok(Some((_, Some((file, false))))) => Err(format!(
            "open_refused: The last {what} is “{file}”. Freefall opens no programs, archives or web files from there: open it yourself if you trust it"
        )),
        Ok(_) => Err(format!("open_not_found: There is no {what} yet")),
        Err(_) => Err("open_timeout: That drive does not answer".into()),
    }
}

/// Run a shell call on a thread of its own, with the kind of COM the shell
/// wants: it may wait for a permission prompt, a slow disk or Explorer far
/// longer than `open` does. Nobody waits for a thread that never comes back.
fn aside<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> Receiver<T> {
    let (tx, rx) = channel();
    // Without a thread the sender is dropped and the receiver says so.
    let _ = std::thread::Builder::new()
        .name("freefall-shell".into())
        .spawn(move || {
            // SAFETY: initialized and ended on this thread, after every COM object
            // of `f` was released.
            let com = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
            let _ = tx.send(f());
            if com.is_ok() {
                // SAFETY: pairs with the call above.
                unsafe { CoUninitialize() };
            }
        });
    rx
}

// ---- the Start menu ----

/// The list of apps, read in the background: about a second on a hard disk.
#[derive(Default)]
struct Menu {
    state: Mutex<Reading>,
    changed: Condvar,
}

#[derive(Default)]
struct Reading {
    list: Option<List>,
    /// A reading is under way since.
    since: Option<Instant>,
    /// Readings that ended, also without a list.
    ended: u64,
}

struct List {
    index: Arc<Index>,
    at: Instant,
    took: Duration,
}

impl Menu {
    fn lock(&self) -> MutexGuard<'_, Reading> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Read it now, unless a reading is under way. One that hangs in some
    /// program's shell extension is given up after a minute.
    fn read(self: &Arc<Self>) {
        let start = Instant::now();
        {
            let mut state = self.lock();
            if state.since.is_some_and(|t| t.elapsed() < Duration::from_secs(60)) {
                return;
            }
            state.since = Some(start);
        }
        let menu = Arc::clone(self);
        // The answer goes into the list, so the receiver is not needed.
        drop(aside(move || {
            let apps = read_start_menu();
            let mut state = menu.lock();
            if let Ok(apps) = apps {
                state.list = Some(List {
                    index: Arc::new(Index::new(apps)),
                    at: Instant::now(),
                    took: start.elapsed(),
                });
            }
            state.since = None;
            state.ended += 1;
            menu.changed.notify_all();
        }));
    }

    /// The list as it is, without waiting.
    fn now(&self) -> Option<Arc<Index>> {
        self.lock().list.as_ref().map(|l| Arc::clone(&l.index))
    }

    /// The list and its age. Waits for the first reading; an old list is used
    /// as it is and read again for the next time.
    fn get(self: &Arc<Self>) -> Result<(Arc<Index>, Duration), String> {
        let have = || {
            self.lock()
                .list
                .as_ref()
                .map(|l| (Arc::clone(&l.index), l.at.elapsed()))
        };
        match have() {
            Some((_, age)) if age > MENU_OLD => self.read(),
            Some(_) => {}
            None => self.read_again(),
        }
        have().ok_or_else(|| "open_timeout: Windows did not list its apps in time. Try again".into())
    }

    /// Read it and wait for the end, or for the one under way.
    fn read_again(self: &Arc<Self>) {
        let before = self.lock().ended;
        self.read();
        let _ = self
            .changed
            .wait_timeout_while(self.lock(), MENU_WAIT, |r| r.ended == before);
    }
}

/// A string the shell allocated, freed here.
unsafe fn text(s: windows::core::Result<PWSTR>) -> Option<String> {
    let s = s.ok()?;
    // SAFETY: a zero-terminated string the caller got from the shell; it is
    // copied before it is freed, once.
    unsafe {
        let text = s.to_string().ok();
        CoTaskMemFree(Some(s.0 as *const c_void));
        text
    }
}

/// Every app the Start menu can show, Store apps included.
pub(super) fn read_start_menu() -> windows::core::Result<Vec<App>> {
    let mut apps = Vec::new();
    // SAFETY: COM is initialized on this thread (aside); each string is freed by `text`.
    unsafe {
        let folder: IShellItem = SHGetKnownFolderItem(&FOLDERID_AppsFolder, KF_FLAG_DONT_VERIFY, None)?;
        let items: IEnumShellItems = folder.BindToHandler(None, &BHID_EnumItems)?;
        loop {
            let mut batch: [Option<IShellItem>; 32] = Default::default();
            let mut got = 0u32;
            let more = items.Next(&mut batch, Some(&mut got));
            for item in batch.iter().flatten() {
                let (Some(name), Some(id)) = (
                    text(item.GetDisplayName(SIGDN_NORMALDISPLAY)),
                    text(item.GetDisplayName(SIGDN_PARENTRELATIVEPARSING)),
                ) else {
                    continue;
                };
                let link = item.cast::<IShellItem2>().ok();
                let value = |key| link.as_ref().and_then(|i| text(i.GetString(key)));
                let target = value(&PKEY_Link_TargetParsingPath);
                let arguments = value(&PKEY_Link_Arguments).unwrap_or_default();
                apps.extend(App::from_entry(&name, &id, target.as_deref(), &arguments));
            }
            if got == 0 || more.is_err() {
                break;
            }
        }
    }
    let windows = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
    apps::add_windows_parts(&mut apps, &windows, &|file| Path::new(file).is_file());
    let (program, id) = handler("https");
    apps::name_default_browser(&mut apps, program.as_deref(), id.as_deref());
    Ok(apps)
}

/// The program, and for a Store app the app id, that opens a kind of link.
pub(super) fn handler(scheme: &str) -> (Option<String>, Option<String>) {
    opener_of(scheme, ASSOCF_IS_PROTOCOL)
}

/// The same for what `kind` names: a kind of link, or the ending of a file.
fn opener_of(kind: &str, how: ASSOCF) -> (Option<String>, Option<String>) {
    let ask = |what: ASSOCSTR| {
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        // SAFETY: buf holds len u16s; len becomes the length with the final zero.
        let r = unsafe {
            AssocQueryStringW(
                how,
                what,
                &HSTRING::from(kind),
                w!("open"),
                Some(PWSTR(buf.as_mut_ptr())),
                &mut len,
            )
        };
        let text = String::from_utf16_lossy(&buf[..len.saturating_sub(1).min(1023) as usize]);
        (r.is_ok() && !text.is_empty()).then_some(text)
    };
    // OpenWith.exe only asks which app to use: nothing is set up.
    let own = |p: &String| !["openwith", "launchwinapp"].contains(&apps::exe_name(p).as_str());
    (ask(ASSOCSTR_EXECUTABLE).filter(own), ask(ASSOCSTR_APPID))
}

// ---- starting ----

/// Start an app. The process id, when Windows names it.
fn start(app: &App, show: SHOW_WINDOW_CMD) -> Result<Option<u32>, String> {
    match &app.start {
        Start::File(path) => execute(&app.name, What::File(path), show),
        Start::Id(id) => {
            if id.contains('!')
                && let Ok(pid) = activate_store_app(id, show)
            {
                return Ok(Some(pid));
            }
            let item = parse(&format!("shell:AppsFolder\\{id}")).map_err(|_| opening::why_not(&app.name, 2))?;
            execute(&app.name, What::Item(item), show)
        }
    }
}

fn activate_store_app(id: &str, show: SHOW_WINDOW_CMD) -> windows::core::Result<u32> {
    // SAFETY: COM is initialized on this thread (aside).
    unsafe {
        let manager: IApplicationActivationManager =
            CoCreateInstance(&ApplicationActivationManager, None, CLSCTX_LOCAL_SERVER)?;
        if show == SW_SHOWNORMAL {
            let _ = CoAllowSetForegroundWindow(&manager, None);
        }
        manager.ActivateApplication(&HSTRING::from(id), PCWSTR::null(), AO_NOERRORUI)
    }
}

/// Have Settings show a page. The app is named by its id, so what this user's
/// registry says about the address does not matter.
fn start_page(page: &Page, show: SHOW_WINDOW_CMD) -> Result<Option<u32>, String> {
    // SAFETY: COM is initialized on this thread (aside).
    let shown = || unsafe {
        let item: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(&page.uri), None)?;
        let items: IShellItemArray = SHCreateShellItemArrayFromShellItem(&item)?;
        let manager: IApplicationActivationManager =
            CoCreateInstance(&ApplicationActivationManager, None, CLSCTX_LOCAL_SERVER)?;
        if show == SW_SHOWNORMAL {
            let _ = CoAllowSetForegroundWindow(&manager, None);
        }
        manager.ActivateForProtocol(&HSTRING::from(apps::SETTINGS), &items)
    };
    match shown() {
        Ok(pid) => Ok(Some(pid)),
        Err(e) => Err(opening::why_not("Settings", e.code().0 as u32 & 0xFFFF)),
    }
}

/// A shell item's id list, freed when dropped.
struct Item(*mut ITEMIDLIST);

impl Drop for Item {
    fn drop(&mut self) {
        // SAFETY: allocated by the shell, freed once; null is allowed.
        unsafe { CoTaskMemFree(Some(self.0 as *const c_void)) };
    }
}

fn parse(name: &str) -> windows::core::Result<Item> {
    let mut item = std::ptr::null_mut();
    // SAFETY: valid out pointer; the result is owned by Item.
    unsafe { SHParseDisplayName(&HSTRING::from(name), None, &mut item, 0, None) }?;
    Ok(Item(item))
}

enum What<'a> {
    Item(Item),
    File(&'a str),
    Address(&'a str),
}

/// The default action of one thing. An item or a whole path is exactly one
/// thing; Windows never searches for it and shows no message of its own.
fn execute(name: &str, what: What, show: SHOW_WINDOW_CMD) -> Result<Option<u32>, String> {
    let folder = HSTRING::from(home());
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI | SEE_MASK_NOCLOSEPROCESS,
        lpDirectory: PCWSTR(folder.as_ptr()),
        nShow: show.0,
        ..Default::default()
    };
    let file = match &what {
        What::Item(_) => HSTRING::new(),
        What::File(f) | What::Address(f) => HSTRING::from(*f),
    };
    match &what {
        What::Item(item) => {
            info.fMask |= SEE_MASK_IDLIST;
            info.lpIDList = item.0.cast();
        }
        What::File(_) | What::Address(_) => info.lpFile = PCWSTR(file.as_ptr()),
    }
    // SAFETY: every pointer in `info` lives until the call returns; the
    // process handle is closed once.
    unsafe {
        if let Err(e) = ShellExecuteExW(&mut info) {
            return Err(opening::why_not(name, e.code().0 as u32 & 0xFFFF));
        }
        if info.hProcess.is_invalid() {
            return Ok(None);
        }
        let pid = GetProcessId(info.hProcess);
        let _ = CloseHandle(info.hProcess);
        Ok((pid != 0).then_some(pid))
    }
}

fn open_place(place: &Place, name: &str, show: SHOW_WINDOW_CMD) -> Result<Option<u32>, String> {
    let item = place_item(place).map_err(|_| format!("open_not_found: Windows does not find {name}"))?;
    execute(name, What::Item(item), show).map(|_| None) // its process only passes it on to Explorer
}

fn place_item(place: &Place) -> windows::core::Result<Item> {
    let id: GUID = match place {
        Place::Path(path) => return parse(path),
        Place::Known(folder) => match folder {
            Folder::Home => FOLDERID_Profile,
            Folder::Desktop => FOLDERID_Desktop,
            Folder::Documents => FOLDERID_Documents,
            Folder::Downloads => FOLDERID_Downloads,
            Folder::Pictures => FOLDERID_Pictures,
            Folder::Music => FOLDERID_Music,
            Folder::Videos => FOLDERID_Videos,
            Folder::RecycleBin => FOLDERID_RecycleBinFolder,
            Folder::ThisPc => FOLDERID_ComputerFolder,
        },
    };
    // SAFETY: the list is owned by Item.
    unsafe { SHGetKnownFolderIDList(&id, KF_FLAG_DEFAULT.0 as u32, None) }.map(Item)
}

/// The Explorer window that shows this folder already.
fn folder_window(place: &Place) -> Option<isize> {
    let item = place_item(place).ok()?;
    // SAFETY: COM is initialized on this thread (aside); every object is used
    // and released on it.
    unsafe {
        let name = |kind: SIGDN| text(SHGetNameFromIDList(item.0, kind));
        let (path, shown) = (name(SIGDN_FILESYSPATH), name(SIGDN_NORMALDISPLAY)?);
        let windows: IShellWindows = CoCreateInstance(&ShellWindows, None, CLSCTX_ALL).ok()?;
        for i in 0..windows.Count().ok()? {
            let window = || -> windows::core::Result<(isize, String, String)> {
                let window: IDispatch = windows.Item(&VARIANT::from(i))?;
                let window: IWebBrowser2 = window.cast()?;
                let url = window.LocationURL()?.to_string();
                Ok((window.HWND()?.0, url, window.LocationName()?.to_string()))
            };
            let Ok((hwnd, url, called)) = window() else { continue };
            let same = match &path {
                Some(path) => file_path(&url).is_some_and(|p| same_path(&p, path)),
                None => url.is_empty() && called == shown, // Recycle Bin, This PC
            };
            // In a window with tabs only the one in front gives it its title.
            if same && probe::title(hwnd).contains(called.as_str()) {
                return Some(hwnd);
            }
        }
    }
    None
}

/// The path of a `file:` address, as Explorer reports where a window is.
fn file_path(url: &str) -> Option<String> {
    let mut buf = [0u16; 1024];
    let mut len = buf.len() as u32;
    // SAFETY: buf holds len u16s; len becomes the length.
    unsafe { PathCreateFromUrlW(&HSTRING::from(url), PWSTR(buf.as_mut_ptr()), &mut len, 0) }.ok()?;
    Some(String::from_utf16_lossy(&buf[..len.min(1023) as usize]))
}

fn same_path(a: &str, b: &str) -> bool {
    let plain = |p: &str| p.trim_end_matches('\\').to_lowercase();
    plain(a) == plain(b)
}

// ---- watching ----

/// One opening: what was on the screen before, and what has come since.
struct Watch {
    own: Vec<u32>,
    app: App,
    show: Show,
    turn: u64,
    shell: u32,
    clock: Instant,
    looked: f64,
    started: Started,
    /// Windows that were on the screen before.
    before: HashSet<isize>,
    facts: HashMap<(isize, u32), Facts>,
    pick: Pick,
    /// The window in front when the app was asked for.
    front: isize,
    /// The window the user looks at. A new one goes behind it.
    cover: isize,
    /// A window the app had before and brought to the front, and when.
    raised: Option<(isize, f64)>,
    /// [`Show::Behind`]: the keyboard stays with the user.
    guard: Option<Guard>,
}

impl Watch {
    fn new(app: App, own: &[u32], show: Show) -> Watch {
        let raws = probe::raw_windows();
        let shell = probe::shell_pid();
        // SAFETY: a plain query; null while the focus is moving.
        let front = unsafe { GetForegroundWindow() }.0 as isize;
        let cover = winlist::front_window(&raws, front, shell, own)
            .map(|i| &raws[i])
            .filter(|w| !w.topmost)
            .map_or(0, |w| w.hwnd);
        // The taskbar and Start are not where the user types.
        let typing = raws.iter().any(|w| w.hwnd == front && !w.of_shell(shell));
        // SAFETY: only returns a value.
        let now = unsafe { GetSystemTimeAsFileTime() };
        user_acts(); // forget the click that asked for this
        Watch {
            own: own.to_vec(),
            app,
            show,
            turn: new_turn(),
            shell,
            clock: Instant::now(),
            looked: 0.0,
            started: Started {
                pid: None,
                at: winlist::filetime(now.dwLowDateTime, now.dwHighDateTime),
            },
            before: raws
                .iter()
                .filter(|w| w.visible && !w.cloaked)
                .map(|w| w.hwnd)
                .collect(),
            facts: HashMap::new(),
            pick: Pick::default(),
            front,
            cover,
            raised: None,
            guard: (show == Show::Behind).then(|| Guard::new(if typing { front } else { cover })),
        }
    }

    fn now(&self) -> f64 {
        self.clock.elapsed().as_secs_f64()
    }

    fn mine(&self, w: &RawWindow) -> bool {
        self.own.contains(&w.pid) || self.own.contains(&winlist::owner(w).0)
    }

    fn sure(&mut self, w: &RawWindow) -> Sure {
        let facts = facts_of(&mut self.facts, w);
        opening::sure(&self.app, self.started, w, &probe::title(w.hwnd), facts)
    }

    /// The app's topmost window when it is open, a minimized one last.
    fn open_already(&mut self) -> Option<isize> {
        let mut raws = probe::raw_windows();
        raws.sort_by_key(|w| w.iconic);
        let open = raws.iter().find(|w| {
            w.is_app(self.shell)
                && !self.mine(w)
                && opening::shows(&self.app, w, &probe::title(w.hwnd), facts_of(&mut self.facts, w))
        })?;
        Some(open.hwnd)
    }

    /// Use a window that was there. A minimized one that is to stay behind
    /// comes out of the taskbar without the keyboard; else `finish` shows it.
    fn take_up(&mut self, window: isize) -> Option<isize> {
        let h = probe::hwnd(window);
        if self.show != Show::Behind || !self.minimized(window) {
            self.guard = None; // nothing starts, so nothing takes the keyboard
            return Some(window);
        }
        // SAFETY: a request that does not wait for the program.
        let _ = unsafe { ShowWindowAsync(h, SW_SHOWNOACTIVATE) };
        self.before.remove(&window);
        let end = self.now() + 1.5;
        while self.now() < end && self.look() != Some(window) {
            self.watch_front();
            std::thread::sleep(TICK);
        }
        Some(window)
    }

    fn minimized(&self, window: isize) -> bool {
        // SAFETY: a query.
        unsafe { IsIconic(probe::hwnd(window)) }.as_bool()
    }

    /// Wait for the app's window to show itself. `open`: the browser's window
    /// when it has one, which may take the link as a new tab. None: the app
    /// was started and shows no window yet.
    fn wait(
        &mut self,
        starting: Receiver<Result<Option<u32>, String>>,
        open: Option<isize>,
    ) -> Result<Option<isize>, String> {
        let title = open.map(probe::title);
        let mut started = None;
        while self.clock.elapsed() < WINDOW_WAIT {
            self.watch_front();
            if started.is_none() {
                match starting.try_recv() {
                    Ok(pid) => {
                        self.started.pid = pid?;
                        started = Some(self.now());
                    }
                    Err(TryRecvError::Disconnected) => return Err(opening::why_not(&self.app.name, 8)), // no memory
                    Err(TryRecvError::Empty) if self.now() > 1.0 && permission_asked() => {
                        return Err(format!(
                            "open_failed: Windows asks for your permission to start {}. Answer it on the screen, then \
                             try again",
                            self.app.name
                        ));
                    }
                    Err(TryRecvError::Empty) => {}
                }
            }
            if let Some(window) = self.look() {
                return Ok(Some(window));
            }
            if let Some(at) = started {
                let waited = self.now() - at;
                // The app runs already and answered with a window it had.
                if let Some((window, since)) = self.raised
                    && self.now() - since > 0.5
                {
                    return Ok(Some(window));
                }
                if let Some(open) = open
                    && (waited > TAB_WAIT || (waited > 0.2 && title != Some(probe::title(open))))
                {
                    return Ok(Some(open));
                }
            }
            std::thread::sleep(TICK);
        }
        match started {
            Some(_) => Ok(self.pick.best()),
            None => Err(format!(
                "open_timeout: Windows is still busy starting {}. Wait a moment, then try again",
                self.app.name
            )),
        }
    }

    /// Look at all windows, not more often than needed. The app's new window
    /// once it has shown itself.
    fn look(&mut self) -> Option<isize> {
        let now = self.now();
        if now - self.looked < LOOK_EVERY {
            return None;
        }
        self.looked = now;
        let raws = probe::raw_windows();
        let mut seen = Vec::new();
        for (z, w) in raws.iter().enumerate() {
            let [l, t, r, b] = w.bounds;
            let there = w.visible && !w.cloaked && !w.passive && (w.iconic || (r - l > 1 && b - t > 1));
            if !there || self.before.contains(&w.hwnd) || w.of_shell(self.shell) || self.mine(w) {
                continue;
            }
            let sure = self.sure(w);
            if sure == Sure::No {
                continue;
            }
            if sure >= Sure::Likely {
                self.put_behind(&raws, z);
            }
            let h = probe::hwnd(w.hwnd);
            let (pid, _) = winlist::owner(w);
            let real = w.is_app(self.shell) && w.framed;
            // A Store app's frame comes first, with its logo; the app follows.
            let empty = w.frame_host && pid == w.pid;
            let ready = real && !empty && (w.iconic || (probe::answers(h, 50) && probe::painted(h)));
            seen.push(Look {
                window: w.hwnd,
                pid,
                sure,
                real,
                ready,
            });
        }
        self.pick.step(now, &seen)
    }

    /// A new window opens on top of the others, also when it is not given the
    /// keyboard. One that is to stay behind goes right behind the one the user
    /// looks at. One that always stays on top is left alone.
    fn put_behind(&self, raws: &[RawWindow], z: usize) {
        let Some(guard) = self.guard.as_ref().filter(|g| !g.over()) else {
            return;
        };
        let user = raws
            .iter()
            .find(|w| w.hwnd == guard.user() && w.is_app(self.shell) && !self.mine(w));
        let cover = user.filter(|w| !w.topmost).map_or(self.cover, |w| w.hwnd);
        let below = raws.iter().position(|w| w.hwnd == cover && w.on_screen());
        let w = &raws[z];
        if below.is_some_and(|b| z < b) && !w.topmost && !w.iconic {
            let keep = SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE | SWP_ASYNCWINDOWPOS;
            // SAFETY: a request; the window's own thread carries it out.
            let _ = unsafe { SetWindowPos(probe::hwnd(w.hwnd), Some(probe::hwnd(cover)), 0, 0, 0, 0, keep) };
        }
    }

    /// The user types or clicks elsewhere while the app starts: from here on
    /// its window stays behind theirs.
    fn give_way(&mut self) {
        if self.show != Show::Front || monitor::waits() {
            return;
        }
        // SAFETY: a plain query.
        let h = unsafe { GetForegroundWindow() };
        let w = probe::raw_window(h);
        if h.is_invalid() || w.of_shell(self.shell) || self.mine(&w) || self.sure(&w) >= Sure::Likely {
            return; // they use Freefall or the app that just came up
        }
        self.show = Show::Behind;
        self.cover = if w.topmost { self.cover } else { h.0 as isize };
        self.guard = Some(Guard::new(h.0 as isize));
    }

    /// Look whose window is in front. The keyboard goes back to the user when
    /// an app that is to stay behind took it.
    fn watch_front(&mut self) {
        self.give_way();
        let acts = self.guard.is_some() && user_acts();
        // SAFETY: a plain query.
        let h = unsafe { GetForegroundWindow() };
        let mut front = h.0 as isize;
        let mut sure = Sure::No;
        if front != 0 && front != self.guard.as_ref().map_or(self.front, Guard::user) {
            let w = probe::raw_window(h);
            if w.of_shell(self.shell) {
                front = 0; // the taskbar or Start: the user is on the way to somewhere
            } else if !self.mine(&w) {
                sure = self.sure(&w);
                if sure >= Sure::Likely && self.before.contains(&front) && self.raised.is_none() {
                    self.raised = Some((front, self.now()));
                }
            }
        }
        let now = self.now();
        let Some(back) = self.guard.as_mut().and_then(|g| g.step(now, front, sure, acts)) else {
            return;
        };
        let back = probe::hwnd(back);
        // SAFETY: queries.
        match unsafe { IsWindowVisible(back).as_bool() && !IsIconic(back).as_bool() } {
            true => _ = desktop::to_front(back),
            false => self.guard = None, // the user closed it or put it away
        }
    }

    /// What the opening comes to. [`Show::Must`]: the window is in front now,
    /// or the error says why not. Behind, the keyboard is looked after a little
    /// longer, because some programs take the front when they have loaded.
    fn finish(mut self, window: Option<isize>) -> Result<Option<TargetBinding>, String> {
        let target = match window {
            Some(h) => desktop::binding(&probe::raw_window(probe::hwnd(h)), &probe::start_time),
            None => self.started_process(),
        };
        self.give_way();
        if self.show == Show::Front {
            if let Some(h) = window {
                desktop::to_front(probe::hwnd(h)); // open either way
            }
        } else if self.show == Show::Must {
            let Some(h) = window else {
                return Err(format!(
                    "open_timeout: Windows started {}, but its window is not there yet. Wait a moment, then try again",
                    self.app.name
                ));
            };
            if !desktop::to_front(probe::hwnd(h)) {
                let why = desktop::refused(&self.app.name, target.map_or(0, |t| t.pid));
                return Err(format!("open_failed: {why}"));
            }
        } else if self.guard.is_some() {
            let end = self.clock.elapsed() + KEEP_WATCH;
            let thread = std::thread::Builder::new().name("freefall-keyboard".into());
            let _ = thread.spawn(move || {
                // SAFETY: COM for this thread, until the thread ends.
                let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
                while self.clock.elapsed() < end
                    && TURN.load(Ordering::SeqCst) == self.turn
                    && self.guard.as_ref().is_some_and(|g| !g.over())
                {
                    self.watch_front();
                    self.look();
                    std::thread::sleep(TICK);
                }
            });
        }
        Ok(target)
    }

    /// The process that was started, when it is the app's own and runs: its
    /// window is only late. Keys for it wait rather than go to another app.
    fn started_process(&self) -> Option<TargetBinding> {
        let pid = self.started.pid?;
        let start_time = probe::start_time(pid)?;
        let store = matches!(&self.app.start, Start::Id(id) if id.contains('!'));
        let own = store || probe::image_path(pid).is_some_and(|i| self.app.runs(&i));
        own.then_some(TargetBinding { pid, start_time })
    }
}

/// What is known about a window's process, read once.
fn facts_of<'a>(known: &'a mut HashMap<(isize, u32), Facts>, w: &RawWindow) -> &'a Facts {
    let (pid, _) = winlist::owner(w);
    known.entry((w.hwnd, pid)).or_insert_with(|| Facts {
        pid,
        image: probe::image_path(pid),
        process_id: probe::app_id(pid),
        window_id: probe::window_app_id(probe::hwnd(w.hwnd)),
        parent: probe::parent(pid),
        started: probe::start_time(pid).unwrap_or(0),
    })
}

/// The user clicks or switches windows: a mouse button, Alt or the Windows key
/// is down, or went down since the last look.
fn user_acts() -> bool {
    let keys = [
        VK_LBUTTON,
        VK_RBUTTON,
        VK_MBUTTON,
        VK_XBUTTON1,
        VK_XBUTTON2,
        VK_MENU,
        VK_LWIN,
        VK_RWIN,
    ];
    // SAFETY: plain queries. All are asked, because asking clears "since".
    keys.iter()
        .fold(false, |any, k| any | (unsafe { GetAsyncKeyState(k.0.into()) } != 0))
}

// Two calls whose `windows` feature this crate does not enable.
windows::core::link!("user32.dll" "system" fn OpenInputDesktop(flags: u32, inherit: BOOL, access: u32) -> *mut c_void);
windows::core::link!("user32.dll" "system" fn CloseDesktop(desktop: *mut c_void) -> BOOL);

/// Windows shows its permission prompt, on a desktop no program can reach.
fn permission_asked() -> bool {
    const DESKTOP_READOBJECTS: u32 = 1;
    // SAFETY: the handle is closed right away; null when access is refused.
    unsafe {
        let desktop = OpenInputDesktop(0, BOOL(0), DESKTOP_READOBJECTS);
        if desktop.is_null() {
            return true;
        }
        let _ = CloseDesktop(desktop);
        false
    }
}
