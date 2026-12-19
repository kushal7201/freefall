//! The app's settings as `configure` brings them (clients/windows/APP.md).
//! Read one key at a time: a damaged or newer settings file costs the user
//! one setting, never all of them.

use std::time::Duration;

use serde_json::Value;

use crate::protocol::{DEFAULT_BRAIN_URL, Mode};
use crate::transport::loopback_addr;

#[derive(Debug, Clone, PartialEq)]
pub struct Settings {
    pub mode: Mode,
    /// Private mode: only `private_app` is captured, read and acted in.
    pub private: bool,
    /// Executable name without `.exe`.
    pub private_app: String,
    /// `vendor:model`; empty: the engine picks an installed local model.
    pub provider: String,
    pub stt: String,
    pub stt_language: String,
    pub live_provider: String,
    /// Hands-free acts on a request without its name, too.
    pub live_nameless: bool,
    pub speak: bool,
    pub confirmations: bool,
    pub countdown: Duration,
    pub drive_allowed: bool,
    /// An app that is opened comes to the front, unless the user goes on
    /// working elsewhere.
    pub raise_apps: bool,
    pub draw: bool,
    pub draw_visible: bool,
    pub memory: bool,
    pub microphone: String,
    /// Pointer drift is not a takeover.
    pub assistive: bool,
    pub talk_key: String,
    pub open_key: String,
    pub stop_key: String,
    pub brain_url: String,
    pub start_brain: bool,
    pub start_ollama: bool,
    pub ollama_dir: String,
    /// Recipients accepted so far; None before the first yes.
    pub consent: Option<Vec<String>>,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            mode: Mode::Background,
            private: false,
            private_app: String::new(),
            provider: String::new(),
            stt: String::new(),
            stt_language: String::new(),
            live_provider: "local".into(),
            live_nameless: false,
            speak: false,
            confirmations: true,
            countdown: Duration::from_secs(15),
            drive_allowed: false,
            raise_apps: true,
            draw: true,
            draw_visible: true,
            memory: true,
            microphone: String::new(),
            assistive: false,
            talk_key: "ctrl+win".into(),
            open_key: "ctrl+alt+space".into(),
            stop_key: String::new(),
            brain_url: DEFAULT_BRAIN_URL.into(),
            start_brain: true,
            start_ollama: true,
            ollama_dir: String::new(),
            consent: None,
        }
    }
}

/// What a change of settings needs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Change {
    /// The brain's process starts again.
    pub brain: bool,
    /// The session with the brain opens again.
    pub session: bool,
    /// The talk, open and stop keys.
    pub keys: bool,
    pub memory: bool,
}

impl Settings {
    /// Missing, damaged and unknown keys take the default.
    pub fn read(v: &Value) -> Settings {
        let d = Settings::default();
        let text = |key: &str, default: &str| {
            let s = v.get(key).and_then(Value::as_str).unwrap_or(default).trim();
            s.chars().filter(|c| !c.is_control()).take(400).collect::<String>()
        };
        let yes = |key: &str, default: bool| v.get(key).and_then(Value::as_bool).unwrap_or(default);
        let seconds = v
            .get("countdown")
            .and_then(Value::as_f64)
            .unwrap_or(d.countdown.as_secs_f64());
        let consent = v.get("consent").and_then(Value::as_array).map(|names| {
            names
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect::<Vec<_>>()
        });
        let drive_allowed = yes("drive_allowed", false);
        let mode = Mode::parse(&text("mode", "")).unwrap_or(d.mode);
        Settings {
            // Drive needs its own yes, whatever the mode says.
            mode: match mode {
                Mode::Drive if !drive_allowed => Mode::Background,
                mode => mode,
            },
            private: text("capture", "screen") == "app",
            private_app: exe(&text("private_app", "")),
            provider: text("provider", ""),
            stt: text("stt", ""),
            stt_language: text("stt_language", ""),
            live_provider: Some(text("live_provider", ""))
                .filter(|s| !s.is_empty())
                .unwrap_or(d.live_provider),
            live_nameless: yes("live_nameless", d.live_nameless),
            speak: yes("speak", d.speak),
            confirmations: yes("confirmations", d.confirmations),
            countdown: Duration::from_secs_f64(if seconds.is_finite() {
                seconds.clamp(3.0, 60.0)
            } else {
                15.0
            }),
            drive_allowed,
            raise_apps: yes("raise_apps", d.raise_apps),
            draw: yes("draw", d.draw),
            draw_visible: yes("draw_visible", d.draw_visible),
            memory: yes("memory", d.memory),
            microphone: text("microphone", ""),
            assistive: text("pointer_tolerance", "standard") == "assistive",
            talk_key: Some(text("talk_key", ""))
                .filter(|s| !s.is_empty())
                .unwrap_or(d.talk_key),
            open_key: text("open_key", &d.open_key),
            stop_key: text("stop_key", ""),
            brain_url: Some(text("brain_url", ""))
                .filter(|u| loopback_addr(u).is_ok())
                .unwrap_or(d.brain_url),
            start_brain: yes("start_brain", d.start_brain),
            start_ollama: yes("start_ollama", d.start_ollama),
            ollama_dir: text("ollama_dir", ""),
            consent,
        }
    }

    pub fn change(&self, to: &Settings) -> Change {
        let brain = |s: &Settings| {
            (
                s.provider.clone(),
                s.stt.clone(),
                s.stt_language.clone(),
                s.live_provider.clone(),
                s.brain_url.clone(),
                s.start_brain,
                s.start_ollama,
                s.ollama_dir.clone(),
            )
        };
        let session = |s: &Settings| {
            (
                s.mode,
                s.private,
                if s.private {
                    s.private_app.clone()
                } else {
                    String::new()
                },
                s.confirmations,
                s.drive_allowed,
                s.raise_apps,
                s.draw,
                s.draw_visible,
            )
        };
        let keys = |s: &Settings| (s.talk_key.clone(), s.open_key.clone(), s.stop_key.clone());
        Change {
            brain: brain(self) != brain(to),
            session: session(self) != session(to),
            keys: keys(self) != keys(to),
            memory: self.memory != to.memory,
        }
    }
}

/// `Notepad.exe` and `notepad` name the same app.
fn exe(name: &str) -> String {
    let lower = name.to_lowercase();
    match lower.strip_suffix(".exe") {
        Some(_) => name[..name.len() - 4].to_string(),
        None => name.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn missing_and_damaged_keys_take_their_default_and_nothing_else_does() {
        assert_eq!(Settings::read(&json!({})), Settings::default());
        assert_eq!(Settings::read(&json!("not settings")), Settings::default());
        let s = Settings::read(&json!({
            "mode": "sideways", "countdown": "soon", "draw": "yes", "consent": 4, "brain_url": "ws://evil.example/v1/session",
            "memory": false, "private_app": "Notepad.EXE", "capture": "app", "from_the_future": [1],
        }));
        assert_eq!(
            s,
            Settings {
                memory: false,
                private: true,
                private_app: "Notepad".into(),
                ..Settings::default()
            }
        );
    }

    #[test]
    fn drive_needs_its_own_yes() {
        let mode = |v| Settings::read(&v).mode;
        assert_eq!(mode(json!({"mode": "drive"})), Mode::Background);
        assert_eq!(mode(json!({"mode": "drive", "drive_allowed": true})), Mode::Drive);
    }

    #[test]
    fn a_confirmation_never_waits_forever_or_flashes_by() {
        let wait = |v| Settings::read(&json!({ "countdown": v })).countdown.as_secs();
        assert_eq!((wait(0), wait(20), wait(900)), (3, 20, 60));
    }

    #[test]
    fn before_the_first_yes_there_is_no_consent() {
        assert_eq!(Settings::read(&json!({"consent": null})).consent, None);
        assert_eq!(Settings::read(&json!({"consent": []})).consent, Some(vec![]));
    }

    #[test]
    fn only_what_a_change_touches_starts_again() {
        let a = Settings::default();
        let with = |f: fn(&mut Settings)| {
            let mut b = a.clone();
            f(&mut b);
            a.change(&b)
        };
        assert_eq!(with(|_| {}), Change::default());
        assert!(with(|s| s.provider = "ollama:x".into()).brain);
        assert!(with(|s| s.mode = Mode::Guide).session);
        assert!(with(|s| s.talk_key = "f8".into()).keys);
        let quiet = with(|s| s.private_app = "word".into());
        assert_eq!(quiet, Change::default(), "no Private mode, no new session");
        let soft = with(|s| s.countdown = Duration::from_secs(5));
        assert_eq!(soft, Change::default());
    }
}
