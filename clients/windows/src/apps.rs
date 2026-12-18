//! Apps and folders by name: which one `open "NAME"` means, and what a running
//! program is called. Pure: the Start menu's list, the default browser and the
//! files that exist are handed in (`win::launch` reads them), so every rule is
//! tested on any OS.
//!
//! Only a listed app can be started. A name is compared with the list and
//! never run as a command line, and a path opens only when it is a folder.

/// The folders everybody has, wherever they are and whatever Windows calls
/// them in its display language.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Folder {
    Home,
    Desktop,
    Documents,
    Downloads,
    Pictures,
    Music,
    Videos,
    RecycleBin,
    ThisPc,
}

impl Folder {
    /// For messages: "The Downloads folder is not there".
    pub fn name(self) -> &'static str {
        match self {
            Folder::Home => "home",
            Folder::Desktop => "Desktop",
            Folder::Documents => "Documents",
            Folder::Downloads => "Downloads",
            Folder::Pictures => "Pictures",
            Folder::Music => "Music",
            Folder::Videos => "Videos",
            Folder::RecycleBin => "Recycle Bin",
            Folder::ThisPc => "This PC",
        }
    }
}

/// A folder by its plain English name: "Downloads", "my documents", "the
/// downloads folder".
pub fn known_folder(name: &str) -> Option<Folder> {
    let mut words = words(name);
    if words.len() > 1 && matches!(words[0].as_str(), "the" | "my") {
        words.remove(0);
    }
    if words.len() > 1 && matches!(words.last().map(String::as_str), Some("folder" | "directory")) {
        words.pop();
    }
    Some(match words.concat().as_str() {
        "home" | "user" | "userprofile" => Folder::Home,
        "desktop" => Folder::Desktop,
        "documents" | "document" | "mydocuments" => Folder::Documents,
        "downloads" | "download" => Folder::Downloads,
        "pictures" | "mypictures" => Folder::Pictures,
        "music" | "mymusic" => Folder::Music,
        "videos" | "myvideos" => Folder::Videos,
        "recyclebin" | "trash" | "trashcan" | "bin" => Folder::RecycleBin,
        "thispc" | "pc" | "computer" | "thiscomputer" | "mycomputer" => Folder::ThisPc,
        _ => return None,
    })
}

/// `name` as the path of a folder on this computer: `C:\x`, `C:/x`, `~\x`,
/// "D drive". None: not a path. An error: a path that is never opened. A
/// network path is refused before anything touches it, because only looking at
/// one signs this user in to a computer somebody else picked.
pub fn folder_path(name: &str, home: &str) -> Option<Result<String, String>> {
    let name = name.trim();
    let b = name.as_bytes();
    let slash = |i: usize| matches!(b.get(i), Some(b'\\' | b'/'));
    if slash(0) {
        let why = match slash(1) {
            true => "Freefall opens folders on this computer, not network paths",
            false => "That is not a folder on this computer. Start the path with a drive, as in C:\\",
        };
        return Some(Err(format!("open_not_found: {why}")));
    }
    if name == "~" || name.starts_with("~/") || name.starts_with("~\\") {
        return Some(Ok(format!("{home}{}", name[1..].replace('/', "\\"))));
    }
    if b.first().is_some_and(u8::is_ascii_alphabetic) && b.get(1) == Some(&b':') && (b.len() == 2 || slash(2)) {
        let path = name.replace('/', "\\");
        return Some(Ok(if b.len() == 2 { path + "\\" } else { path }));
    }
    let letter = |w: &str| (w.len() == 1 && w.as_bytes()[0].is_ascii_alphabetic()).then(|| w.to_uppercase());
    let words = words(name);
    let words: Vec<&str> = words
        .iter()
        .map(String::as_str)
        .filter(|w| *w != "the" && *w != "my")
        .collect();
    let drive = match words[..] {
        [l, "drive"] | ["drive", l] => letter(l)?,
        _ => return None,
    };
    Some(Ok(format!("{drive}:\\")))
}

/// Files asked for in words: never by a path.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Files<'a> {
    /// "files called budget": looked for in the user's folders.
    Called(&'a str),
    LastDownload,
    LastScreenshot,
}

pub fn files(name: &str) -> Option<Files<'_>> {
    let name = name.trim();
    const CALLED: &str = "files called ";
    if let Some((head, what)) = name.split_at_checked(CALLED.len())
        && head.eq_ignore_ascii_case(CALLED)
    {
        return (!what.trim().is_empty()).then(|| Files::Called(what.trim()));
    }
    let last = name
        .split_once(' ')
        .filter(|(my, _)| my.eq_ignore_ascii_case("my"))
        .map_or(name, |n| n.1);
    match last.to_ascii_lowercase().as_str() {
        "last download" => Some(Files::LastDownload),
        "last screenshot" => Some(Files::LastScreenshot),
        _ => None,
    }
}

/// Kinds of files that only show something. A program, a script or a document
/// with macros that was just downloaded is the user's to open.
const SHOWN: &str = "\
    pdf txt md csv tsv json log rtf docx xlsx pptx odt ods odp epub png jpg jpeg gif webp bmp tif tiff heic \
    mp3 wav m4a ogg flac aac mp4 mkv mov webm avi m4v srt ics";
/// What a browser writes while it still downloads, and what is no file of the user.
const UNFINISHED: &str = "crdownload part partial tmp download opdownload ini";

fn ending(file: &str) -> String {
    file.rsplit_once('.')
        .map(|(_, e)| e.to_ascii_lowercase())
        .unwrap_or_default()
}

/// The newest of `files` (name, when it came), and whether it may be opened.
pub fn newest(files: impl IntoIterator<Item = (String, std::time::SystemTime)>) -> Option<(String, bool)> {
    files
        .into_iter()
        .filter(|(name, _)| !one_of(UNFINISHED, &ending(name)) && !name.starts_with(['.', '~']))
        .max_by_key(|(_, at)| *at)
        .map(|(name, _)| {
            let shown = one_of(SHOWN, &ending(&name));
            (name, shown)
        })
}

/// Explorer's address for a search of `folder` for `words`.
pub fn search_address(words: &str, folder: &str) -> String {
    let escaped = |s: &str| {
        s.bytes().fold(String::new(), |mut out, b| {
            match b {
                b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' => out.push(b as char),
                _ => out += &format!("%{b:02X}"),
            }
            out
        })
    };
    format!("search-ms:query={}&crumb=location:{}", escaped(words), escaped(folder))
}

/// How an app is started.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Start {
    /// Its id in the Start menu's list: `shell:AppsFolder\ID`.
    Id(String),
    /// Full path of a program of Windows itself that the list does not have.
    File(String),
}

/// One app that can be opened.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct App {
    /// As the Start menu shows it.
    pub name: String,
    pub start: Start,
    /// Full path of its program. None: a Store app, or a place in Explorer.
    pub program: Option<String>,
    /// It is started with arguments: "Anaconda Prompt" is cmd.exe with some.
    pub arguments: bool,
    /// It opens in an Explorer window: File Explorer, Control Panel.
    pub place: bool,
    /// Other names for it: the English one of a part of Windows, "browser".
    pub also: Vec<String>,
}

impl App {
    /// An entry of the Start menu: its name, id, the file or place it starts
    /// and the arguments. None for what is not an app ([`is_app`]).
    pub fn from_entry(name: &str, id: &str, target: Option<&str>, arguments: &str) -> Option<App> {
        if !is_app(name, id, target) {
            return None;
        }
        let place = id.eq_ignore_ascii_case(EXPLORER) || target.is_some_and(|t| t.starts_with("::{"));
        Some(App {
            name: name.trim().into(),
            start: Start::Id(id.into()),
            program: target.filter(|t| t.get(1..3) == Some(":\\")).map(str::to_string),
            arguments: !arguments.trim().is_empty(),
            place,
            also: Vec::new(),
        })
    }

    /// A folder window of any kind.
    pub fn explorer() -> App {
        App {
            name: "File Explorer".into(),
            start: Start::Id(EXPLORER.into()),
            program: None,
            arguments: false,
            place: true,
            also: Vec::new(),
        }
    }

    /// The Settings app, for opening one of its pages.
    pub fn settings() -> App {
        App {
            name: "Settings".into(),
            start: Start::Id(SETTINGS.into()),
            program: None,
            arguments: false,
            place: false,
            also: Vec::new(),
        }
    }

    fn has_id(&self, id: &str) -> bool {
        matches!(&self.start, Start::Id(own) if own.eq_ignore_ascii_case(id))
    }

    /// `path` is its program.
    pub fn runs(&self, path: &str) -> bool {
        self.program.as_ref().is_some_and(|p| p.eq_ignore_ascii_case(path))
    }

    /// Other things run in the same program, so a window of it is this app
    /// only when its title says so.
    pub fn shares_program(&self) -> bool {
        let host = |p: &String| one_of(HOSTS, &exe_name(p)) || !ends(p, ".exe");
        self.arguments || self.program.as_ref().is_some_and(host)
    }

    /// This is File Explorer: any folder window is it.
    pub fn is_explorer(&self) -> bool {
        self.has_id(EXPLORER) || (self.place && self.program.as_ref().is_some_and(|p| exe_name(p) == "explorer"))
    }
}

const EXPLORER: &str = "Microsoft.Windows.Explorer";

/// Programs that show many different things: consoles, the management console,
/// script and Java hosts.
const HOSTS: &str = "\
    cmd powershell pwsh conhost mmc rundll32 wscript cscript java javaw python pythonw node wsl";

/// Endings of entries that are documents or links, not apps.
const DOCUMENTS: &str = "\
    url website htm html mht chm hlp txt md rtf pdf xps doc docx xml log ini jpg png gif";

/// Words that only an uninstaller's entry has.
const UNINSTALL: &str = "\
    uninstall uninstaller uninst deinstall deinstallieren deinstallation désinstaller desinstalar disinstalla \
    avinstallera afinstaller odinstaluj удалить";

/// Launchers whose addresses in the Start menu start a game.
const GAMES: &str = "steam com.epicgames.launcher uplay origin2 battlenet goggalaxy";

/// This entry of the Start menu is an app. Uninstallers, help files, readme
/// files and web links are not: a name must never land on one of them.
pub fn is_app(name: &str, id: &str, target: Option<&str>) -> bool {
    if name.trim().is_empty() || id.is_empty() {
        return false;
    }
    let target = target.unwrap_or(id);
    for address in [id, target] {
        if let Some((scheme, _)) = address.split_once("://") {
            return one_of(GAMES, &scheme.to_lowercase());
        }
    }
    let words = words(name);
    let has = |w: &str| words.iter().any(|x| x == w);
    if words.iter().any(|w| one_of(UNINSTALL, w)) || words.first().is_some_and(|w| w == "remove") {
        return false;
    }
    if id.contains('!') {
        return true; // a Store app, "Get Help" among them
    }
    let file = file_name(target);
    let ending = file.rsplit_once('.').map(|(_, e)| e.to_lowercase()).unwrap_or_default();
    let program = stem(file).to_lowercase();
    let paper = has("readme") || has("eula") || (has("read") && has("me")) || (has("release") && has("notes"));
    !paper
        && !one_of(DOCUMENTS, &ending)
        && !program.starts_with("unins")
        && !["msiexec", "hh", "winhlp32", "helppane"].contains(&program.as_str())
}

/// Parts of Windows people ask for by their English names: the name, the id in
/// the Start menu's list, and the file under the Windows folder. An entry is
/// the part when it has the id or starts the file; a part that has no entry is
/// started by its file.
const PARTS: [(&str, &str, &str); 14] = [
    ("Settings", SETTINGS, ""),
    (
        "Control Panel",
        "Microsoft.Windows.ControlPanel",
        r"System32\control.exe",
    ),
    ("Task Manager", "", r"System32\Taskmgr.exe"),
    ("File Explorer", EXPLORER, "explorer.exe"),
    (
        "Calculator",
        "Microsoft.WindowsCalculator_8wekyb3d8bbwe!App",
        r"System32\win32calc.exe",
    ),
    (
        "Notepad",
        "Microsoft.WindowsNotepad_8wekyb3d8bbwe!App",
        r"System32\notepad.exe",
    ),
    ("Paint", "Microsoft.Paint_8wekyb3d8bbwe!App", r"System32\mspaint.exe"),
    ("Command Prompt", "", r"System32\cmd.exe"),
    (
        "Windows PowerShell",
        "",
        r"System32\WindowsPowerShell\v1.0\powershell.exe",
    ),
    ("Windows Terminal", "Microsoft.WindowsTerminal_8wekyb3d8bbwe!App", ""),
    (
        "Snipping Tool",
        "Microsoft.ScreenSketch_8wekyb3d8bbwe!App",
        r"System32\SnippingTool.exe",
    ),
    ("Camera", "Microsoft.WindowsCamera_8wekyb3d8bbwe!App", ""),
    ("Photos", "Microsoft.Windows.Photos_8wekyb3d8bbwe!App", ""),
    ("Microsoft Edge", "MSEdge", ""),
];

/// The Settings app's id in the Start menu's list.
pub(crate) const SETTINGS: &str = "windows.immersivecontrolpanel_cw5n1h2txyewy!microsoft.windows.immersivecontrolpanel";

/// Give the parts of Windows their English names next to the display
/// language's, and add those the Start menu leaves out. `windows`: the
/// Windows folder. `exists`: the file is there.
pub fn add_windows_parts(apps: &mut Vec<App>, windows: &str, exists: &dyn Fn(&str) -> bool) {
    for (name, id, file) in PARTS {
        if apps.iter().any(|a| same_name(&a.name, name)) {
            continue;
        }
        let path = format!("{windows}\\{file}");
        // Command Prompt's file also starts other entries, with arguments.
        let is_it = |a: &&mut App| a.has_id(id) || (!a.arguments && a.runs(&path));
        if let Some(app) = apps.iter_mut().find(is_it) {
            app.also.push(name.into());
        } else if !file.is_empty() && exists(&path) {
            apps.push(App {
                name: name.into(),
                start: Start::File(path.clone()),
                program: Some(path),
                arguments: false,
                place: matches!(name, "File Explorer" | "Control Panel"),
                also: Vec::new(),
            });
        }
    }
}

/// "browser" and "the internet" mean the browser links open in: the entry with
/// its id, else the one that starts its program.
pub fn name_default_browser(apps: &mut [App], program: Option<&str>, id: Option<&str>) {
    let named = |a: &App| id.is_some_and(|id| a.has_id(id));
    let started = |a: &App| !a.arguments && program.is_some_and(|p| a.runs(p));
    let found = apps.iter().position(named).or_else(|| apps.iter().position(started));
    if let Some(i) = found {
        let names = "Browser,Web Browser,Internet Browser,Default Browser,Internet";
        apps[i].also.extend(names.split(',').map(str::to_string));
    }
}

/// Short and spoken names, without spaces and punctuation, and the names they
/// stand for, best first.
const NICKNAMES: &[(&str, &[&str])] = &[
    ("vscode", &["Visual Studio Code"]),
    ("code", &["Visual Studio Code"]),
    ("explorer", &["File Explorer"]),
    ("windowsexplorer", &["File Explorer"]),
    ("files", &["File Explorer"]),
    ("filemanager", &["File Explorer"]),
    ("finder", &["File Explorer"]),
    ("cmd", &["Command Prompt"]),
    ("commandline", &["Command Prompt"]),
    ("console", &["Command Prompt"]),
    (
        "terminal",
        &["Windows Terminal", "Terminal", "Windows PowerShell", "Command Prompt"],
    ),
    ("windowsterminal", &["Terminal"]),
    ("calc", &["Calculator"]),
    ("texteditor", &["Notepad"]),
    ("windowssettings", &["Settings"]),
    ("systemsettings", &["Settings"]),
    ("systempreferences", &["Settings"]),
    ("pcsettings", &["Settings"]),
    ("snip", &["Snipping Tool", "Snip & Sketch"]),
    ("sniptool", &["Snipping Tool", "Snip & Sketch"]),
    ("snippingtool", &["Snip & Sketch"]),
    ("snipsketch", &["Snipping Tool"]),
    ("screensnip", &["Snipping Tool", "Snip & Sketch"]),
    ("store", &["Microsoft Store"]),
    ("appstore", &["Microsoft Store"]),
    ("windowsstore", &["Microsoft Store"]),
    (
        "email",
        &[
            "Mail",
            "Outlook",
            "Outlook (new)",
            "Outlook (classic)",
            "Thunderbird",
            "Mozilla Thunderbird",
        ],
    ),
    ("ppt", &["PowerPoint", "Microsoft PowerPoint"]),
    ("telegram", &["Telegram Desktop"]),
    ("zoom", &["Zoom Workplace"]),
];

/// Names that are spelled right. When such an app is not installed, one that
/// is spelled nearly the same is another app: "steam" is not Stream Deck and
/// "word" is not World of Warcraft.
const WELL_KNOWN: &str = "\
    word excel outlook onenote access teams skype steam slack zoom discord signal telegram whatsapp messenger \
    spotify itunes netflix youtube chrome firefox brave opera safari edge notion obsidian evernote figma canva \
    blender unity audacity cursor claude chatgpt notes mail maps photos paint print camera calendar clock \
    files";

/// Names that are web sites too, a site's names between semicolons: the first
/// column of the brain's table (`src/freefall/sites.py`; a Python test compares
/// them). "YouTube" is not YouTube Music and "GitHub" is not GitHub Desktop:
/// without an app of that very name the brain opens the site.
const SITES: &str = "
YouTube, yt; YouTube Music; Google, Google Search; Google Images; Google Maps; Google News; Google Translate; Google
Drive; Google Docs; Google Sheets; Google Slides; Google Calendar; Google Photos; Google Meet; Google Keep; Google
Classroom; Gmail, Google Mail; Wikipedia, Wiki; Amazon; Flipkart; eBay; Facebook; Messenger, Facebook Messenger;
Instagram, Insta; Twitter, X; Reddit; LinkedIn; Pinterest; TikTok; Twitch; Quora; WhatsApp, WhatsApp Web; Telegram,
Telegram Web; Discord; Slack; Microsoft Teams, Teams; Zoom; Outlook, Hotmail; Yahoo; Yahoo Mail; Netflix; Prime
Video, Amazon Prime, Amazon Prime Video; Disney Plus, Disney+; Hotstar, JioHotstar; Spotify; SoundCloud; GitHub;
Stack Overflow; Hacker News; ChatGPT, Chat GPT; Claude; Gemini, Google Gemini; Perplexity; Notion; Figma; Canva;
Trello; Dropbox; Bing; DuckDuckGo; IMDb; BBC, BBC News; CNN
";

/// Words around a name that are not part of it: "the calculator app",
/// "chrome browser".
const BEFORE: &str = "the my a app program";
const AFTER: &str = "app application program software browser window please now";
/// Word and Calculator are listed without their maker.
const MAKER: &str = "microsoft ms windows";

/// The apps that can be opened, shortest name first, so that of equally good
/// matches the first one is the shortest.
#[derive(Debug, Default)]
pub struct Index {
    apps: Vec<Listed>,
}

#[derive(Debug)]
struct Listed {
    app: App,
    /// The words of its name, then of its other names.
    names: Vec<Vec<String>>,
}

impl Index {
    pub fn new(apps: Vec<App>) -> Index {
        let mut apps: Vec<Listed> = apps
            .into_iter()
            .map(|app| Listed {
                names: std::iter::once(&app.name).chain(&app.also).map(|n| words(n)).collect(),
                app,
            })
            .collect();
        apps.sort_by_cached_key(|l| (l.app.name.chars().count(), l.app.name.to_lowercase()));
        Index { apps }
    }

    pub fn len(&self) -> usize {
        self.apps.len()
    }

    pub fn is_empty(&self) -> bool {
        self.apps.is_empty()
    }

    pub fn apps(&self) -> impl Iterator<Item = &App> {
        self.apps.iter().map(|l| &l.app)
    }

    fn first(&self, fits: impl Fn(&Listed) -> bool) -> Option<&App> {
        self.apps.iter().find(|l| fits(l)).map(|l| &l.app)
    }

    /// The app called `name` and nothing more, whatever its case, else one
    /// that differs only in spaces and punctuation.
    pub fn exactly(&self, name: &str) -> Option<&App> {
        let same = name.trim().to_lowercase();
        self.first(|l| l.app.name.to_lowercase() == same)
            .or_else(|| self.named(&words(name).concat()))
    }

    /// The app `query` means. Best first: its exact name, the same name
    /// without spaces and punctuation, a usual short name, whole words of the
    /// name, the program's file name, a small spelling mistake. Otherwise up
    /// to three names that come close.
    pub fn find(&self, query: &str) -> Result<&App, Vec<String>> {
        let query = query.trim();
        let query = [".exe", ".app", ".lnk"]
            .iter()
            .find(|e| ends(query, e))
            .map_or(query, |e| &query[..query.len() - e.len()]);
        if let Some(app) = self.exactly(query) {
            return Ok(app);
        }
        let asked = words(query);
        let mut rest = asked.clone();
        loop {
            if let Some(app) = self.called(&rest) {
                return Ok(app);
            }
            if rest.len() > 1 && one_of(BEFORE, &rest[0]) {
                rest.remove(0);
            } else if rest.len() > 1 && one_of(AFTER, &rest[rest.len() - 1]) {
                rest.pop();
            } else {
                break;
            }
        }
        if is_site(&rest) {
            return Err(self.near(&rest));
        }
        if rest.len() > 1 && one_of(MAKER, &rest[0]) {
            let bare = rest[1..].concat();
            let starts = |l: &Listed| l.names.iter().any(|n| (1..=n.len()).any(|k| n[..k].concat() == bare));
            if let Some(app) = self.named(&bare).or_else(|| self.first(starts)) {
                return Ok(app);
            }
        }
        let typed = rest.concat();
        if !one_of(WELL_KNOWN, &typed)
            && let Some(app) = self.first(|l| l.names.iter().any(|n| nearly(&typed, n)))
        {
            return Ok(app);
        }
        Err(self.near(&rest))
    }

    /// The app called `name`, without spaces and punctuation.
    fn named(&self, name: &str) -> Option<&App> {
        self.first(|l| !name.is_empty() && l.names.iter().any(|n| n.concat() == name))
    }

    /// The app called `name`, or that `name` usually stands for.
    fn same(&self, name: &str) -> Option<&App> {
        self.named(name).or_else(|| {
            let (_, names) = NICKNAMES.iter().find(|(nick, _)| *nick == name)?;
            names.iter().find_map(|n| self.named(&words(n).concat()))
        })
    }

    fn called(&self, query: &[String]) -> Option<&App> {
        if query.is_empty() {
            return None;
        }
        if is_site(query) {
            let name = own_name(query);
            let called = |l: &Listed| own_name(&words(l.app.name.split('(').next().unwrap_or(""))) == name;
            return self.same(&query.concat()).or_else(|| self.first(called));
        }
        let query = query.concat();
        self.same(&query)
            .or_else(|| self.first(|l| l.names.iter().any(|n| runs(n).any(|r| r == query))))
            .or_else(|| {
                let program = |a: &App| a.program.as_deref().map(|p| words(stem(p)).concat());
                self.first(|l| {
                    !l.app.shares_program() && !one_of(GENERIC, &query) && program(&l.app) == Some(query.clone())
                })
            })
    }

    /// Up to three names like the one asked for, the most alike first.
    fn near(&self, query: &[String]) -> Vec<String> {
        let typed = query.concat();
        if typed.chars().count() < 3 {
            return Vec::new();
        }
        let shared = |n: &[String]| {
            let long = |w: &&String| w.chars().count() >= 3 && !one_of(MAKER, w);
            let alike =
                |a: &str, b: &str| a == b || (a.len() >= 4 && b.starts_with(a)) || (b.len() >= 4 && a.starts_with(b));
            query
                .iter()
                .filter(long)
                .any(|q| n.iter().filter(long).any(|w| alike(q, w)))
        };
        let score = |l: &Listed| {
            let alike = |n: &Vec<String>| {
                let best = runs(n)
                    .chain([n.concat()])
                    .map(|r| likeness(&typed, &r))
                    .fold(0.0, f64::max);
                if shared(n) { best.max(0.7) } else { best }
            };
            l.names.iter().map(alike).fold(0.0, f64::max)
        };
        let mut found: Vec<(f64, &str)> = self
            .apps
            .iter()
            .map(|l| (score(l), l.app.name.as_str()))
            .filter(|(s, _)| *s >= 0.65)
            .collect();
        // A stable sort: of equally near names the shorter one stays first.
        found.sort_by(|a, b| b.0.total_cmp(&a.0));
        found.dedup_by(|a, b| a.1 == b.1);
        found.into_iter().take(3).map(|(_, n)| n.to_string()).collect()
    }
}

/// File names that say nothing about the app: Discord is started by Update.exe.
const GENERIC: &str = "update updater launcher start run main app setup";

/// `open_not_found` with the names that come close.
pub fn not_found(name: &str, near: &[String]) -> String {
    let name: String = name.trim().chars().take(60).collect();
    let near = match near {
        [] => String::new(),
        near => format!(". Similar names: {}", near.join(", ")),
    };
    format!("open_not_found: No app or folder named \"{name}\"{near}")
}

/// The words of a name, lowercase. Spaces and punctuation separate them; `+`
/// and `#` are words, because Notepad++ is not Notepad. "and" is left out:
/// "Alarms & Clock" is also "alarms clock".
pub(crate) fn words(name: &str) -> Vec<String> {
    let mut out = vec![String::new()];
    for c in name.chars() {
        match c {
            '+' | '#' => out.extend([if c == '+' { "plus" } else { "sharp" }.to_string(), String::new()]),
            '\'' | '’' | '®' | '™' => {}
            c if c.is_alphanumeric() => out.last_mut().expect("never empty").extend(c.to_lowercase()),
            _ => out.push(String::new()),
        }
    }
    out.retain(|w| !w.is_empty() && w != "and");
    out
}

/// What makes a name this app's: "Outlook 2016", "Microsoft Outlook" and
/// "WhatsApp Web" are Outlook and WhatsApp.
fn own_name(name: &[String]) -> String {
    let mut own: Vec<&String> = name.iter().filter(|w| *w != "web" && *w != "app").collect();
    while own.len() > 1 && own[own.len() - 1].bytes().all(|b| b.is_ascii_digit()) {
        own.pop();
    }
    if own.len() > 1 && one_of(MAKER, own[0]) {
        own.remove(0);
    }
    own.into_iter().map(String::as_str).collect()
}

/// `name` is the name of a web site.
fn is_site(name: &[String]) -> bool {
    let own = own_name(name);
    !own.is_empty() && SITES.split([';', ',']).any(|s| own_name(&words(s)) == own)
}

fn same_name(a: &str, b: &str) -> bool {
    words(a).concat() == words(b).concat()
}

/// Every run of whole words of a name, written together: "Microsoft Office
/// Word" has "office", "officeword" and so on.
fn runs(words: &[String]) -> impl Iterator<Item = String> + '_ {
    (0..words.len()).flat_map(move |i| (i + 1..=words.len()).map(move |j| words[i..j].concat()))
}

/// `typed` is the name, or a longer word of it, with a small spelling mistake.
/// "youtub" is a site, not a part of YouTube Music.
fn nearly(typed: &str, name: &[String]) -> bool {
    let whole = name.concat();
    let part = |r: String| r != whole && misspelt(typed, &r) && !is_site(&[r]);
    misspelt(typed, &whole) || (typed.chars().count() >= 5 && runs(name).any(part))
}

/// One letter missing, extra or swapped; from six letters on also one wrong
/// letter, from eight on two mistakes. The first letter and every digit are
/// right: "Office 2016" is not a mistake for "Office 2019".
pub(crate) fn misspelt(typed: &str, name: &str) -> bool {
    let (a, b): (Vec<char>, Vec<char>) = (typed.chars().collect(), name.chars().collect());
    let short = a.len().min(b.len());
    let digits = |s: &str| s.chars().filter(char::is_ascii_digit).collect::<String>();
    if short < 4 || a[0] != b[0] || a.len().abs_diff(b.len()) > 2 || digits(typed) != digits(name) {
        return false;
    }
    let swapped = || {
        let (mut a, mut b) = (a.clone(), b.clone());
        a.sort_unstable();
        b.sort_unstable();
        a == b
    };
    match distance(&a, &b) {
        1 => short >= 6 || a.len() != b.len() || swapped(),
        2 => short >= 8,
        _ => false,
    }
}

/// 1 for the same text, 0 for nothing in common.
fn likeness(a: &str, b: &str) -> f64 {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    1.0 - distance(&a, &b) as f64 / a.len().max(b.len()).max(1) as f64
}

/// Letters to add, drop, change or swap with their neighbour to get from one
/// word to the other.
fn distance(a: &[char], b: &[char]) -> usize {
    let mut rows = vec![vec![0usize; b.len() + 1]; a.len() + 1];
    rows[0] = (0..=b.len()).collect();
    for (i, row) in rows.iter_mut().enumerate() {
        row[0] = i;
    }
    for i in 1..=a.len() {
        for j in 1..=b.len() {
            let wrong = usize::from(a[i - 1] != b[j - 1]);
            let mut d = (rows[i - 1][j] + 1)
                .min(rows[i][j - 1] + 1)
                .min(rows[i - 1][j - 1] + wrong);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                d = d.min(rows[i - 2][j - 2] + 1);
            }
            rows[i][j] = d;
        }
    }
    rows[a.len()][b.len()]
}

/// `word` is in a list written as one text.
pub(crate) fn one_of(list: &str, word: &str) -> bool {
    list.split_ascii_whitespace().any(|w| w == word)
}

fn file_name(path: &str) -> &str {
    path.rsplit(['\\', '/']).next().unwrap_or(path)
}

/// The file name without its ending.
fn stem(path: &str) -> &str {
    let file = file_name(path);
    file.rsplit_once('.').map_or(file, |(s, _)| s)
}

/// `s` ends in the ASCII text `end`, in any case.
fn ends(s: &str, end: &str) -> bool {
    s.len() >= end.len() && s.as_bytes()[s.len() - end.len()..].eq_ignore_ascii_case(end.as_bytes())
}

/// The executable's name without `.exe`, lowercase: "notepad".
pub fn exe_name(image: &str) -> String {
    stem(image).to_lowercase()
}

/// Windows describes some of its own programs in words nobody uses.
const OWN_WORDS: [(&str, &str); 7] = [
    ("cmd", "Command Prompt"),
    ("explorer", "File Explorer"),
    ("powershell", "Windows PowerShell"),
    ("powershell_ise", "Windows PowerShell ISE"),
    ("windowsterminal", "Windows Terminal"),
    ("mmc", "Microsoft Management Console"),
    ("openwith", "Open with"),
];

/// What a person calls a running program: the Store's name, else the
/// description in its file ("Google Chrome"), else its product, else the file
/// name. `image`: the full path of the program.
pub fn shown_name(image: &str, store: Option<&str>, description: Option<&str>, product: Option<&str>) -> String {
    let exe = exe_name(image);
    let own = || {
        let windows = image.to_lowercase().contains("\\windows\\") || exe == "windowsterminal";
        OWN_WORDS
            .iter()
            .find(|(e, _)| windows && *e == exe)
            .map(|(_, n)| n.to_string())
    };
    let store = store.map(str::trim).filter(|n| !n.is_empty()).map(str::to_string);
    let name = store
        .or_else(own)
        .or_else(|| description.and_then(a_name))
        .or_else(|| product.and_then(a_name));
    name.unwrap_or_else(|| {
        let file = stem(image);
        let mut letters = file.chars();
        match letters.next() {
            Some(first) if file == exe => first.to_uppercase().chain(letters).collect(),
            _ => file.to_string(),
        }
    })
}

/// The text of a version field when it is a name: without trademark signs and
/// a slogan after it ("Notepad++ : a free source code editor"), not a template
/// left in by a build tool, not a sentence.
fn a_name(text: &str) -> Option<String> {
    let text = text.replace(['®', '™', '©'], "").replace("(R)", "").replace("(TM)", "");
    let name = text
        .split(" : ")
        .next()?
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let lower = name.to_lowercase();
    let template =
        lower.starts_with("todo") || ["electron", "application", "app", "nw.js", "launcher"].contains(&&*lower);
    let sentence =
        name.split(' ').count() > 5 || name.chars().count() > 48 || name.contains(',') || name.ends_with('.');
    (!name.is_empty() && !template && !sentence && !ends(&name, ".exe")).then_some(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SYSTEM: &str = "{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}";

    fn entry(name: &str, id: &str, target: &str, arguments: &str) -> Option<App> {
        App::from_entry(name, id, Some(target).filter(|t| !t.is_empty()), arguments)
    }

    /// A program with an entry of its own.
    fn app(name: &str, program: &str) -> App {
        entry(name, &format!("Maker.{name}"), program, "").expect(name)
    }

    fn store(name: &str) -> App {
        entry(
            name,
            &format!("Maker.{}_8wekyb3d8bbwe!App", name.replace(' ', "")),
            "",
            "",
        )
        .expect(name)
    }

    fn windows() -> Vec<App> {
        let system = |name: &str, file: &str| {
            entry(
                name,
                &format!("{SYSTEM}\\{file}"),
                &format!("C:\\Windows\\System32\\{file}"),
                "",
            )
            .expect(name)
        };
        vec![
            system("Notepad", "notepad.exe"),
            system("Paint", "mspaint.exe"),
            system("Command Prompt", "cmd.exe"),
            system("Task Manager", "Taskmgr.exe"),
            system("Snipping Tool", "SnippingTool.exe"),
            system("Windows PowerShell", "WindowsPowerShell\\v1.0\\powershell.exe"),
            system("Windows PowerShell ISE", "WindowsPowerShell\\v1.0\\PowerShell_ISE.exe"),
            entry(
                "File Explorer",
                EXPLORER,
                "::{52205FD8-5DFB-447D-801A-D0B52F2E83E1}",
                "",
            )
            .unwrap(),
            entry(
                "Control Panel",
                "Microsoft.Windows.ControlPanel",
                "::{26EE0668-A00A-44D7-9371-BEB064C98683}",
                "",
            )
            .unwrap(),
            entry("Settings", SETTINGS, "", "").unwrap(),
            store("Calculator"),
            store("Snip & Sketch"),
            store("Alarms & Clock"),
            store("Photos"),
            store("Camera"),
            store("Maps"),
            store("Microsoft Store"),
            store("Paint 3D"),
        ]
    }

    fn index(more: Vec<App>) -> Index {
        Index::new(windows().into_iter().chain(more).collect())
    }

    fn usual() -> Index {
        index(vec![
            app(
                "Google Chrome",
                r"C:\Program Files\Google\Chrome\Application\chrome.exe",
            ),
            app(
                "Microsoft Edge",
                r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe",
            ),
            app("Internet Explorer", r"C:\Program Files\Internet Explorer\iexplore.exe"),
            app("Visual Studio Code", r"C:\Program Files\Microsoft VS Code\Code.exe"),
            app("Word", r"C:\Program Files\Microsoft Office\root\Office16\WINWORD.EXE"),
            app(
                "PowerPoint",
                r"C:\Program Files\Microsoft Office\root\Office16\POWERPNT.EXE",
            ),
            app(
                "OneNote",
                r"C:\Program Files\Microsoft Office\root\Office16\ONENOTE.EXE",
            ),
            app("WordPad", r"C:\Program Files\Windows NT\Accessories\wordpad.exe"),
            app("7-Zip File Manager", r"C:\Program Files\7-Zip\7zFM.exe"),
            app("VLC media player", r"C:\Program Files\VideoLAN\VLC\vlc.exe"),
            app("Notepad++", r"C:\Program Files\Notepad++\notepad++.exe"),
            app("Spotify", r"C:\Users\me\AppData\Roaming\Spotify\Spotify.exe"),
            entry(
                "Discord",
                "com.squirrel.Discord.Discord",
                r"C:\D\Update.exe",
                "--processStart Discord.exe",
            )
            .unwrap(),
        ])
    }

    fn found(index: &Index, query: &str) -> String {
        index
            .find(query)
            .map(|a| a.name.clone())
            .unwrap_or_else(|near| format!("none, near {near:?}"))
    }

    #[test]
    fn files_are_asked_for_in_words() {
        assert_eq!(files("files called budget 2026"), Some(Files::Called("budget 2026")));
        assert_eq!(files("Files called  Résumé "), Some(Files::Called("Résumé")));
        assert_eq!(files("my last download"), Some(Files::LastDownload));
        assert_eq!(files("Last Screenshot"), Some(Files::LastScreenshot));
        for no in [
            "files called ",
            "files",
            "Downloads",
            "my downloads",
            "last",
            "my last",
            "fichiers appelés",
        ] {
            assert_eq!(files(no), None, "{no}");
        }
    }

    #[test]
    fn only_a_file_that_just_shows_something_is_opened() {
        use std::time::{Duration, SystemTime};
        let at = |s: u64| SystemTime::UNIX_EPOCH + Duration::from_secs(s);
        let newest = |files: &[(&str, u64)]| newest(files.iter().map(|(n, t)| (n.to_string(), at(*t))));
        assert_eq!(
            newest(&[("a.pdf", 1), ("b.PDF", 3), ("c.txt", 2)]),
            Some(("b.PDF".into(), true))
        );
        // One that is still coming, and what Windows keeps there, do not count.
        let coming = [
            ("a.pdf", 1),
            ("film.mp4.crdownload", 9),
            ("desktop.ini", 8),
            ("~$a.docx", 7),
        ];
        assert_eq!(newest(&coming), Some(("a.pdf".into(), true)));
        for never in [
            "setup.exe",
            "x.msi",
            "run.bat",
            "a.ps1",
            "a.js",
            "a.lnk",
            "old.docm",
            "a.html",
            "a.zip",
            "README",
            "pdf",
        ] {
            assert_eq!(newest(&[(never, 1)]), Some((never.into(), false)), "{never}");
        }
        assert_eq!(newest(&[]), None);
    }

    #[test]
    fn a_search_is_one_address_whatever_the_words() {
        assert_eq!(
            search_address("my budget & co", r"C:\Users\Ann Lee"),
            "search-ms:query=my%20budget%20%26%20co&crumb=location:C%3A%5CUsers%5CAnn%20Lee"
        );
        assert!(!search_address("a\"b#%", "C:\\").contains(['"', '#', ' ']));
    }

    #[test]
    fn people_find_their_apps_however_they_say_it() {
        let index = usual();
        for (query, name) in [
            ("Notepad", "Notepad"),
            ("note pad", "Notepad"),
            ("NOTEPAD.EXE", "Notepad"),
            ("notepad.app", "Notepad"),
            ("notepad++", "Notepad++"),
            ("notepad plus plus", "Notepad++"),
            ("chrome", "Google Chrome"),
            ("google chrome", "Google Chrome"),
            ("the chrome browser", "Google Chrome"),
            ("crome", "Google Chrome"),
            ("vscode", "Visual Studio Code"),
            ("vs code", "Visual Studio Code"),
            ("VS-Code", "Visual Studio Code"),
            ("visual studio", "Visual Studio Code"),
            ("file explorer", "File Explorer"),
            ("explorer", "File Explorer"),
            ("internet explorer", "Internet Explorer"),
            ("word", "Word"),
            ("microsoft word", "Word"),
            ("winword", "Word"),
            ("wordpad", "WordPad"),
            ("power point", "PowerPoint"),
            ("Microsoft Power Point", "PowerPoint"),
            ("one note", "OneNote"),
            ("7zip", "7-Zip File Manager"),
            ("7 zip", "7-Zip File Manager"),
            ("vlc", "VLC media player"),
            ("media player", "VLC media player"),
            ("spotfy", "Spotify"),
            ("paint", "Paint"),
            ("paint 3d", "Paint 3D"),
            ("mspaint", "Paint"),
            ("edge", "Microsoft Edge"),
            ("msedge", "Microsoft Edge"),
            ("the calculator app", "Calculator"),
            ("calc", "Calculator"),
            ("windows calculator", "Calculator"),
            ("calulator", "Calculator"),
            ("alarms clock", "Alarms & Clock"),
            ("alarms and clock", "Alarms & Clock"),
            ("clock", "Alarms & Clock"),
            ("command prompt", "Command Prompt"),
            ("cmd", "Command Prompt"),
            ("powershell", "Windows PowerShell"),
            ("power shell", "Windows PowerShell"),
            ("terminal", "Windows PowerShell"),
            ("windows terminal", "none, near []"),
            ("task manager", "Task Manager"),
            ("taskmgr", "Task Manager"),
            ("snipping tool", "Snipping Tool"),
            ("snip and sketch", "Snip & Sketch"),
            ("settings", "Settings"),
            ("windows settings", "Settings"),
            ("system preferences", "Settings"),
            ("control panel", "Control Panel"),
            ("store", "Microsoft Store"),
            ("discord", "Discord"),
            ("discrod", "Discord"),
        ] {
            assert_eq!(found(&index, query), name, "{query}");
        }
    }

    #[test]
    fn of_equally_good_matches_the_shortest_name_wins() {
        let index = index(vec![
            app("Microsoft Teams (work or school)", r"C:\a\teams.exe"),
            app("Microsoft Teams", r"C:\b\teams.exe"),
            app("Git Bash", r"C:\Git\git-bash.exe"),
            app("Git GUI", r"C:\Git\git-gui.exe"),
        ]);
        assert_eq!(found(&index, "teams"), "Microsoft Teams");
        assert_eq!(found(&index, "git"), "Git GUI");
    }

    #[test]
    fn a_name_is_never_stretched_to_another_app() {
        let index = index(vec![
            app("Stream Deck", r"C:\s\StreamDeck.exe"),
            app("World of Warcraft", r"C:\w\wow.exe"),
            app("Print Management", r"C:\p\print.exe"),
            app("Office 2019", r"C:\o\office.exe"),
            app("Google Maps", r"C:\m\maps.exe"),
            app("Kingsoft Word", r"C:\k\wps.exe"),
            entry(
                "Discord",
                "com.squirrel.Discord.Discord",
                r"C:\D\Update.exe",
                "--processStart Discord.exe",
            )
            .unwrap(),
        ]);
        for query in [
            "steam",
            "Office 2016",
            "slack",
            "google photos",
            "google calendar",
            "apple music",
            "update",
            "",
            "!?",
        ] {
            assert!(index.find(query).is_err(), "{query}: {}", found(&index, query));
        }
        // Not Kingsoft's: the maker was named.
        assert!(index.find("microsoft word").is_err());
        assert_eq!(found(&index, "word"), "Kingsoft Word", "the only Word there is");
        assert_eq!(found(&index, "google maps"), "Google Maps");
        assert_eq!(found(&index, "microsoft maps"), "Maps");
        // A command line is a name like any other: nothing is called that.
        for line in [
            "cmd /c del x",
            "notepad C:\\secret.txt",
            "powershell -enc AAAA",
            "calc & shutdown /s",
            "..\\evil",
        ] {
            assert!(index.find(line).is_err(), "{line}: {}", found(&index, line));
        }
    }

    #[test]
    fn a_site_is_an_app_only_under_its_own_name() {
        let names = [
            "YouTube Music",
            "GitHub Desktop",
            "Google Chrome",
            "Amazon Music",
            "Outlook 2016",
            "Microsoft Teams (work or school)",
            "WhatsApp",
            "Telegram Desktop",
            "Spotify",
            "X-Plane 12",
        ];
        let index = index(names.iter().map(|n| app(n, &format!(r"C:\{n}\{n}.exe"))).collect());
        for site in [
            "YouTube",
            "you tube",
            "the YouTube app",
            "youtub",
            "GitHub",
            "Google",
            "amazon",
            "X",
            "wiki",
            "Gmail",
        ] {
            assert!(index.find(site).is_err(), "{site}: {}", found(&index, site));
        }
        assert_eq!(index.find("YouTube").unwrap_err(), vec!["YouTube Music"]);
        for (name, app) in [
            ("youtube music", "YouTube Music"),
            ("github desktop", "GitHub Desktop"),
            ("outlook", "Outlook 2016"),
            ("teams", "Microsoft Teams (work or school)"),
            ("microsoft teams", "Microsoft Teams (work or school)"),
            ("WhatsApp Web", "WhatsApp"),
            ("whats app", "WhatsApp"),
            ("telegram", "Telegram Desktop"),
            ("spotfy", "Spotify"),
            ("chrome", "Google Chrome"),
        ] {
            assert_eq!(found(&index, name), app, "{name}");
        }
    }

    #[test]
    fn nothing_close_says_so_with_near_names() {
        let index = usual();
        let near = index.find("photo shop").unwrap_err();
        assert_eq!(near, vec!["Photos"], "near, but not it");
        let text = not_found(" photo shop ", &near);
        assert_eq!(
            text,
            "open_not_found: No app or folder named \"photo shop\". Similar names: Photos"
        );
        let near = index.find("paint studio").unwrap_err();
        assert!(near.len() <= 3 && near.contains(&"Paint".to_string()), "{near:?}");
        assert_eq!(index.find("qqqqqq").unwrap_err(), Vec::<String>::new());
        assert_eq!(not_found("qq", &[]), "open_not_found: No app or folder named \"qq\"");
        assert!(not_found(&"x".repeat(500), &[]).len() < 120, "a long name is cut");
    }

    #[test]
    fn only_apps_of_the_start_menu_are_listed() {
        for (name, id, target, arguments) in [
            ("Uninstall Git", "{GUID}\\Git\\unins000.exe", r"C:\Git\unins000.exe", ""),
            ("Foo", "Foo.Remove", r"C:\Foo\uninstall.exe", ""),
            (
                "Uninstall Foo",
                "Foo.Remove",
                r"C:\Windows\System32\msiexec.exe",
                "/x {1}",
            ),
            ("Remove Foo", "Foo.Remove", r"C:\Foo\remover.exe", ""),
            ("Foo deinstallieren", "Foo.X", r"C:\Foo\setup.exe", ""),
            ("Foo Help", "{GUID}\\Foo\\foo.chm", r"C:\Foo\foo.chm", ""),
            ("Foo Help", "Foo.Help", r"C:\Windows\hh.exe", "foo.chm"),
            ("Foo Manual", "{GUID}\\Foo\\manual.pdf", r"C:\Foo\manual.pdf", ""),
            ("Foo Readme", "Foo.R", r"C:\Foo\view.exe", "readme"),
            ("Read Me First", "{GUID}\\Foo\\first.exe", r"C:\Foo\first.exe", ""),
            ("Release Notes", "{GUID}\\Foo\\notes.html", r"C:\Foo\notes.html", ""),
            ("Foo on the web", "https://example.org/", "https://example.org/", ""),
            ("Foo website", "{GUID}\\Foo\\foo.url", r"C:\Foo\foo.url", ""),
            ("Foo mail", "mail", "mailto://x", ""),
            ("", "Foo", r"C:\Foo\foo.exe", ""),
            ("Foo", "", r"C:\Foo\foo.exe", ""),
        ] {
            assert!(entry(name, id, target, arguments).is_none(), "{name} {target}");
        }
        for (name, id, target) in [
            ("Get Help", "Microsoft.GetHelp_8wekyb3d8bbwe!App", ""),
            ("Notepad", "{GUID}\\notepad.exe", r"C:\Windows\System32\notepad.exe"),
            (
                "Services",
                "Microsoft.AutoGenerated.{1}",
                r"C:\Windows\System32\services.msc",
            ),
            ("Dota 2", "steam://rungameid/570", "steam://rungameid/570"),
            ("File Explorer", EXPLORER, "::{52205FD8-5DFB-447D-801A-D0B52F2E83E1}"),
            ("Unity", "Unity", r"C:\Unity\Unity.exe"),
        ] {
            assert!(entry(name, id, target, "").is_some(), "{name}");
        }
    }

    #[test]
    fn an_entry_says_whether_its_program_is_its_own() {
        let notepad = entry("Notepad", "x", r"C:\Windows\System32\notepad.exe", "").unwrap();
        assert!(!notepad.shares_program() && !notepad.place);
        for (target, arguments) in [
            (r"C:\Windows\System32\cmd.exe", ""),
            (r"C:\Windows\System32\CMD.EXE", "/k vars.bat"),
            (r"C:\Windows\System32\services.msc", ""),
            (r"C:\Chrome\chrome_proxy.exe", "--app-id=abc"),
        ] {
            assert!(entry("x", "x", target, arguments).unwrap().shares_program(), "{target}");
        }
        let explorer = entry("File Explorer", EXPLORER, "::{52205FD8}", "").unwrap();
        assert!(explorer.place && explorer.is_explorer() && explorer.program.is_none());
        assert!(
            entry("Control Panel", "Microsoft.Windows.ControlPanel", "::{26EE}", "")
                .unwrap()
                .place
        );
    }

    #[test]
    fn parts_of_windows_answer_to_their_english_names() {
        let german = vec![
            entry("Einstellungen", SETTINGS, "", "").unwrap(),
            entry("Editor", "{S}\\notepad.exe", r"C:\Windows\System32\notepad.exe", "").unwrap(),
            entry(
                "Eingabeaufforderung",
                "{S}\\cmd.exe",
                r"C:\Windows\System32\cmd.exe",
                "",
            )
            .unwrap(),
            entry(
                "Entwicklerkonsole",
                "Dev.Console",
                r"C:\Windows\System32\cmd.exe",
                "/k vars.bat",
            )
            .unwrap(),
            entry("Ausschneiden und skizzieren", PARTS[10].1, "", "").unwrap(),
        ];
        let mut apps = german.clone();
        add_windows_parts(&mut apps, r"C:\Windows", &|f| {
            f.ends_with("mspaint.exe") || f.ends_with("cmd.exe")
        });
        assert_eq!(
            apps.len(),
            german.len() + 1,
            "only Paint was missing and is on the disk: {apps:?}"
        );
        let index = Index::new(apps);
        assert_eq!(found(&index, "settings"), "Einstellungen");
        assert_eq!(found(&index, "notepad"), "Editor");
        assert_eq!(
            found(&index, "command prompt"),
            "Eingabeaufforderung",
            "not the one with arguments"
        );
        assert_eq!(found(&index, "snipping tool"), "Ausschneiden und skizzieren");
        let paint = index.find("paint").unwrap();
        assert_eq!(paint.start, Start::File(r"C:\Windows\System32\mspaint.exe".into()));
        assert!(index.find("camera").is_err(), "not installed, not invented");

        // Nothing is renamed or doubled where the names are there already.
        let mut apps = windows();
        add_windows_parts(&mut apps, r"C:\Windows", &|_| true);
        assert!(apps.iter().all(|a| a.also.is_empty()), "{apps:?}");
        assert_eq!(apps.len(), windows().len());
        assert_eq!(found(&Index::new(apps), "snip & sketch"), "Snip & Sketch");
    }

    #[test]
    fn the_browser_is_the_default_one() {
        let path = r"C:\Program Files\Google\Chrome\Application\chrome.exe";
        let mut apps = vec![
            entry("Some Site", "Chrome._crx_x", path, "--app-id=x").unwrap(),
            app("Google Chrome", path),
            app("Firefox", r"C:\Program Files\Mozilla Firefox\firefox.exe"),
        ];
        // Brave's own entry has an argument that only says where it was clicked.
        let mut brave = vec![entry("Brave", "Brave", r"C:\Brave\brave.exe", "--source-shortcut-location=1").unwrap()];
        name_default_browser(&mut brave, Some(r"C:\Brave\brave.exe"), Some("brave"));
        assert_eq!(found(&Index::new(brave), "the browser"), "Brave");
        name_default_browser(&mut apps, Some(&path.to_uppercase()), None);
        let index = Index::new(apps);
        for query in [
            "browser",
            "the browser",
            "my web browser",
            "internet",
            "default browser",
        ] {
            assert_eq!(found(&index, query), "Google Chrome", "{query}");
        }
        assert_eq!(found(&index, "firefox browser"), "Firefox");
    }

    #[test]
    fn folders_by_their_plain_names() {
        for (name, folder) in [
            ("Downloads", Folder::Downloads),
            ("downloads folder", Folder::Downloads),
            ("my downloads folder", Folder::Downloads),
            ("the documents", Folder::Documents),
            ("My Documents", Folder::Documents),
            ("desktop", Folder::Desktop),
            ("home", Folder::Home),
            ("Home folder", Folder::Home),
            ("pictures", Folder::Pictures),
            ("music", Folder::Music),
            ("videos", Folder::Videos),
            ("Recycle Bin", Folder::RecycleBin),
            ("trash", Folder::RecycleBin),
            ("This PC", Folder::ThisPc),
            ("my computer", Folder::ThisPc),
            ("my pc", Folder::ThisPc),
        ] {
            assert_eq!(known_folder(name), Some(folder), "{name}");
        }
        for name in [
            "photos",
            "download manager",
            "music player",
            "folder",
            "my",
            "",
            "documents and settings",
        ] {
            assert_eq!(known_folder(name), None, "{name}");
        }
    }

    #[test]
    fn a_path_is_a_folder_on_a_drive_of_this_computer() {
        let path = |name: &str| folder_path(name, r"C:\Users\me");
        for (name, want) in [
            (r"C:\Projects\a b", r"C:\Projects\a b"),
            ("c:/Projects", r"c:\Projects"),
            ("D:", r"D:\"),
            (r"D:\", r"D:\"),
            ("~", r"C:\Users\me"),
            ("~/Downloads/new", r"C:\Users\me\Downloads\new"),
            (r"~\Music", r"C:\Users\me\Music"),
            ("the d drive", r"D:\"),
            ("drive e", r"E:\"),
        ] {
            assert_eq!(path(name), Some(Ok(want.into())), "{name}");
        }
        for name in [
            r"\\server\share",
            "//server/share",
            r"\\?\C:\x",
            r"\\.\pipe\x",
            "/Applications",
            r"\Windows",
        ] {
            assert!(
                path(name).unwrap().unwrap_err().starts_with("open_not_found: "),
                "{name}"
            );
        }
        for name in ["Notepad", "google drive", "flash drive", "C", "c:notes", "~me", ""] {
            assert_eq!(path(name), None, "{name}");
        }
    }

    #[test]
    fn running_programs_have_the_names_people_use() {
        let name = |image: &str, description, product| shown_name(image, None, Some(description), Some(product));
        for (image, description, product, want) in [
            (r"C:\G\chrome.exe", "Google Chrome", "Google Chrome", "Google Chrome"),
            (r"C:\M\msedge.exe", "Microsoft Edge", "Microsoft Edge", "Microsoft Edge"),
            (r"C:\F\firefox.exe", "Firefox", "Firefox", "Firefox"),
            (
                r"C:\Windows\System32\notepad.exe",
                "Notepad",
                "Microsoft® Windows® Operating System",
                "Notepad",
            ),
            (r"C:\Windows\explorer.exe", "Windows Explorer", "", "File Explorer"),
            (
                r"C:\WINDOWS\system32\cmd.exe",
                "Windows Command Processor",
                "",
                "Command Prompt",
            ),
            (
                r"C:\Tools\cmd.exe",
                "Windows Command Processor",
                "",
                "Windows Command Processor",
            ),
            (
                r"C:\N\notepad++.exe",
                "Notepad++ : a free (GNU) source code editor",
                "Notepad++",
                "Notepad++",
            ),
            (
                r"C:\P\putty.exe",
                "SSH, Telnet, Rlogin, and SUPDUP client",
                "PuTTY suite",
                "PuTTY suite",
            ),
            (r"C:\E\MyTool.exe", "Electron", "Electron", "MyTool"),
            (r"C:\E\tool.exe", "TODO: <File description>", "", "Tool"),
            (r"C:\E\game.exe", "", "", "Game"),
            (r"C:\S\skype.exe", "Skype™", "", "Skype"),
            (r"C:\S\x.exe", "x.exe", "The X", "The X"),
        ] {
            assert_eq!(name(image, description, product), want, "{image} {description}");
        }
        assert_eq!(
            shown_name(r"C:\W\CalculatorApp.exe", Some("Calculator"), Some("x"), None),
            "Calculator"
        );
        assert_eq!(exe_name(r"C:\Windows\System32\NOTEPAD.EXE"), "notepad");
        assert_eq!(exe_name("a.b.exe"), "a.b");
    }
}
