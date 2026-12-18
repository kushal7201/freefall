//! The diagnostic report: what a person can paste into an issue, so that "it
//! does not work" arrives with evidence. It never holds a key, what the user
//! asked or what was on the screen.
//!
//! The brain and Ollama print a lot, and some of it could be any of those. So
//! lines are picked by their shape, not searched for what must not be there:
//! a line nobody knows is counted and left out. What is kept is then cleaned
//! of keys, of text in quotes and of the user's name in paths. The rules for
//! the brain's lines are the Mac app's (`DiagnosticReport.swift`).

use std::net::SocketAddr;
use std::path::PathBuf;

use freefall_client_core::app::services::{Model, SpeechModel, SpeechState};

use super::ollama::size;

/// Everything the report says, gathered by the caller.
#[derive(Debug, Clone, Default)]
pub struct Facts {
    pub freefall: String,
    pub windows: String,
    pub processor: String,
    /// (all, free) in bytes.
    pub memory: Option<(u64, u64)>,
    /// What is kept in a folder, the folder, and the free bytes there.
    pub folders: Vec<(&'static str, PathBuf, Option<u64>)>,
    pub brain: Option<Brain>,
    pub ollama: Ollama,
    /// None: Ollama did not answer.
    pub models: Option<Vec<Model>>,
    pub speech: Vec<SpeechModel>,
    /// What they printed last, as it came.
    pub brain_output: Vec<String>,
    pub ollama_output: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct Brain {
    pub runs: bool,
    pub addr: Option<SocketAddr>,
    pub provider: String,
    pub stt: String,
}

#[derive(Debug, Clone, Default)]
pub struct Ollama {
    pub addr: Option<SocketAddr>,
    /// The version it answered with.
    pub version: Option<String>,
    /// Freefall started it.
    pub ours: bool,
    pub program: Option<PathBuf>,
}

/// Lines kept from each of the two, the newest.
const KEEP: usize = 60;

pub fn text(f: &Facts, scrub: &Scrub) -> String {
    let clean = |s: &str| scrub.words(s);
    let mut out = vec![
        "Freefall report (no keys, nothing you asked, nothing from your screen)".to_string(),
        String::new(),
        format!("Freefall {} on {}", f.freefall, f.windows),
        format!("Processor: {}", f.processor),
    ];
    if let Some((all, free)) = f.memory {
        out.push(format!("Memory: {}, {} free", size(all), size(free)));
    }
    for (what, folder, free) in &f.folders {
        let free = free.map_or("not there".into(), |b| format!("{} free", size(b)));
        out.push(format!("{what}: {}, {free}", clean(&folder.to_string_lossy())));
    }
    out.push(String::new());
    out.push(match &f.brain {
        None => "Brain: not started".into(),
        Some(b) => format!(
            "Brain: {}{}, planner {}, speech-to-text {}",
            if b.runs { "runs" } else { "does not run" },
            b.addr.map(|a| format!(" at {a}")).unwrap_or_default(),
            clean(&b.provider),
            clean(&b.stt)
        ),
    });
    let o = &f.ollama;
    let at = o.addr.map(|a| format!(" at {a}")).unwrap_or_default();
    let who = if o.ours {
        "started by Freefall"
    } else {
        "not started by Freefall"
    };
    out.push(match &o.version {
        Some(v) => format!("Ollama: {v}{at}, {who}"),
        None => format!("Ollama: no answer{at}"),
    });
    if let Some(program) = &o.program {
        out.push(format!("Ollama's program: {}", clean(&program.to_string_lossy())));
    }
    out.push(match f.models.as_deref() {
        None => "Models: unknown".into(),
        Some([]) => "Models: none".into(),
        Some(models) => format!("Models: {}", models.iter().map(model).collect::<Vec<_>>().join(", ")),
    });
    out.push(match &f.speech[..] {
        [] => "Speech models: none can run here".into(),
        all => format!(
            "Speech models: {}",
            all.iter().map(speech).collect::<Vec<_>>().join(", ")
        ),
    });
    for (who, all, kept) in [
        ("The brain", &f.brain_output, brain_lines(&f.brain_output, scrub)),
        ("Ollama", &f.ollama_output, ollama_lines(&f.ollama_output, scrub)),
    ] {
        let shown = &kept[kept.len().saturating_sub(KEEP)..];
        let left_out = all.len().saturating_sub(shown.len());
        out.push(format!("\n--- {who}: {} lines, {left_out} left out ---", shown.len()));
        out.extend(shown.iter().cloned());
    }
    out.join("\n") + "\n"
}

fn model(m: &Model) -> String {
    let mut about = vec![size(m.bytes)];
    about.extend(m.vision.then(|| "sees".to_string()));
    about.extend(m.loaded.then(|| "in memory".to_string()));
    format!("{} ({})", m.name, about.join(", "))
}

fn speech(m: &SpeechModel) -> String {
    let state = match m.state {
        SpeechState::Missing => "not here",
        SpeechState::Installing => "downloading",
        SpeechState::Ready => "ready",
        SpeechState::Error => "failed",
    };
    format!("{} ({state})", m.id)
}

/// The lines of the brain that may be shown, cleaned.
pub fn brain_lines(output: &[String], scrub: &Scrub) -> Vec<String> {
    let mut kept = Vec::new();
    let mut inside = false; // a traceback
    for line in output {
        if line.starts_with("Traceback (most recent call last)") {
            inside = true;
            kept.push(line.clone());
        } else if inside && line.starts_with([' ', '\t']) {
            // Frames and source lines. The path in them is wanted.
            kept.push(scrub.words(line));
        } else if inside && !line.is_empty() {
            inside = false;
            kept.push(scrub.line(line)); // the exception itself
        } else if let Some(line) = brain_line(line) {
            kept.push(scrub.line(line));
        }
    }
    kept
}

/// The part of a line that is kept, or None to leave it out.
fn brain_line(line: &str) -> Option<&str> {
    const KNOWN: &[&str] = &[
        "brain python:",
        "brain listening",
        "freefall ",
        "note:",
        "provider ",
        "push to talk:",
        "refused ",
        "Could not ",
        "Live startup failed",
        "WARNING",
        "ERROR",
        "error:",
        "warning:",
        "During handling of",
        "The above exception",
    ];
    if let Some(rest) = line.strip_prefix("task ") {
        // "task 3 done: ..." goes on with the model's words about the screen.
        // Of another end only the start counts, up to its first ": ": an echo
        // of the request can follow.
        let mut words = rest.split(' ');
        let (id, state) = (words.next()?, words.next()?);
        if !id.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        let head = "task ".len() + id.len() + 1 + state.len();
        if state == "done:" {
            return Some(&line[..head - 1]);
        }
        if !state.ends_with(':') {
            return Some(&line[..head]);
        }
        let end = line[head..].find(": ").map_or(line.len(), |at| head + at);
        return Some(&line[..end]);
    }
    if KNOWN.iter().any(|k| line.starts_with(k)) {
        return Some(line);
    }
    // "ValueError: ...", "httpx.ConnectError: ...".
    let name = line.split([':', ' ']).next().unwrap_or("");
    let exception = ["Error", "Exception", "Warning", "Exit", "Interrupt"]
        .iter()
        .any(|e| name.ends_with(e))
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'.');
    exception.then_some(line)
}

/// Whether a line of Ollama goes into its log file and the memory of this
/// app: only what it writes about itself. Its runner prints text of other
/// shapes too (a chat template now, a request with more logging on).
pub fn ollama_writes(line: &str) -> bool {
    if line.contains("{\"") {
        return false; // a request or an answer
    }
    const STARTS: &[&str] = &["time=", "[GIN]", "Error", "panic:", "fatal error:", "goroutine "];
    const PARTS: &[&str] = &["srv", "slot", "cmn", "spec", "que", "res"];
    const NAMES: &[&str] = &[
        "llama_",
        "ggml_",
        "gguf_",
        "load_",
        "common_",
        "print_info",
        "sched_",
        "resolve_",
    ];
    let word = line.split(' ').next().unwrap_or("");
    STARTS.iter().any(|s| line.starts_with(s)) || PARTS.contains(&word) || NAMES.iter().any(|n| word.starts_with(n))
}

/// The lines of Ollama that may be shown, short and cleaned: what went wrong,
/// and a few that say what it runs on.
fn ollama_lines(output: &[String], scrub: &Scrub) -> Vec<String> {
    let own = output.iter().filter(|l| ollama_writes(l));
    own.filter_map(|l| ollama_line(l, scrub)).collect()
}

fn ollama_line(line: &str, scrub: &Scrub) -> Option<String> {
    if line.starts_with("time=") {
        const TELLING: &[&str] = &[
            "Listening on",
            "inference compute",
            "system memory",
            "llama-server started",
        ];
        const NUMBERS: &[&str] = &["library", "total", "available", "free", "default_num_ctx", "status"];
        let pairs = pairs(line);
        let get = |key: &str| pairs.iter().find(|(k, _)| *k == key).map(|(_, v)| v.as_str());
        let (level, msg) = (get("level")?, get("msg")?);
        if level == "DEBUG" || level == "INFO" && !TELLING.iter().any(|t| msg.starts_with(t)) {
            return None;
        }
        let time = get("time")?.split(['T', '.']).nth(1).unwrap_or("");
        let mut out = format!("{time} {level} {msg}");
        for (key, value) in &pairs {
            if ["error", "err"].contains(key) || NUMBERS.contains(key) {
                out.push_str(&format!(", {key} {value}"));
            }
        }
        return Some(scrub.line(&out));
    }
    if line.starts_with("[GIN]") {
        let status: u16 = line.split('|').nth(1)?.trim().parse().ok()?;
        return (status >= 400).then(|| scrub.words(line));
    }
    let lower = line.to_lowercase();
    let wrong = ["error", "failed", "unable", "panic", "exception"];
    wrong.iter().any(|w| lower.contains(w)).then(|| scrub.line(line))
}

/// `key=value` and `key="value"` of a log line.
fn pairs(line: &str) -> Vec<(&str, String)> {
    let mut out = Vec::new();
    let mut rest = line;
    while let Some(eq) = rest.find('=') {
        let key = rest[..eq].rsplit(' ').next().unwrap_or("");
        rest = &rest[eq + 1..];
        let mut value = String::new();
        if let Some(quoted) = rest.strip_prefix('"') {
            let mut escaped = false;
            let mut end = quoted.len();
            for (i, c) in quoted.char_indices() {
                match c {
                    _ if escaped => {
                        value.push(c);
                        escaped = false;
                    }
                    '\\' => escaped = true,
                    '"' => {
                        end = i + 1;
                        break;
                    }
                    _ => value.push(c),
                }
            }
            rest = &quoted[end..];
        } else {
            let end = rest.find(' ').unwrap_or(rest.len());
            value.push_str(&rest[..end]);
            rest = &rest[end..];
        }
        out.push((key, value));
    }
    out
}

/// Takes out what must not leave this computer.
#[derive(Debug, Clone, Default)]
pub struct Scrub {
    /// Saved keys: removed wherever they appear.
    pub secrets: Vec<String>,
    /// The user's own folder, which holds the user's name.
    pub home: String,
}

const GONE: &str = "[redacted]";
/// Characters kept of a line.
const LINE: usize = 300;

impl Scrub {
    /// For a line whose text in quotes is not wanted: a typed line, a title.
    pub fn line(&self, line: &str) -> String {
        self.words(&without_quotes(line))
    }

    /// For text whose quotes are wanted: a path, a setting.
    pub fn words(&self, text: &str) -> String {
        let mut text = text.to_string();
        let mut secrets: Vec<&String> = self.secrets.iter().filter(|s| s.len() >= 8).collect();
        // The longest first: one that starts with another must not leave its end.
        secrets.sort_by_key(|s| std::cmp::Reverse(s.len()));
        for secret in secrets {
            text = text.replace(secret.as_str(), GONE);
        }
        let text = without_keys(&without_users(&text, &self.home));
        if text.chars().count() > LINE {
            text.chars().take(LINE).chain("...".chars()).collect()
        } else {
            text
        }
    }
}

impl Drop for Scrub {
    fn drop(&mut self) {
        for secret in self.secrets.drain(..) {
            super::environment::wipe(secret.into_bytes());
        }
    }
}

/// `C:\Users\Anna\x` becomes `%USERPROFILE%\x`, for this user and any other,
/// however the slashes are written.
fn without_users(text: &str, home: &str) -> String {
    const ME: &str = "%USERPROFILE%";
    let mut text = text.to_string();
    if home.len() > 3 {
        for home in [home.to_string(), home.replace('\\', "\\\\"), home.replace('\\', "/")] {
            text = replace_any_case(&text, &home, ME);
        }
    }
    let mut out = String::new();
    let mut rest = text.as_str();
    while let Some((start, end)) = user_folder(rest) {
        out.push_str(&rest[..start]);
        out.push_str(ME);
        rest = &rest[end..];
    }
    out + rest
}

/// Where the next `X:\Users\NAME` starts and ends.
fn user_folder(text: &str) -> Option<(usize, usize)> {
    let lower = text.to_ascii_lowercase(); // the same length, byte by byte
    let mut from = 0;
    loop {
        let at = from + lower[from..].find("users")?;
        from = at + "users".len();
        let before = text[..at].trim_end_matches(['\\', '/']);
        let after = text[from..].trim_start_matches(['\\', '/']);
        if before.len() == at || after.len() == text.len() - from {
            continue; // not a folder of that name
        }
        let name = text.len() - after.len();
        let ends = ['\\', '/', '"', '\'', ':', ';', ',', ')', ']', '>', '|', '\n'];
        let end = name + after.find(ends).unwrap_or(after.len());
        let drive = before.ends_with(':') && before.len() >= 2 && text.is_char_boundary(before.len() - 2);
        return Some((if drive { before.len() - 2 } else { before.len() }, end));
    }
}

fn replace_any_case(text: &str, find: &str, with: &str) -> String {
    let (lower, find) = (text.to_ascii_lowercase(), find.to_ascii_lowercase());
    let mut out = String::new();
    let mut from = 0;
    while let Some(at) = lower[from..].find(&find) {
        out.push_str(&text[from..from + at]);
        out.push_str(with);
        from += at + find.len();
    }
    out + &text[from..]
}

/// Blanks what looks like a key, a password or a token.
fn without_keys(text: &str) -> String {
    let mut out = String::new();
    // Word by word, the spaces kept as they are.
    for word in text.split_inclusive(char::is_whitespace) {
        let bare = word.trim_end();
        let before = out.trim_end().rsplit(char::is_whitespace).next().unwrap_or("");
        let before = before.to_lowercase();
        let scheme = |w: &str| ["bearer", "basic"].contains(&w.trim_start_matches(['"', '\'']));
        let labelled = scheme(&before) || before.ends_with([':', '=']) && names_a_secret(&before);
        if labelled && bare.len() >= 4 && !scheme(&bare.to_lowercase()) {
            out.push_str(GONE);
        } else {
            out.push_str(&without_key(bare));
        }
        out.push_str(&word[bare.len()..]);
    }
    out
}

/// The same for one word without spaces.
fn without_key(word: &str) -> String {
    // scheme://user:password@host
    if let Some(scheme) = word.find("://")
        && let Some(at) = word.rfind('@')
        && at > scheme + 3
    {
        return format!("{}{GONE}{}", &word[..scheme + 3], without_key(&word[at..]));
    }
    let is_part = |c: char| c.is_ascii_alphanumeric() || c == '_' || c == '-';
    let mut out = String::new();
    let mut rest = word;
    while let Some(start) = rest.find(is_part) {
        let run = &rest[start..];
        let run = &run[..run.find(|c| !is_part(c)).unwrap_or(run.len())];
        let label = &rest[..start];
        out.push_str(label);
        if is_key_like(run) || label.ends_with([':', '=', '"']) && names_a_secret(&out) {
            out.push_str(GONE);
        } else {
            out.push_str(run);
        }
        rest = &rest[start + run.len()..];
    }
    out + rest
}

/// Whether `text` ends with `api_key=`, `"token": "` or the like.
fn names_a_secret(text: &str) -> bool {
    const NAMES: &[&str] = &[
        "key",
        "token",
        "secret",
        "password",
        "authorization",
        "signature",
        "credential",
    ];
    let name = text.trim_end_matches([':', '=', '"', '\'', ' ']).to_lowercase();
    name.len() < text.len() && NAMES.iter().any(|s| name.ends_with(s))
}

/// A run of letters, digits, `-` and `_` that is a key by its start or by how
/// random one of its pieces looks. Words, dates, version numbers and names of
/// models never are.
fn is_key_like(run: &str) -> bool {
    const STARTS: &[&str] = &[
        "sk-",
        "gsk_",
        "xai-",
        "xoxb-",
        "xoxp-",
        "vck_",
        "AIza",
        "eyJ",
        "hf_",
        "ghp_",
        "github_pat_",
    ];
    if STARTS.iter().any(|s| run.starts_with(s) && run.len() >= s.len() + 8) {
        return true;
    }
    run.split(['-', '_']).any(|piece| {
        let digits = piece.bytes().filter(u8::is_ascii_digit).count();
        let mut seen: Vec<u8> = piece.bytes().collect();
        seen.sort_unstable();
        seen.dedup();
        piece.len() >= 16 && digits >= 2 && piece.len() - digits >= 2 && seen.len() >= 10
    })
}

/// Text in quotes becomes `"..."`; a quote that never closes blanks the rest.
/// A `'` counts only at the start of a word: "Ollama's" is no quote.
fn without_quotes(line: &str) -> String {
    let mut out = String::new();
    let mut chars = line.chars();
    let mut before = ' ';
    while let Some(c) = chars.next() {
        let closing = match c {
            '"' => '"',
            '\u{201c}' => '\u{201d}',
            '\'' if before.is_whitespace() || "([=:".contains(before) => '\'',
            _ => {
                out.push(c);
                before = c;
                continue;
            }
        };
        out.extend([c, '.', '.', '.', closing]);
        let mut escaped = false;
        for inside in chars.by_ref() {
            if escaped {
                escaped = false;
            } else if inside == '\\' {
                escaped = true;
            } else if inside == closing {
                break;
            }
        }
        before = closing;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scrub() -> Scrub {
        Scrub {
            secrets: vec![
                "hunter2hunter2".into(),
                "hunter2hunter2-and-more".into(),
                "short".into(),
            ],
            home: "C:\\Users\\Anna Lee".into(),
        }
    }

    fn lines(text: &str) -> Vec<String> {
        text.lines().map(String::from).collect()
    }

    #[test]
    fn nobodys_name_stays_in_a_path() {
        let s = scrub();
        for (from, to) in [
            ("C:\\Users\\Anna Lee\\AppData\\x.py", "%USERPROFILE%\\AppData\\x.py"),
            ("at c:\\users\\anna lee\\x", "at %USERPROFILE%\\x"),
            ("C:\\\\Users\\\\Anna Lee\\\\AppData", "%USERPROFILE%\\\\AppData"),
            ("C:/Users/Anna Lee/x", "%USERPROFILE%/x"),
            ("D:\\Users\\Bob Ray\\models and more", "%USERPROFILE%\\models and more"),
            ("x=C:\\Users\\JOHNDO~1\\Temp; y", "x=%USERPROFILE%\\Temp; y"),
            ("\"C:\\Users\\bob\" y", "\"%USERPROFILE%\" y"),
            ("/c/Users/bob/x", "/c%USERPROFILE%/x"),
            ("H:\\ollama\\models", "H:\\ollama\\models"),
            ("3 users are here", "3 users are here"),
            ("users/", "users/"),
            ("ünï C:\\Users\\Ünï\\x", "ünï %USERPROFILE%\\x"),
        ] {
            assert_eq!(s.words(from), to);
        }
    }

    #[test]
    fn nothing_that_looks_like_a_key_stays() {
        let s = scrub();
        for (from, to) in [
            ("key hunter2hunter2-and-more.", "key [redacted]."),
            ("it is hunter2hunter2", "it is [redacted]"),
            ("a short word", "a short word"),
            ("401 for sk-or-v1-abcdefgh1234 at x", "401 for [redacted] at x"),
            ("Authorization: Bearer abcd.efgh", "Authorization: Bearer [redacted]"),
            ("api_key=abc123&x=1", "api_key=[redacted]&x=1"),
            ("{\"token\":\"abc\",\"n\":1}", "{\"token\":\"[redacted]\",\"n\":1}"),
            ("password: letmein", "password: [redacted]"),
            ("http://user:p@ss@proxy:8080/x", "http://[redacted]@proxy:8080/x"),
            ("FREEFALL 1f3a9c0de4b87265a1b2c3d4e5f60718", "FREEFALL [redacted]"),
        ] {
            assert_eq!(s.words(from), to);
        }
        for readable in [
            "ollama:qwen3-vl:4b-instruct",
            "whisper-large-v3-turbo-quantized",
            "openrouter:anthropic/claude-haiku-5.5",
            "at 127.0.0.1:11434 in 1234567 ms, max_tokens = 600",
            "build 19045.5737, 2026-12-19T00:39:53",
        ] {
            assert_eq!(s.words(readable), readable);
        }
        assert_eq!(s.words(&"ab ".repeat(200)).chars().count(), LINE + 3);
    }

    #[test]
    fn of_the_brain_only_lines_of_known_shapes_are_kept() {
        let out = lines(
            "brain python: C:\\Users\\Anna Lee\\f\\python.exe (Python 3.13.17, not bundled)\n\
             note: spoken language: English (en)\n\
             brain listening on ws://127.0.0.1:8765/v1/session (provider=ollama:x decider=local)\n\
             task 7 done: Sent the mail to my doctor\n\
             task 8 stopped: Task stopped: buy a ring\n\
             task 9 failed\n\
             task force meets at nine\n\
             say: \"the password is tulip\"\n\
             the user wants to hide a present\n\
             push to talk: No speech heard 'what I said' there\n\
             Traceback (most recent call last):\n\
             \x20 File \"C:\\Users\\Anna Lee\\x.py\", line 3, in f\n\
             \x20   raise ValueError(x)\n\
             ValueError: cannot open \"my diary.txt\"\n\
             my diary\n\
             httpx.ConnectError: no route\n\
             error: port 8765 is already in use.",
        );
        assert_eq!(
            brain_lines(&out, &scrub()),
            [
                "brain python: %USERPROFILE%\\f\\python.exe (Python 3.13.17, not bundled)",
                "note: spoken language: English (en)",
                "brain listening on ws://127.0.0.1:8765/v1/session (provider=ollama:x decider=local)",
                "task 7 done",
                "task 8 stopped: Task stopped",
                "task 9 failed",
                "push to talk: No speech heard '...' there",
                "Traceback (most recent call last):",
                "  File \"%USERPROFILE%\\x.py\", line 3, in f",
                "    raise ValueError(x)",
                "ValueError: cannot open \"...\"",
                "httpx.ConnectError: no route",
                "error: port 8765 is already in use.",
            ]
        );
    }

    const OLLAMA: &str = "time=2026-12-19T00:39:53.204+05:30 level=INFO source=routes.go:2521 msg=\"server config\" env=\"map[OLLAMA_MODELS:C:\\\\Users\\\\x]\"\n\
        time=2026-12-19T00:39:56.474+05:30 level=INFO source=types.go:50 msg=\"inference compute\" id=cpu library=cpu compute=\"\" name=cpu total=\"11.9 GiB\" available=\"2.9 GiB\"\n\
        time=2026-12-19T00:40:01.000+05:30 level=WARN source=x.go:1 msg=\"tool call not parsed\" raw=\"write to mum\" error=\"bad \\\"dear mum\\\" here\"\n\
        [GIN] 2026/12/19 - 00:40:46 | 200 |    1.46s |       127.0.0.1 | POST     \"/api/generate\"\n\
        [GIN] 2026/12/19 - 00:43:13 | 500 |     1m0s |       127.0.0.1 | POST     \"/api/pull\"\n\
        ggml_backend_cpu_buffer_type_alloc_buffer: failed to allocate buffer of size 31457280\n\
        llama_context: n_ctx = 4096\n\
        srv  log_server_r: request:  {\"messages\":[{\"content\":\"dear mum\"}]}\n\
        <|im_start|>user\n\
        error, said my boss\n\
        Error: listen tcp 127.0.0.1:11434: bind: in use";

    #[test]
    fn of_ollama_only_what_went_wrong_and_what_it_runs_on() {
        assert_eq!(
            ollama_lines(&lines(OLLAMA), &scrub()),
            [
                "00:39:56 INFO inference compute, library cpu, total 11.9 GiB, available 2.9 GiB",
                "00:40:01 WARN tool call not parsed, error bad \"...\" here",
                "[GIN] 2026/12/19 - 00:43:13 | 500 |     1m0s |       127.0.0.1 | POST     \"/api/pull\"",
                "ggml_backend_cpu_buffer_type_alloc_buffer: failed to allocate buffer of size 31457280",
                "Error: listen tcp 127.0.0.1:11434: bind: in use",
            ]
        );
        let written: Vec<_> = lines(OLLAMA).into_iter().filter(|l| ollama_writes(l)).collect();
        assert_eq!(written.len(), 8, "no request, no template, no stranger: {written:#?}");
        let private = ["boss", "im_start", "content"];
        assert!(!written.iter().any(|l| private.iter().any(|p| l.contains(p))));
    }

    #[test]
    fn the_report_says_what_is_there_and_what_runs() {
        let mut facts = Facts {
            freefall: "0.3.0".into(),
            windows: "Windows 10 Pro 22H2, build 19045.5737".into(),
            processor: "i3, 4 threads".into(),
            memory: Some((12_800_000_000, 4_000_000_000)),
            folders: vec![
                ("Ollama's models", "H:\\ollama\\models".into(), Some(316_000_000_000)),
                (
                    "Logs",
                    "C:\\Users\\Anna Lee\\AppData\\Local\\Freefall\\logs".into(),
                    None,
                ),
            ],
            ollama_output: lines(OLLAMA),
            ..Facts::default()
        };
        let empty = text(&facts, &scrub());
        for line in [
            "Freefall 0.3.0 on Windows 10 Pro 22H2, build 19045.5737",
            "Memory: 12.8 GB, 4.0 GB free",
            "Ollama's models: H:\\ollama\\models, 316.0 GB free",
            "Logs: %USERPROFILE%\\AppData\\Local\\Freefall\\logs, not there",
            "Brain: not started",
            "Ollama: no answer",
            "Models: unknown",
            "--- The brain: 0 lines, 0 left out ---",
            "--- Ollama: 5 lines, 6 left out ---",
        ] {
            assert!(empty.lines().any(|l| l == line), "{line}\n{empty}");
        }
        facts.brain = Some(Brain {
            runs: true,
            addr: "127.0.0.1:8766".parse().ok(),
            provider: "ollama:qwen3-vl:4b-instruct".into(),
            stt: "whisper:small".into(),
        });
        facts.ollama = Ollama {
            addr: "127.0.0.1:11434".parse().ok(),
            version: Some("0.40.24".into()),
            ours: true,
            program: Some("H:\\ollama\\ollama.exe".into()),
        };
        facts.models = Some(vec![Model {
            name: "qwen3-vl:4b-instruct".into(),
            bytes: 3_300_000_000,
            vision: true,
            loaded: true,
        }]);
        facts.speech = vec![SpeechModel {
            id: "whisper:small".into(),
            name: "Whisper Small".into(),
            size_mb: 251,
            note: String::new(),
            state: SpeechState::Ready,
        }];
        let full = text(&facts, &scrub());
        for line in [
            "Brain: runs at 127.0.0.1:8766, planner ollama:qwen3-vl:4b-instruct, speech-to-text whisper:small",
            "Ollama: 0.40.24 at 127.0.0.1:11434, started by Freefall",
            "Models: qwen3-vl:4b-instruct (3.3 GB, sees, in memory)",
            "Speech models: whisper:small (ready)",
        ] {
            assert!(full.lines().any(|l| l == line), "{line}\n{full}");
        }
        assert!(!full.contains("Anna"));
    }
}
