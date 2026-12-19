//! What the app keeps on this computer between runs: a short memory of recent
//! tasks and stated preferences, and the history of tasks. Two small files in
//! the app's data folder. The memory leaves the computer only inside the
//! prompt of the model the user picked; the history never does.

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

pub const MAX_TASKS: usize = 12;
pub const MAX_PREFERENCES: usize = 12;
const MAX_ENTRY: usize = 200;
/// The brain takes 2,000 characters; a small model is better off with less.
pub const MAX_CONTEXT: usize = 1_500;
pub const MAX_HISTORY: usize = 200;

pub fn now() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0.0, |d| d.as_secs_f64())
}

/// Read a file of this module; a missing or damaged one is an empty start. A
/// damaged one is kept next to it, so nothing is lost without a trace.
fn load<T: DeserializeOwned + Default>(path: &Path) -> T {
    let Ok(text) = std::fs::read_to_string(path) else {
        return T::default();
    };
    serde_json::from_str(&text).unwrap_or_else(|_| {
        let _ = std::fs::rename(path, path.with_extension("damaged.json"));
        T::default()
    })
}

/// Write it whole or not at all: a crash in between leaves the old file.
fn save(path: &Path, data: &impl Serialize) -> Result<(), String> {
    let failed = |e: std::io::Error| format!("cannot write {}: {e}", path.display());
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(failed)?;
    }
    let tmp = path.with_extension("tmp");
    let text = serde_json::to_string_pretty(data).map_err(|e| e.to_string())?;
    std::fs::write(&tmp, text).map_err(failed)?;
    std::fs::rename(&tmp, path).map_err(failed)
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Entry {
    pub text: String,
    /// Unix seconds.
    pub at: f64,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default)]
#[serde(default)]
struct Remembered {
    tasks: Vec<Entry>,
    preferences: Vec<Entry>,
}

pub struct Memory {
    path: PathBuf,
    has: Remembered,
}

impl Memory {
    pub fn open(dir: &Path) -> Memory {
        let path = dir.join("memory.json");
        Memory { has: load(&path), path }
    }

    pub fn tasks(&self) -> &[Entry] {
        &self.has.tasks
    }
    pub fn preferences(&self) -> &[Entry] {
        &self.has.preferences
    }

    /// A task the user asked for, and the preference it states, if any.
    pub fn record(&mut self, task: &str, at: f64) -> Result<(), String> {
        let Some(text) = clean(task) else { return Ok(()) };
        put(&mut self.has.tasks, Entry { text, at }, MAX_TASKS);
        if let Some(text) = stated_preference(task).and_then(|p| clean(&p)) {
            put(&mut self.has.preferences, Entry { text, at }, MAX_PREFERENCES);
        }
        save(&self.path, &self.has)
    }

    pub fn clear(&mut self) -> Result<(), String> {
        self.has = Remembered::default();
        match std::fs::remove_file(&self.path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                Err(format!("cannot delete {}: {e}", self.path.display()))
            }
            _ => Ok(()),
        }
    }

    /// What the planner gets; empty when there is nothing.
    pub fn context(&self) -> String {
        let join = |list: &[Entry]| list.iter().map(|e| e.text.as_str()).collect::<Vec<_>>().join(" | ");
        let mut lines = Vec::new();
        if !self.has.preferences.is_empty() {
            lines.push(format!("Stated preferences: {}", join(&self.has.preferences)));
        }
        if !self.has.tasks.is_empty() {
            lines.push(format!("Recent tasks (newest first): {}", join(&self.has.tasks)));
        }
        lines.join("\n").chars().take(MAX_CONTEXT).collect()
    }
}

/// Newest first, each text once.
fn put(list: &mut Vec<Entry>, e: Entry, max: usize) {
    let lower = e.text.to_lowercase();
    list.retain(|old| old.text.to_lowercase() != lower);
    list.insert(0, e);
    list.truncate(max);
}

/// "Remember that I use Edge", "I prefer dark mode", "always reply in French".
fn stated_preference(text: &str) -> Option<String> {
    let t = text.trim();
    let after = |p: &str| {
        t.get(..p.len())
            .filter(|start| start.eq_ignore_ascii_case(p))
            .map(|_| t[p.len()..].trim().to_string())
    };
    for p in ["remember that ", "remember: ", "remember "] {
        if let Some(rest) = after(p) {
            // "remember to call Sam" is a thing to do, not a fact.
            return (!rest.to_lowercase().starts_with("to ")).then_some(rest);
        }
    }
    [
        "i prefer ",
        "i always ",
        "i never ",
        "i like ",
        "i use ",
        "call me ",
        "always ",
        "never ",
        "my name is ",
    ]
    .iter()
    .any(|p| after(p).is_some())
    .then(|| t.to_string())
}

/// One short line without anything that looks like a password or key.
fn clean(text: &str) -> Option<String> {
    let lower = text.to_lowercase();
    let words = ["password", "passcode", "api key", "secret", "token", "pin code", "cvv"];
    if words.iter().any(|w| lower.contains(w)) {
        return None;
    }
    let t = text
        .split_whitespace()
        .filter(|w| !looks_secret(w))
        .collect::<Vec<_>>()
        .join(" ");
    let t: String = t.chars().filter(|c| !c.is_control()).take(MAX_ENTRY).collect();
    (!t.is_empty()).then_some(t)
}

fn looks_secret(word: &str) -> bool {
    let w = word.trim_matches(|c: char| c.is_ascii_punctuation());
    w.chars().count() >= 20
        && w.chars().all(|c| c.is_ascii_alphanumeric() || "-_./+=".contains(c))
        && w.chars().any(|c| c.is_ascii_digit())
        && w.chars().any(|c| c.is_ascii_alphabetic())
        && !w.contains("://")
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Record {
    pub title: String,
    /// Unix seconds.
    pub at: f64,
    pub ms: u64,
    pub ok: bool,
    /// `user` or `model`.
    #[serde(default)]
    pub origin: String,
    #[serde(default)]
    pub note: String,
    #[serde(default)]
    pub mode: String,
}

pub struct History {
    path: PathBuf,
    has: Vec<Record>,
}

impl History {
    pub fn open(dir: &Path) -> History {
        let path = dir.join("history.json");
        let mut has: Vec<Record> = load(&path);
        has.truncate(MAX_HISTORY);
        History { path, has }
    }
    /// Newest first.
    pub fn records(&self) -> &[Record] {
        &self.has
    }
    pub fn add(&mut self, r: Record) -> Result<(), String> {
        self.has.insert(0, r);
        self.has.truncate(MAX_HISTORY);
        save(&self.path, &self.has)
    }
    pub fn clear(&mut self) -> Result<(), String> {
        self.has.clear();
        save(&self.path, &self.has)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Dir(PathBuf);
    impl Dir {
        fn new(name: &str) -> Dir {
            let d = std::env::temp_dir().join(format!("freefall-store-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&d);
            Dir(d)
        }
    }
    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn memory_keeps_recent_tasks_and_preferences_across_runs() {
        let d = Dir::new("memory");
        let mut m = Memory::open(&d.0);
        assert_eq!(m.context(), "");
        m.record("Open Notepad", 1.0).unwrap();
        m.record("remember that I use Edge", 2.0).unwrap();
        m.record("open notepad", 3.0).unwrap();
        let m = Memory::open(&d.0);
        assert_eq!(
            m.context(),
            "Stated preferences: I use Edge\nRecent tasks (newest first): open notepad | remember that I use Edge"
        );
        for i in 0..40 {
            Memory::open(&d.0)
                .record(&format!("I like {i} {}", "x".repeat(300)), 4.0)
                .unwrap();
        }
        let mut m = Memory::open(&d.0);
        assert_eq!((m.tasks().len(), m.preferences().len()), (MAX_TASKS, MAX_PREFERENCES));
        assert!(m.context().chars().count() <= MAX_CONTEXT);
        m.clear().unwrap();
        m.clear().unwrap();
        assert_eq!(Memory::open(&d.0).context(), "");
    }

    #[test]
    fn nothing_secret_is_remembered() {
        assert_eq!(clean("my password is hunter2"), None);
        assert_eq!(
            clean("use sk-proj-abcDEF123456789xyz0 for it"),
            Some("use for it".into())
        );
        assert_eq!(clean("  \n "), None);
        assert_eq!(
            clean("open supercalifragilisticexpialidocious"),
            Some("open supercalifragilisticexpialidocious".into())
        );
    }

    #[test]
    fn preferences_are_only_what_the_user_states() {
        assert_eq!(
            stated_preference("I prefer dark mode").as_deref(),
            Some("I prefer dark mode")
        );
        assert_eq!(stated_preference("Remember: milk").as_deref(), Some("milk"));
        assert_eq!(stated_preference("open the file I like"), None);
        assert_eq!(stated_preference("remember to buy milk"), None);
        assert_eq!(stated_preference("é"), None);
    }

    #[test]
    fn history_is_capped_and_a_damaged_file_starts_afresh() {
        let d = Dir::new("history");
        let r = |i: usize| Record {
            title: format!("task {i}"),
            at: i as f64,
            ms: 10,
            ok: true,
            origin: "user".into(),
            note: String::new(),
            mode: "background".into(),
        };
        let mut h = History::open(&d.0);
        for i in 0..MAX_HISTORY + 5 {
            h.add(r(i)).unwrap();
        }
        let h = History::open(&d.0);
        assert_eq!(h.records().len(), MAX_HISTORY);
        assert_eq!(h.records()[0].title, format!("task {}", MAX_HISTORY + 4));
        std::fs::write(d.0.join("history.json"), "{half a fi").unwrap();
        assert!(History::open(&d.0).records().is_empty());
        assert!(d.0.join("history.damaged.json").exists());
    }
}
