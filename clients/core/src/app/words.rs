//! What the user reads: steps in plain words, and problems in two sizes (a
//! line for the companion, the whole reason for the card).

use serde_json::Value;

use crate::lines::{self, Line, SystemAction, WindowMove};

/// The companion's line, in characters.
pub const SHORT: usize = 40;

/// `text` on one line within `limit` characters: whole words, then "…".
pub fn fit(text: &str, limit: usize) -> String {
    let one = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if one.chars().count() <= limit {
        return one;
    }
    let mut out = String::new();
    for word in one.split(' ') {
        let more = if out.is_empty() { 0 } else { out.chars().count() + 1 };
        if more + word.chars().count() > limit - 1 {
            break;
        }
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(word);
    }
    if out.is_empty() {
        out = one.chars().take(limit - 1).collect();
    }
    let kept = out.trim_end_matches([',', ';', ':', '-', '.']).len();
    out.truncate(kept);
    out + "…"
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Error,
    Warn,
    Info,
}

impl Kind {
    pub fn as_str(self) -> &'static str {
        match self {
            Kind::Error => "error",
            Kind::Warn => "warn",
            Kind::Info => "info",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notice {
    pub kind: Kind,
    pub short: String,
    pub full: String,
    /// `model`, `voice`, `privacy`, `safety`, `retry` or empty.
    pub action: &'static str,
}

impl Notice {
    pub fn new(kind: Kind, short: &str, full: impl Into<String>, action: &'static str) -> Notice {
        Notice {
            kind,
            short: fit(short, SHORT),
            full: full.into(),
            action,
        }
    }
}

/// An `error` event of the brain. `local`: the planner runs on this computer,
/// so a key, quota or network is never the reason.
pub fn brain_error(code: &str, message: &str, local: bool) -> Notice {
    let msg = message.trim();
    let lower = msg.to_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| lower.contains(w));
    let model: Option<(&str, &str, &str)> = if has(&["not found", "no such model", "pull"]) && local {
        Some((
            "That model is not installed",
            "Download it or pick another one in Settings > Model.",
            "model",
        ))
    } else if has(&["timed out", "took longer", "timeout"]) {
        let step = if local {
            "Try a shorter request, close some programs, or pick a smaller model in Settings > Model."
        } else {
            "Try again, or pick a faster model in Settings > Model."
        };
        Some(("The model took too long", step, "model"))
    } else if local && has(&["connect", "refused", "unreachable"]) {
        Some((
            "Ollama is not running",
            "Freefall starts it again by itself. If this stays, open Settings > Model.",
            "model",
        ))
    } else if local && has(&["memory"]) {
        Some((
            "Not enough memory for the model",
            "Close some programs, or pick a smaller model in Settings > Model.",
            "model",
        ))
    } else if has(&["401", "403", "api key", "unauthorized"]) {
        Some((
            "The model refused the key",
            "Enter the key again in Settings > Model.",
            "model",
        ))
    } else if has(&["429", "quota", "rate limit"]) {
        Some((
            "The model is busy or out of quota",
            "Wait a minute, or pick another model in Settings > Model.",
            "model",
        ))
    } else if has(&["connect", "network", "offline"]) {
        Some((
            "Could not reach the model",
            "Check the internet connection, then try again.",
            "retry",
        ))
    } else {
        None
    };
    let (short, action) = match code {
        "missing_key" => ("The model needs a key", "model"),
        "dry_run_only" => ("This model only runs in dry run", "safety"),
        "timeout" => ("Took too long, so I stopped", ""),
        "stuck" => ("Stuck on the same step, so I stopped", ""),
        "max_turns" => ("Ran out of steps before finishing", ""),
        "unverified" => ("Done, but I could not confirm it", ""),
        "instant" => ("That command did not run", ""),
        "steps" => ("I could not finish that", ""),
        "text" => ("Nothing to read here", ""),
        "insert" => ("Insert did not run", ""),
        "agent_acting" => ("Another agent is acting", ""),
        "audio_empty" => ("I heard nothing", "voice"),
        "audio_busy" => ("Still working out what you said", ""),
        "audio" => ("I could not hear that", "voice"),
        _ => model.map_or(("That did not work", ""), |m| (m.0, m.2)),
    };
    // A short message says it best itself.
    let short = if !msg.is_empty() && msg.chars().count() <= SHORT {
        msg
    } else {
        short
    };
    let mut full = if msg.is_empty() {
        short.to_string()
    } else {
        msg.to_string()
    };
    if let (Some((_, step, _)), false) = (model, OWN_WORDS.contains(&code))
        && !full.contains("Settings")
        && !full.contains(step)
    {
        if !full.ends_with(['.', '!', '?']) {
            full.push('.');
        }
        full = format!("{full} {step}");
    }
    let kind = if matches!(code, "unverified" | "audio_empty" | "audio_busy") {
        Kind::Warn
    } else {
        Kind::Error
    };
    Notice::new(kind, short, full, action)
}

/// Codes whose message already says what to do.
const OWN_WORDS: [&str; 12] = [
    "missing_key",
    "timeout",
    "stuck",
    "max_turns",
    "unverified",
    "instant",
    "steps",
    "text",
    "insert",
    "agent_acting",
    "audio",
    "audio_empty",
];

/// A line that did not run, in words. The code comes first in `error`.
pub fn refusal(error: &str) -> String {
    let (code, rest) = error.split_once(':').unwrap_or((error, ""));
    let rest = rest.trim();
    match code.trim() {
        "stale_target" => "The screen changed first".into(),
        "no_frame_mapping" => "The screen picture was too old".into(),
        "no_target_app" if rest.is_empty() => "No app to work in. Open or click one first".into(),
        "off_target_window" => "Another window is in the way".into(),
        "off_target_app" => "Private mode works in one app only".into(),
        "off_target_element" => "That is not part of this app".into(),
        "element_disabled" => "That button is switched off now".into(),
        "background_focus" => "It would have taken the keyboard from your window".into(),
        "open_not_found" if rest.is_empty() => "No app or folder by that name".into(),
        "open_scheme_refused" => "Only web and mail links are opened".into(),
        "open_invalid_url" => "That address does not work".into(),
        "open_timeout" => "It did not open in time".into(),
        "draw_secure_field" => "Never draws over a password field".into(),
        "bad_command" | "open_failed" | "open_not_found" | "no_target_app" | "input" | "uia" if !rest.is_empty() => {
            let mut c = rest.chars();
            c.next()
                .map(|f| f.to_uppercase().collect::<String>() + c.as_str())
                .unwrap_or_default()
        }
        _ => fit(error, 120),
    }
}

/// `“text”`, shortened.
fn quote(text: &str) -> String {
    format!("“{}”", fit(text, 40))
}

/// The name an element line acted on, from its result.
fn element(observed: Option<&Value>) -> Option<String> {
    let e = observed?.get("element")?;
    ["title", "label"]
        .iter()
        .find_map(|k| e.get(k)?.as_str().filter(|s| !s.trim().is_empty()))
        .map(str::to_string)
}

/// What a line does, while it runs ("Opening Notepad") and after it ran
/// ("Opened Notepad"). None: nothing the user needs to see.
pub fn step(line: &str, done: bool, observed: Option<&Value>) -> Option<String> {
    let pick = |now: &str, then: &str| if done { then.to_string() } else { now.to_string() };
    if done && let Some(text) = observed.and_then(|o| o.get("text")).and_then(Value::as_str) {
        return Some(text.to_string());
    }
    let named = element(observed).map(|n| format!(" {}", quote(&n))).unwrap_or_default();
    Some(match lines::parse(line).ok()? {
        Line::Open { target } => {
            let name = observed.and_then(|o| o.get("opened_app")).and_then(Value::as_str);
            let name = name.unwrap_or(&target);
            let name = name
                .trim_start_matches("https://")
                .trim_start_matches("http://")
                .trim_end_matches('/');
            format!("{} {}", pick("Opening", "Opened"), fit(name, 50))
        }
        Line::Type { text } | Line::TypeElement { text, .. } => {
            // A place for a file: the part a person knows.
            let shown = text.strip_prefix("%USERPROFILE%\\").unwrap_or(&text);
            format!("{} {}", pick("Typing", "Typed"), quote(shown))
        }
        Line::Click { count: 2, .. } | Line::Double { .. } => pick("Double-clicking", "Double-clicked"),
        Line::Click { .. } => pick("Clicking", "Clicked"),
        Line::PressElement { .. } => pick("Pressing", "Pressed") + &named,
        Line::FocusElement { .. } => pick("Going to", "Went to") + if named.is_empty() { " a field" } else { &named },
        Line::Press { keys } => format!("{} {}", pick("Pressing", "Pressed"), chord(&keys)),
        Line::Hold { key } => format!("{} {}", pick("Holding", "Held"), chord(&[key])),
        Line::Release { .. } => pick("Letting go", "Let go"),
        Line::Scroll { dy, .. } if dy < 0 => pick("Scrolling up", "Scrolled up"),
        Line::Scroll { .. } => pick("Scrolling", "Scrolled"),
        Line::Drag { .. } => pick("Dragging", "Dragged"),
        Line::Move { .. } => pick("Moving the pointer", "Moved the pointer"),
        Line::Copy => pick("Copying a picture", "Copied a picture"),
        Line::System { action } => system(&action, done),
        Line::Wait { ms } if ms >= 1_000 => format!("{} {} s", pick("Waiting", "Waited"), ms / 1_000),
        Line::Wait { .. } | Line::Draw { .. } | Line::NoInput { .. } => return None,
    })
}

fn chord(keys: &[String]) -> String {
    keys.iter()
        .map(|k| match k.as_str() {
            "control" | "ctrl" => "Ctrl".to_string(),
            "cmd" | "win" => "Win".into(),
            "option" | "alt" => "Alt".into(),
            "return" => "Enter".into(),
            k if k.chars().count() == 1 => k.to_uppercase(),
            k => {
                let mut c = k.chars();
                c.next()
                    .map(|f| f.to_uppercase().collect::<String>() + c.as_str())
                    .unwrap_or_default()
            }
        })
        .collect::<Vec<_>>()
        .join("+")
}

fn system(action: &SystemAction, done: bool) -> String {
    let (now, then) = match action {
        SystemAction::Volume(_) => ("Changing the volume", "Changed the volume"),
        SystemAction::Mute(_) => ("Muting", "Changed the sound"),
        SystemAction::Brightness(_) => ("Changing the brightness", "Changed the brightness"),
        SystemAction::Media(_) => ("Controlling the music", "Sent to the player"),
        SystemAction::Window(WindowMove::Close) => ("Closing the window", "Closed the window"),
        SystemAction::Window(WindowMove::Next) => ("Switching windows", "Switched windows"),
        SystemAction::Window(WindowMove::Screenshot) => ("Taking a screenshot", "Took a screenshot"),
        SystemAction::Window(_) => ("Moving the window", "Moved the window"),
        SystemAction::ShowDesktop => ("Showing the desktop", "Showed the desktop"),
        SystemAction::Screenshot => ("Taking a screenshot", "Took a screenshot"),
        SystemAction::Lock => ("Locking the computer", "Locked the computer"),
        SystemAction::Sleep => ("Going to sleep", "Went to sleep"),
        SystemAction::Restart => ("Restarting", "Restarting"),
        SystemAction::ShutDown => ("Shutting down", "Shutting down"),
        SystemAction::SignOut => ("Signing out", "Signing out"),
        SystemAction::Timer { .. } => ("Setting a timer", "Set a timer"),
        SystemAction::TimerCancel => ("Cancelling the timer", "Cancelled the timer"),
        SystemAction::Battery => ("Checking the battery", "Checked the battery"),
        SystemAction::Theme { dark: true } => ("Turning on dark mode", "Dark mode is on"),
        SystemAction::Theme { dark: false } => ("Turning on light mode", "Light mode is on"),
    };
    if done { then } else { now }.into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn short_lines_keep_whole_words() {
        assert_eq!(fit("Opened  Notepad\n", 40), "Opened Notepad");
        assert_eq!(
            fit("The quick brown fox jumps over the lazy dog, twice", 40),
            "The quick brown fox jumps over the lazy…"
        );
        assert_eq!(fit("one two, three", 9), "one two…");
        assert_eq!(fit(&"x".repeat(50), 10), "xxxxxxxxx…");
        assert!(fit("ééééé ééééé ééééé", 8).chars().count() <= 8);
    }

    #[test]
    fn steps_read_like_a_person_wrote_them() {
        let now = |l: &str| step(l, false, None);
        let did = |l: &str, o: Value| step(l, true, Some(&o)).unwrap();
        assert_eq!(now(r#"open "notepad""#).unwrap(), "Opening notepad");
        assert_eq!(
            did(r#"open "notepad""#, json!({"opened_app": "Notepad"})),
            "Opened Notepad"
        );
        assert_eq!(did(r#"open "https://youtube.com/""#, json!({})), "Opened youtube.com");
        assert_eq!(did(r#"type "hello""#, json!({})), "Typed “hello”");
        assert_eq!(
            did(r#"type "%USERPROFILE%\\Desktop\\plan""#, json!({})),
            "Typed “Desktop\\plan”"
        );
        assert_eq!(did("press control+shift+t", json!({})), "Pressed Ctrl+Shift+T");
        assert_eq!(did("press return", json!({})), "Pressed Enter");
        assert_eq!(
            did("press #3", json!({"element": {"role": "button", "title": "Save"}})),
            "Pressed “Save”"
        );
        assert_eq!(
            did("system volume set 40", json!({"text": "Volume 40 %"})),
            "Volume 40 %"
        );
        assert_eq!(now("system window close").unwrap(), "Closing the window");
        assert_eq!(now("wait 200"), None);
        assert_eq!(now("say \"hi\""), None);
    }

    #[test]
    fn problems_say_what_to_do_in_words_that_fit_the_model() {
        let n = brain_error(
            "task",
            "Task failed: ReadTimeout while asking the model for the next step",
            true,
        );
        assert_eq!((n.short.as_str(), n.action), ("The model took too long", "model"));
        assert!(n.full.contains("smaller model"), "{}", n.full);
        let n = brain_error(
            "task",
            "Task failed: ConnectError: all connection attempts failed here",
            true,
        );
        assert_eq!(n.short, "Ollama is not running");
        let n = brain_error("task", "HTTP 401 from the provider: invalid api key was given", false);
        assert_eq!(n.short, "The model refused the key");
        let n = brain_error("audio", "No speech heard", true);
        assert_eq!(
            (n.short.as_str(), n.full.as_str()),
            ("No speech heard", "No speech heard")
        );
        for code in ["timeout", "stuck", "max_turns", "nobody_knows"] {
            let n = brain_error(code, &"long words ".repeat(20), true);
            assert!(n.short.chars().count() <= SHORT, "{code}: {}", n.short);
        }
    }

    #[test]
    fn refusals_never_show_a_bare_code() {
        assert_eq!(refusal("stale_target"), "The screen changed first");
        assert_eq!(
            refusal("open_not_found: No app or folder named \"X\""),
            "No app or folder named \"X\""
        );
        assert_eq!(refusal("bad_command: the field is read-only"), "The field is read-only");
        assert_eq!(refusal("no_target_app: Word was closed"), "Word was closed");
    }
}
