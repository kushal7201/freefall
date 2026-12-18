//! Following an app while it starts: which window is its own, when that
//! window has shown itself, and whose keyboard it is meanwhile. Pure: the
//! windows, the clock and the user's buttons are handed in by `win::launch`.
//!
//! A program seldom opens its window itself. The Start menu's entry may start
//! a stub that starts the real program, hand over to one that runs already, or
//! show a splash screen first, and many programs take the front when they are
//! ready, whatever the user is typing at that moment.

use std::collections::HashMap;

use crate::apps::{App, Start};
use crate::winlist::{FOLDER_CLASSES, RawWindow};

/// What is known about the process and window that may be the app's.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Facts {
    pub pid: u32,
    /// Full path of its program.
    pub image: Option<String>,
    /// The Store app id of its process.
    pub process_id: Option<String>,
    /// The app id its window carries for the taskbar.
    pub window_id: Option<String>,
    /// The process that started it.
    pub parent: Option<u32>,
    /// When its process started (FILETIME).
    pub started: u64,
}

/// `w` shows this app: it has the app's id, or is a window of its program.
/// Used for an app that is open already and for the window of one that starts.
pub fn shows(app: &App, w: &RawWindow, title: &str, facts: &Facts) -> bool {
    let called = || {
        std::iter::once(&app.name)
            .chain(&app.also)
            .any(|n| n.eq_ignore_ascii_case(title))
    };
    let folder = FOLDER_CLASSES.contains(&w.class.as_str());
    if app.is_explorer() {
        return folder;
    }
    if app.place {
        return folder && called();
    }
    if let Start::Id(id) = &app.start {
        let ids = [&facts.window_id, &facts.process_id];
        if ids.into_iter().flatten().any(|i| i.eq_ignore_ascii_case(id)) {
            return true;
        }
    }
    // A web app that a browser installed is a window of the browser's program.
    let web_app = facts.window_id.as_ref().is_some_and(|i| i.contains("_crx_"));
    let its = facts.image.as_ref().is_some_and(|i| app.runs(i));
    its && !web_app && (!app.shares_program() || called())
}

/// How sure it is that a new window belongs to the app just started.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Sure {
    No,
    /// Its process started after the app was asked for.
    Perhaps,
    /// Started by the app's own process, or from the app's folder.
    Likely,
    Yes,
}

/// What starting the app gave: the process, when Windows names one, and when.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Started {
    pub pid: Option<u32>,
    /// FILETIME.
    pub at: u64,
}

pub fn sure(app: &App, started: Started, w: &RawWindow, title: &str, facts: &Facts) -> Sure {
    let folder = app.place && FOLDER_CLASSES.contains(&w.class.as_str());
    if folder || started.pid == Some(facts.pid) || shows(app, w, title, facts) {
        return Sure::Yes;
    }
    let child = started.pid.is_some() && facts.parent == started.pid;
    let home = match (&app.program, &facts.image) {
        (Some(p), Some(i)) => !app.shares_program() && same_home(p, i),
        _ => false,
    };
    match () {
        () if child || home => Sure::Likely,
        () if started.at > 0 && facts.started >= started.at => Sure::Perhaps,
        () => Sure::No,
    }
}

/// Both programs are in the folder of one app: `Discord\Update.exe` and
/// `Discord\app-1.0\Discord.exe`. A folder that many apps share, such as
/// Windows or Program Files, tells nothing.
fn same_home(a: &str, b: &str) -> bool {
    let (a, b) = (a.to_lowercase(), b.to_lowercase());
    let inside = |program: &str, other: &str| {
        let Some((home, _)) = program.rsplit_once('\\') else {
            return false;
        };
        let last = home.rsplit('\\').next().unwrap_or(home);
        let common = home.matches('\\').count() < 2
            || home[2..].starts_with("\\windows")
            || [
                "programs",
                "program files",
                "program files (x86)",
                "common files",
                "windowsapps",
                "downloads",
                "desktop",
            ]
            .contains(&last);
        !common && other.strip_prefix(home).is_some_and(|rest| rest.starts_with('\\'))
    };
    inside(&a, &b) || inside(&b, &a)
}

/// One window at one look.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Look {
    pub window: isize,
    pub pid: u32,
    pub sure: Sure,
    /// An ordinary window. A splash screen has no frame.
    pub real: bool,
    /// Its program answers and has painted it.
    pub ready: bool,
}

/// Picks the window to work in from one look after the other.
#[derive(Debug, Default)]
pub struct Pick {
    first: HashMap<isize, f64>,
    /// The window that is ready, and since when.
    ready: Option<(isize, f64)>,
    last: Option<Look>,
}

/// A window stays ready this long before it counts: some programs show a
/// first window only to replace it, and most paint a second time.
const STEADY: f64 = 0.12;
/// A window that is there but never finishes painting counts after this.
const PATIENCE: f64 = 2.0;
/// Nothing but its start time speaks for a window: wait for a better one.
const DOUBT: f64 = 1.5;

impl Pick {
    /// The app's window once it has shown itself. `now` in seconds.
    pub fn step(&mut self, now: f64, seen: &[Look]) -> Option<isize> {
        for l in seen {
            self.first.entry(l.window).or_insert(now);
        }
        let age = |l: &Look| now - self.first[&l.window];
        let alone = |l: &Look| seen.iter().all(|o| o.sure != Sure::Perhaps || o.pid == l.pid);
        let fits = |l: &&Look| l.sure >= Sure::Likely || (l.sure == Sure::Perhaps && age(l) >= DOUBT && alone(l));
        let mut best: Option<&Look> = None;
        for l in seen.iter().filter(fits) {
            // Of equally good ones the first, which is the topmost.
            if best.is_none_or(|b| (l.real, l.sure) > (b.real, b.sure)) {
                best = Some(l);
            }
        }
        self.last = best.copied();
        let best = best.filter(|l| l.real)?;
        if !best.ready {
            self.ready = None;
            return (age(best) >= PATIENCE).then_some(best.window);
        }
        let since = match self.ready {
            Some((w, since)) if w == best.window => since,
            _ => now,
        };
        self.ready = Some((best.window, since));
        (now - since >= STEADY).then_some(best.window)
    }

    /// When the time is up: the best window there is, a splash screen too.
    pub fn best(&self) -> Option<isize> {
        self.last.map(|l| l.window)
    }
}

/// Keeps the keyboard with the user while an app starts in Background mode.
/// The app may put itself in front; the user may go to it. The difference is
/// what the user did just before.
#[derive(Debug)]
pub struct Guard {
    /// The window the user is in.
    user: isize,
    /// When a mouse button, Alt or the Windows key was last down.
    acted: Option<f64>,
    tries: u32,
    over: bool,
}

/// A click or Alt+Tab shows its effect within this time.
const EFFECT: f64 = 0.6;
/// An app that takes the front again and again is left there: fighting it
/// would only make the screen flicker.
const TRIES: u32 = 12;

impl Guard {
    /// `user`: the window in front when the app was asked for, 0 for none.
    pub fn new(user: isize) -> Guard {
        Guard {
            user,
            acted: None,
            tries: 0,
            over: false,
        }
    }

    /// The window to put back in front, if the app just took its place.
    /// `front`: the window in front now; `sure`: that it is the app's;
    /// `acts`: a mouse button, Alt or the Windows key is down.
    pub fn step(&mut self, now: f64, front: isize, sure: Sure, acts: bool) -> Option<isize> {
        if acts {
            self.acted = Some(now);
        }
        if self.over || front == 0 || front == self.user {
            return None;
        }
        // A program that only started meanwhile may be one the user asked for.
        let its = sure >= Sure::Likely || (sure == Sure::Perhaps && self.acted.is_none());
        if !its {
            self.user = front; // the user went on to another window
            return None;
        }
        self.tries += 1;
        let by_hand = self.acted.is_some_and(|t| now - t <= EFFECT);
        self.over = by_hand || self.user == 0 || self.tries > TRIES;
        (!self.over).then_some(self.user)
    }

    /// The user went to the app, or it does not let go: leave it in front.
    pub fn over(&self) -> bool {
        self.over
    }

    /// The window the user is in.
    pub fn user(&self) -> isize {
        self.user
    }
}

/// Why Windows did not start `name`, from its error number, in words a person
/// can act on.
pub fn why_not(name: &str, code: u32) -> String {
    let why = match code {
        // ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND
        2 | 3 => format!("The file that starts {name} is missing. Install {name} again, then try once more"),
        // ERROR_ACCESS_DENIED
        5 => format!("Windows does not let this account start {name}"),
        // ERROR_BAD_EXE_FORMAT, ERROR_EXE_MACHINE_TYPE_MISMATCH
        193 | 216 => format!("{name} does not run on this version of Windows"),
        // ERROR_VIRUS_INFECTED, ERROR_VIRUS_DELETED
        225 | 226 => format!("Windows Security blocked {name}"),
        // ERROR_ELEVATION_REQUIRED
        740 => format!("{name} needs administrator rights. Start it yourself from the Start menu"),
        // ERROR_NO_ASSOCIATION, ERROR_NO_APP_ASSOCIATED
        1155 | 1156 => format!("Windows has no app set to open {name}. Choose one in Settings, Apps, Default apps"),
        // ERROR_DLL_NOT_FOUND
        1157 => format!("{name} is missing a part of itself. Install it again, then try once more"),
        // ERROR_CANCELLED
        1223 => format!("{name} was not started, because the permission was not given"),
        // ERROR_ACCESS_DISABLED_BY_POLICY, and the same by application control
        1260 | 4551 => format!("A rule on this PC does not allow {name}"),
        _ => format!("Windows could not start {name} (error {code}). Try it from the Start menu"),
    };
    format!("open_failed: {why}.")
}

#[cfg(test)]
mod tests {
    use super::*;

    const CHROME: &str = r"C:\Program Files\Google\Chrome\Application\chrome.exe";

    fn app(name: &str, id: &str, target: &str, arguments: &str) -> App {
        App::from_entry(name, id, Some(target).filter(|t| !t.is_empty()), arguments).unwrap()
    }

    fn window(class: &str) -> RawWindow {
        RawWindow {
            class: class.into(),
            ..Default::default()
        }
    }

    fn program(pid: u32, image: &str) -> Facts {
        Facts {
            pid,
            image: Some(image.into()),
            started: 10,
            ..Default::default()
        }
    }

    #[test]
    fn an_open_app_is_known_by_its_id_or_its_program() {
        let chrome = app("Google Chrome", "Chrome", CHROME, "");
        let w = window("Chrome_WidgetWin_1");
        let own = program(1, &CHROME.to_uppercase());
        assert!(shows(&chrome, &w, "any page", &own));
        let profile = Facts {
            window_id: Some("Chrome.UserData.Profile1".into()),
            ..own.clone()
        };
        assert!(shows(&chrome, &w, "", &profile), "another profile is Chrome too");
        let site = Facts {
            window_id: Some("Chrome._crx_abc".into()),
            ..own.clone()
        };
        assert!(!shows(&chrome, &w, "", &site), "a web app is not");
        let installed = app(
            "Some Site",
            "Chrome._crx_abc",
            r"C:\Program Files\Google\Chrome\Application\chrome_proxy.exe",
            "--app-id=abc",
        );
        assert!(shows(&installed, &w, "", &site) && !shows(&installed, &w, "", &own));
        let calculator = app("Calculator", "Microsoft.WindowsCalculator_8wekyb3d8bbwe!App", "", "");
        let store = Facts {
            process_id: Some("microsoft.windowscalculator_8wekyb3d8bbwe!app".into()),
            ..program(2, r"C:\Program Files\WindowsApps\x\CalculatorApp.exe")
        };
        assert!(shows(&calculator, &w, "", &store) && !shows(&calculator, &w, "", &own));
    }

    #[test]
    fn a_shared_program_is_the_app_only_under_its_title() {
        let cmd = r"C:\Windows\System32\cmd.exe";
        let prompt = app("Command Prompt", "{S}\\cmd.exe", cmd, "");
        let w = window("ConsoleWindowClass");
        let facts = program(1, cmd);
        assert!(shows(&prompt, &w, "Command Prompt", &facts));
        assert!(
            !shows(&prompt, &w, "Command Prompt - ping x", &facts),
            "a console that is busy"
        );
        assert!(!shows(&prompt, &w, "npm", &facts));
        let services = app("Services", "x", r"C:\Windows\System32\services.msc", "");
        assert!(!shows(&services, &w, "Services", &facts));
    }

    #[test]
    fn a_folder_window_is_file_explorer_and_a_place_goes_by_its_title() {
        let explorer = app("File Explorer", "Microsoft.Windows.Explorer", "::{52205FD8}", "");
        let panel = app("Control Panel", "Microsoft.Windows.ControlPanel", "::{26EE0668}", "");
        let facts = program(4, r"C:\Windows\explorer.exe");
        let folder = window("CabinetWClass");
        assert!(shows(&explorer, &folder, "Downloads", &facts));
        assert!(!shows(&explorer, &window("Shell_TrayWnd"), "", &facts));
        assert!(shows(&panel, &folder, "Control Panel", &facts) && !shows(&panel, &folder, "Downloads", &facts));
        let started = Started { pid: None, at: 5 };
        assert_eq!(
            sure(&panel, started, &folder, "All Control Panel Items", &facts),
            Sure::Yes,
            "a new folder window"
        );
    }

    #[test]
    fn a_new_window_is_judged_by_where_its_process_comes_from() {
        let discord = app(
            "Discord",
            "com.squirrel.Discord.Discord",
            r"C:\Users\me\AppData\Local\Discord\Update.exe",
            "",
        );
        let w = window("Chrome_WidgetWin_1");
        let started = Started { pid: Some(50), at: 100 };
        let of = |facts: &Facts| sure(&discord, started, &w, "", facts);
        assert_eq!(
            of(&program(50, r"C:\x\y\z.exe")),
            Sure::Yes,
            "the process Windows started"
        );
        let real = program(60, r"C:\Users\me\AppData\Local\Discord\app-1.0\Discord.exe");
        assert_eq!(of(&real), Sure::Likely, "from the same app's folder");
        let child = Facts {
            parent: Some(50),
            ..program(61, r"C:\x\y\z.exe")
        };
        assert_eq!(of(&child), Sure::Likely);
        let later = Facts {
            started: 100,
            ..program(62, r"C:\x\y\z.exe")
        };
        assert_eq!(of(&later), Sure::Perhaps);
        assert_eq!(of(&program(63, r"C:\x\y\z.exe")), Sure::No, "it ran before");
        let nameless = Started { pid: None, at: 100 };
        assert_eq!(
            sure(&discord, nameless, &w, "", &program(64, "z")),
            Sure::No,
            "no parent is not a parent"
        );
    }

    #[test]
    fn programs_share_a_home_only_in_a_folder_of_their_own() {
        assert!(same_home(
            r"C:\Program Files\Git\git-bash.exe",
            r"c:\program files\git\usr\bin\mintty.exe"
        ));
        assert!(same_home(r"C:\Apps\Foo\bin\real.exe", r"C:\Apps\Foo\start.exe"));
        for (a, b) in [
            (r"C:\Windows\System32\a.exe", r"C:\Windows\System32\b.exe"),
            (r"C:\Windows\a.exe", r"C:\Windows\System32\b.exe"),
            (r"C:\Program Files\a.exe", r"C:\Program Files\B\b.exe"),
            (r"C:\a.exe", r"C:\b.exe"),
            (r"C:\Tools\a.exe", r"C:\Tools\b.exe"),
            (
                r"C:\Users\me\AppData\Local\Programs\a.exe",
                r"C:\Users\me\AppData\Local\Programs\B\b.exe",
            ),
            (r"C:\Apps\Foo\a.exe", r"C:\Apps\Foobar\b.exe"),
            ("", "a.exe"),
        ] {
            assert!(!same_home(a, b), "{a} {b}");
        }
    }

    fn look(window: isize, sure: Sure) -> Look {
        Look {
            window,
            pid: window as u32,
            sure,
            real: true,
            ready: true,
        }
    }

    #[test]
    fn the_window_counts_once_it_stays_ready() {
        let mut p = Pick::default();
        let w = look(7, Sure::Yes);
        assert_eq!(p.step(0.0, &[]), None);
        assert_eq!(p.step(1.0, &[Look { ready: false, ..w }]), None, "not painted yet");
        assert_eq!(p.step(1.1, &[w]), None, "just now");
        assert_eq!(p.step(1.3, &[w]), Some(7));
        // It painted, then was busy again: the time starts over.
        let mut p = Pick::default();
        assert_eq!(p.step(1.0, &[w]), None);
        assert_eq!(p.step(1.05, &[Look { ready: false, ..w }]), None);
        assert_eq!(p.step(1.15, &[w]), None);
        assert_eq!(p.step(1.3, &[w]), Some(7));
        // One that never finishes painting is there all the same.
        let mut p = Pick::default();
        let never = [Look { ready: false, ..w }];
        assert_eq!(p.step(1.0, &never), None);
        assert_eq!(p.step(2.9, &never), None);
        assert_eq!(p.step(3.0, &never), Some(7));
    }

    #[test]
    fn a_splash_screen_is_not_the_window_unless_nothing_follows() {
        let mut p = Pick::default();
        let splash = Look {
            real: false,
            ..look(1, Sure::Yes)
        };
        for t in 0..80 {
            assert_eq!(p.step(t as f64 / 10.0, &[splash]), None);
        }
        assert_eq!(p.best(), Some(1), "the time is up: better than nothing");
        assert_eq!(p.step(8.0, &[splash, look(2, Sure::Yes)]), None);
        assert_eq!(p.step(8.2, &[splash, look(2, Sure::Yes)]), Some(2));
        assert_eq!(p.step(8.3, &[]), None);
        assert_eq!(p.best(), None, "it is gone");
    }

    #[test]
    fn the_surest_window_wins_and_a_guess_waits() {
        let mut p = Pick::default();
        let (guess, its) = (look(1, Sure::Perhaps), look(2, Sure::Likely));
        assert_eq!(p.step(0.0, &[guess]), None);
        assert_eq!(p.step(0.3, &[guess, its]), None);
        assert_eq!(p.step(0.5, &[guess, its]), Some(2), "though the guess is on top of it");
        let mut p = Pick::default();
        for t in [0.0, 0.5, 1.4] {
            assert_eq!(p.step(t, &[guess]), None);
        }
        assert_eq!(p.step(1.5, &[guess]), None);
        assert_eq!(p.step(1.7, &[guess]), Some(1), "nothing better came");
        // Two programs started meanwhile: it cannot be told which is it.
        let mut p = Pick::default();
        let other = look(3, Sure::Perhaps);
        for t in 0..50 {
            assert_eq!(p.step(t as f64 / 5.0, &[guess, other, look(4, Sure::No)]), None);
        }
        assert_eq!(p.best(), None);
    }

    const USER: isize = 1;
    const APP: isize = 2;

    #[test]
    fn an_app_that_takes_the_front_gives_it_back() {
        let mut g = Guard::new(USER);
        assert_eq!(g.step(0.0, USER, Sure::No, false), None);
        assert_eq!(g.step(1.0, APP, Sure::Yes, false), Some(USER));
        assert_eq!(g.step(1.1, USER, Sure::No, false), None);
        assert_eq!(
            g.step(2.0, APP, Sure::Likely, false),
            Some(USER),
            "and again when its real window comes"
        );
        assert_eq!(
            g.step(2.1, 0, Sure::No, false),
            None,
            "nothing is in front for a moment"
        );
    }

    #[test]
    fn the_user_may_go_anywhere() {
        // To the app itself: a click, then its window in front.
        let mut g = Guard::new(USER);
        assert_eq!(g.step(1.0, USER, Sure::No, true), None);
        assert_eq!(g.step(1.2, APP, Sure::Yes, false), None);
        assert!(g.over());
        assert_eq!(g.step(5.0, APP, Sure::Yes, false), None, "never again");
        // To a third window, which is the one to keep from then on.
        let mut g = Guard::new(USER);
        assert_eq!(g.step(1.0, 9, Sure::No, true), None);
        assert_eq!(g.user(), 9);
        assert_eq!(g.step(3.0, APP, Sure::Yes, false), Some(9), "the click was long ago");
        // To a program the user started meanwhile.
        let mut g = Guard::new(USER);
        assert_eq!(g.step(1.0, USER, Sure::No, true), None);
        assert_eq!(g.step(4.0, 9, Sure::Perhaps, false), None);
        assert_eq!((g.user(), g.over()), (9, false));
    }

    #[test]
    fn an_unknown_new_program_counts_as_the_app_while_the_user_does_nothing() {
        let mut g = Guard::new(USER);
        assert_eq!(g.step(1.0, 9, Sure::Perhaps, false), Some(USER));
    }

    #[test]
    fn it_does_not_fight_an_app_that_insists() {
        let mut g = Guard::new(USER);
        let given = (0..100)
            .filter(|t| g.step(*t as f64, APP, Sure::Yes, false).is_some())
            .count();
        assert_eq!(given, TRIES as usize);
        assert!(g.over());
        // Nothing was in front before: nothing to put back.
        let mut g = Guard::new(0);
        assert_eq!(g.step(1.0, APP, Sure::Yes, false), None);
        assert!(g.over());
    }

    #[test]
    fn failures_are_told_in_plain_words() {
        for code in [2, 3, 5, 193, 216, 225, 740, 1155, 1157, 1223, 1260, 4551, 31] {
            let text = why_not("Editor", code);
            assert!(
                text.starts_with("open_failed: ") && text.contains("Editor"),
                "{code}: {text}"
            );
            assert!(!text.contains("0x") && !text.contains('!'), "{text}");
        }
        assert!(why_not("Editor", 2).contains("missing"));
        assert!(why_not("Editor", 1223).contains("permission"));
        assert!(why_not("Editor", 31).contains("error 31"));
    }
}
