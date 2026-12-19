//! What the app knows about Ollama without touching it: where it listens, what
//! it is started with, what its answers and its errors mean. `server.rs` does
//! the rest.

use std::ffi::OsString;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use freefall_client_core::app::http::{Value, json};
use freefall_client_core::app::services::{Model, Problem};

use super::environment::Environment;

pub const PORT: u16 = 11434;
/// How long a model stays in memory after its last use: loading it again from
/// a hard disk takes longer than most answers.
pub const KEEP_ALIVE: &str = "30m";
/// And the large one, which takes most of a minute to come back from a hard
/// disk. Keep in step with src/freefall/providers/ollama_local.py.
const KEEP_LARGE: &str = "8h";

/// Where Ollama is expected, from `OLLAMA_HOST` as Ollama itself reads it. A
/// name or address that is not this computer is ignored: this app talks to
/// its own computer only. "All interfaces" answers here as well.
pub fn address(host: Option<&str>) -> SocketAddr {
    let usual = SocketAddr::from((Ipv4Addr::LOCALHOST, PORT));
    let text = host.unwrap_or("").trim().trim_matches(['"', '\'']).trim();
    let (scheme, rest) = text.split_once("://").unwrap_or(("", text));
    let default_port = match scheme {
        "" => PORT,
        "http" => 80,
        _ => return usual,
    };
    let rest = rest.split('/').next().unwrap_or("");
    let (name, port) = match rest.rsplit_once(':') {
        // "::1" alone is an address, not a port.
        Some((name, port)) if !name.contains(':') || name.ends_with(']') => {
            (name, port.parse().ok().filter(|p| *p != 0).unwrap_or(default_port))
        }
        _ => (rest, default_port),
    };
    let name = name.trim_matches(['[', ']']);
    let ip = match name.parse::<IpAddr>() {
        Ok(ip) if ip.to_canonical().is_loopback() => ip,
        Ok(ip) if ip.is_unspecified() => Ipv4Addr::LOCALHOST.into(),
        Err(_) if name.is_empty() || name.eq_ignore_ascii_case("localhost") => Ipv4Addr::LOCALHOST.into(),
        _ => return usual,
    };
    SocketAddr::new(ip, port)
}

/// What `ollama serve` is started with: the user's environment, small enough
/// for a laptop, on this computer only.
pub fn environment(mut env: Environment, addr: SocketAddr, models: Option<&Path>) -> Environment {
    env.remove(|name| {
        crate::brain::is_key(name)
            // At these levels its log holds what was asked.
            || name.starts_with("OLLAMA_DEBUG")
            || name.starts_with("LLAMA_LOG")
            || name.starts_with("LLAMA_ARG_LOG")
            || name.starts_with("LLAMA_ARG_VERBOS")
    });
    env.set("OLLAMA_HOST", addr.to_string());
    if let Some(models) = models {
        env.set("OLLAMA_MODELS", models);
    }
    // One model, one request at a time: each more takes its own memory.
    env.set("OLLAMA_NUM_PARALLEL", "1");
    env.set("OLLAMA_MAX_LOADED_MODELS", "1");
    env.set("OLLAMA_KEEP_ALIVE", KEEP_ALIVE);
    // No model that runs on somebody else's computer.
    env.set("OLLAMA_NO_CLOUD", "1");
    // For Ollama's model server. Every request begins with the same words,
    // and a model with a running state (LFM2, Granite H) can only go back to
    // a place that was saved: save one for every batch, not every 8,192
    // tokens. And keep a few earlier prompts in memory, not 8 GB of them.
    for (name, value) in [
        ("LLAMA_ARG_CHECKPOINT_MIN_SPACING_NT", "32"),
        ("LLAMA_ARG_CACHE_RAM", "256"),
    ] {
        if env.get(name).is_none() {
            env.set(name, value);
        }
    }
    env
}

/// The version in the answer to `/api/version`; None when what answered is
/// not Ollama.
pub fn version(answer: &Value) -> Option<String> {
    let version = answer.get("version")?.as_str()?;
    (!version.is_empty() && version.len() <= 40).then(|| version.to_string())
}

/// A model in the list of `/api/tags`.
#[derive(Debug, Clone, PartialEq)]
pub struct Listed {
    pub model: Model,
    pub digest: String,
    /// What it can do; None: this Ollama does not say it in the list, ask
    /// `/api/show`.
    pub can: Option<Vec<String>>,
}

impl Listed {
    /// Fills in what `/api/show` says it can do.
    pub fn learn(&mut self, can: Vec<String>) {
        self.model.vision = can.iter().any(|c| c == "vision");
        self.can = Some(can);
    }

    /// Whether it can be the planner: a model that only makes embeddings
    /// answers nothing.
    pub fn answers(&self) -> bool {
        self.can
            .as_ref()
            .is_none_or(|can| can.iter().any(|c| c == "completion"))
    }
}

/// The models on this computer, in Ollama's order (the newest first). `tags`
/// and `ps` are the answers of `/api/tags` and `/api/ps`.
pub fn models(tags: &Value, ps: &Value) -> Vec<Listed> {
    let empty = Vec::new();
    let of = |answer: &Value| {
        answer
            .get("models")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
    };
    let loaded: Vec<String> = of(ps).iter().filter_map(|m| text(m, "name")).collect();
    let mut out: Vec<Listed> = Vec::new();
    for entry in of(tags) {
        let Some(name) = text(&entry, "name").or_else(|| text(&entry, "model")) else {
            continue;
        };
        // It runs on Ollama's servers and only looks installed.
        if text(&entry, "remote_host").is_some() || text(&entry, "remote_model").is_some() || in_the_cloud(&name) {
            continue;
        }
        let mut listed = Listed {
            model: Model {
                loaded: loaded.contains(&name),
                name,
                bytes: entry.get("size").and_then(Value::as_u64).unwrap_or(0),
                // Until it is known: older models with eyes name their part for it.
                vision: entry["details"]["families"]
                    .as_array()
                    .unwrap_or(&empty)
                    .iter()
                    .any(|f| f == "clip" || f == "mllama"),
            },
            digest: text(&entry, "digest").unwrap_or_default(),
            can: None,
        };
        if let Some(can) = abilities(&entry) {
            listed.learn(can);
        }
        out.push(listed);
    }
    out
}

/// `capabilities` of an entry of `/api/tags` or of the answer to `/api/show`.
pub fn abilities(answer: &Value) -> Option<Vec<String>> {
    let list = answer.get("capabilities")?.as_array()?;
    Some(list.iter().filter_map(|c| c.as_str().map(String::from)).collect())
}

/// `gpt-oss:120b-cloud`, `kimi-k2:cloud`: Ollama's own names for models that
/// run on its servers.
pub fn in_the_cloud(name: &str) -> bool {
    let tag = name.rsplit_once(':').map_or("", |(_, tag)| tag);
    tag == "cloud" || tag.ends_with("-cloud")
}

fn text(v: &Value, key: &str) -> Option<String> {
    v.get(key)?.as_str().filter(|s| !s.is_empty()).map(String::from)
}

/// Asked in words only, though it has eyes: without a graphics card a look at
/// the screen takes it a minute. Keep in step with `in_words` of
/// src/freefall/providers/ollama_local.py.
pub fn in_words(model: &str) -> bool {
    let name = model.to_ascii_lowercase();
    name.starts_with("gemma4:e2b") || name.starts_with("freefall/gemma4-e2b")
}

/// The body of `/api/generate` that only loads the model, with the options of
/// the brain's requests, or Ollama loads it a second time: the ones of
/// src/freefall/providers/ollama_local.py for a model that is asked in words,
/// and none for one that `sees` pictures (providers/openai_compatible.py).
pub fn load(model: &str, sees: bool) -> Value {
    let keep = if in_words(model) { KEEP_LARGE } else { KEEP_ALIVE };
    let mut body = json!({"model": model, "keep_alive": keep});
    if !sees || in_words(model) {
        // One with a running state goes back only to where a batch began;
        // the others go back to any word, and read faster in large batches.
        let batch = if in_words(model) { 256 } else { 64 };
        body["options"] = json!({"num_ctx": 4096, "num_batch": batch});
    }
    body
}

/// What an error answer says: its `error`, or the start of whatever came.
pub fn error_of(body: &str) -> String {
    let said = serde_error(body).unwrap_or_else(|| body.to_string());
    let line = said.split_whitespace().collect::<Vec<_>>().join(" ");
    line.chars().take(300).collect()
}

fn serde_error(body: &str) -> Option<String> {
    let v: Value = body.trim().parse().ok()?;
    text(&v, "error").or_else(|| text(&v["error"], "message"))
}

/// Why a model did not load.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoadFailure {
    Missing,
    Memory,
    /// Its files: a new download has to replace them.
    Damaged,
    NoAnswers,
    OldOllama,
    Crashed,
    Other,
}

/// `error` is Ollama's own, with the status it came with.
pub fn load_failure(status: u16, error: &str) -> LoadFailure {
    let e = error.to_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| e.contains(w));
    if has(&[
        "system memory",
        "out of memory",
        "not enough memory",
        "insufficient memory",
        "bad_alloc",
    ]) || has(&[
        "failed to allocate",
        "unable to allocate",
        "cannot allocate",
        "paging file",
    ]) || has(&["resource limitations"])
    {
        LoadFailure::Memory
    } else if has(&[
        "does not support generate",
        "does not support chat",
        "does not support completion",
    ]) {
        LoadFailure::NoAnswers
    } else if has(&[
        "unknown model architecture",
        "newer version of ollama",
        "unsupported model",
    ]) {
        LoadFailure::OldOllama
    } else if has(&[
        "gguf",
        "invalid magic",
        "exceeds file size",
        "digest mismatch",
        "corrupt",
        "unexpected eof",
    ]) || has(&[
        "invalid file",
        "error loading model",
        "cannot find the file",
        "no such file",
    ]) {
        LoadFailure::Damaged
    } else if status == 404 || has(&["not found"]) {
        LoadFailure::Missing
    } else if has(&["terminated", "no longer running", "unexpectedly stopped", "exit status"]) {
        LoadFailure::Crashed
    } else {
        LoadFailure::Other
    }
}

/// The same for the user.
pub fn load_problem(model: &str, failure: LoadFailure, error: &str) -> Problem {
    let (short, full) = match failure {
        LoadFailure::Missing => (
            "The model is not installed",
            format!("Ollama does not have {model}. Download it in Settings > Model, or pick another one there."),
        ),
        LoadFailure::Memory => (
            "Not enough memory for the model",
            format!(
                "{model} does not fit in the free memory of this PC. Close some apps and try again, or pick a \
                 smaller model in Settings > Model."
            ),
        ),
        LoadFailure::Damaged => (
            "The model's files are damaged",
            format!("Ollama cannot read the files of {model}. Download it again in Settings > Model."),
        ),
        LoadFailure::NoAnswers => (
            "This model cannot answer",
            format!("{model} is made for searching text, not for answering. Pick another model in Settings > Model."),
        ),
        LoadFailure::OldOllama => (
            "Ollama is too old for this model",
            format!(
                "This version of Ollama cannot run {model}. Update Ollama from ollama.com, or pick another model in Settings > Model."
            ),
        ),
        LoadFailure::Crashed => (
            "The model stopped while it loaded",
            format!(
                "{model} stopped while it was loaded. Most often the free memory was not enough: close some apps \
                 and try again, or pick a smaller model in Settings > Model."
            ),
        ),
        LoadFailure::Other => (
            "Ollama could not load the model",
            format!("Ollama could not load {model}: {error}. Try again, or pick another model in Settings > Model."),
        ),
    };
    Problem::new(short, full, "model")
}

/// One line of the stream of `/api/pull`.
#[derive(Debug, Clone, PartialEq)]
pub enum Step {
    Layer {
        digest: String,
        total: u64,
        done: u64,
    },
    Success,
    Failed(String),
    /// "pulling manifest", "verifying sha256 digest" and the like.
    Other,
}

pub fn step(line: &str) -> Step {
    let Ok(v) = line.parse::<Value>() else {
        return Step::Other;
    };
    if let Some(error) = text(&v, "error") {
        return Step::Failed(error);
    }
    let number = |key: &str| v.get(key).and_then(Value::as_u64).unwrap_or(0);
    match text(&v, "digest") {
        Some(digest) if number("total") > 0 => Step::Layer {
            digest,
            total: number("total"),
            // Left out while nothing of it is there.
            done: number("completed").min(number("total")),
        },
        _ if v["status"] == "success" => Step::Success,
        _ => Step::Other,
    }
}

/// The layers of one download as one value.
///
/// Ollama fetches them one after the other and names a layer when it gets to
/// it, the large one first. So the value is what is here of what is known,
/// and steps back once when a second large layer appears (a separate vision
/// part): a bar that waits at the end for a gigabyte would be the worse lie.
#[derive(Debug)]
pub struct Layers {
    seen: Vec<(String, u64, u64)>,
    /// When a byte came last.
    moved: Instant,
}

impl Default for Layers {
    fn default() -> Self {
        Layers {
            seen: Vec::new(),
            moved: Instant::now(),
        }
    }
}

impl Layers {
    /// How long nothing has come.
    pub fn quiet(&self) -> Duration {
        self.moved.elapsed()
    }

    pub fn add(&mut self, digest: &str, total: u64, done: u64) {
        let before = self.done();
        self.put(digest, total, done);
        if self.done() > before {
            self.moved = Instant::now();
        }
    }

    fn put(&mut self, digest: &str, total: u64, done: u64) {
        match self.seen.iter_mut().find(|(d, ..)| d == digest) {
            // Never less than before: a broken connection counts again what it
            // has to fetch again.
            Some((_, t, d)) => {
                *t = total;
                *d = done.max(*d).min(total);
            }
            None => self.seen.push((digest.to_string(), total, done)),
        }
    }

    pub fn total(&self) -> u64 {
        self.seen.iter().map(|(_, total, _)| total).sum()
    }

    pub fn done(&self) -> u64 {
        self.seen.iter().map(|(.., done)| done).sum()
    }

    /// 0 to 1, and 1 only for the caller to say: after the last byte Ollama
    /// still checks the files.
    pub fn value(&self) -> f64 {
        match self.total() {
            0 => 0.0,
            total => (self.done() as f64 / total as f64).min(0.99),
        }
    }
}

/// What to do about an error in a download.
#[derive(Debug, Clone, PartialEq)]
pub enum PullFailure {
    /// The network, or Ollama itself: what is here stays, ask again later.
    Again,
    /// Nothing that waiting helps. For the user.
    Stop(String),
}

pub fn pull_failure(model: &str, error: &str) -> PullFailure {
    let e = error.to_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| e.contains(w));
    if has(&["not enough space", "no space left", "disk is full", "disk full"]) {
        PullFailure::Stop(format!(
            "There is not enough free space on the disk for {model}. Free some space, then download it again: it \
             continues where it stopped."
        ))
    } else if has(&[
        "dial tcp",
        "lookup ",
        "no such host",
        "timeout",
        "timed out",
        "eof",
        "reset by peer",
    ]) || has(&[
        "connection",
        "max retries",
        "tls handshake",
        "network",
        "stalled",
        "too slow",
        "digest mismatch",
    ]) || has(&["status code 5", "status 5", "status: 5", "502 ", "503 ", "504 ", "429"])
    {
        PullFailure::Again
    } else if has(&["file does not exist", "manifest unknown", "not found"]) {
        PullFailure::Stop(format!(
            "Ollama's library has no model {model}. Check the name at ollama.com/library."
        ))
    } else if has(&["newer version of ollama", "requires a newer"]) {
        PullFailure::Stop(format!(
            "{model} needs a newer Ollama. Update Ollama from ollama.com, then download it again."
        ))
    } else if has(&["unauthorized", "access denied", "forbidden", "sign in", "signin"]) {
        PullFailure::Stop(format!(
            "{model} is not open to everybody. Pick another model at ollama.com/library."
        ))
    } else if has(&["invalid model name", "invalid reference"]) {
        PullFailure::Stop(format!(
            "{model} is not the name of a model. Names look like qwen3-vl:4b-instruct."
        ))
    } else {
        PullFailure::Stop(format!("Ollama could not download {model}: {}", error_of(error)))
    }
}

/// Room that a download leaves free: Windows needs some to work.
const SPARE: u64 = 500 << 20;

/// Why a download cannot fit, when it cannot. `left`: bytes still to come.
pub fn too_large(model: &str, left: u64, free: u64, folder: &Path) -> Option<String> {
    (left > 0 && left.saturating_add(SPARE) > free).then(|| {
        let drive = folder
            .components()
            .next()
            .map(|c| c.as_os_str().to_string_lossy().into_owned());
        format!(
            "{model} needs {} more on drive {}, and {} is free. Free some space, then download it again.",
            size(left.saturating_add(SPARE)),
            drive.as_deref().unwrap_or("C:"),
            size(free)
        )
    })
}

/// "3.3 GB", as file sizes are written on a download page.
pub fn size(bytes: u64) -> String {
    match bytes {
        0..1_000_000_000 => format!("{} MB", bytes.div_ceil(1_000_000)),
        _ => format!("{:.1} GB", bytes as f64 / 1e9),
    }
}

/// How often Ollama is started: at once, then a few times more when it ends by
/// itself. After that something is wrong that another start does not fix.
#[derive(Debug, Default)]
pub struct Starts(Vec<Instant>);

const WAITS: [u64; 4] = [0, 1, 5, 20];
const WITHIN: Duration = Duration::from_secs(10 * 60);

impl Starts {
    /// How long to wait before the next start; None: no more for now.
    pub fn next(&mut self, now: Instant) -> Option<Duration> {
        self.0.retain(|at| now.duration_since(*at) < WITHIN);
        let wait = WAITS.get(self.0.len())?;
        self.0.push(now);
        Some(Duration::from_secs(*wait))
    }
}

/// Where `ollama.exe` can be, in the order it is looked for: the folder the
/// user chose (or the program itself), what is on the PATH of this process and
/// on the user's, then where its installer puts it. Never a relative folder:
/// that would be whatever this process happens to stand in.
pub fn candidates(chosen: &str, paths: &[OsString], installed: &[PathBuf]) -> Vec<PathBuf> {
    let chosen = PathBuf::from(chosen.trim().trim_matches('"'));
    let program = chosen.file_name().is_some_and(|n| n.eq_ignore_ascii_case(PROGRAM));
    let first = if program {
        chosen.parent().map(PathBuf::from)
    } else {
        Some(chosen)
    };
    let on_path = paths.iter().flat_map(std::env::split_paths);
    let mut out: Vec<PathBuf> = Vec::new();
    for folder in first.into_iter().chain(on_path).chain(installed.iter().cloned()) {
        let place = folder.join(PROGRAM);
        if folder.is_absolute() && !out.contains(&place) {
            out.push(place);
        }
    }
    out
}

pub const PROGRAM: &str = "ollama.exe";

/// Nothing answers and nothing may be started.
pub fn not_running(addr: SocketAddr) -> Problem {
    Problem::new(
        "Ollama is not running",
        format!(
            "Ollama runs the model on this PC, and nothing answers at {addr}. Start Ollama, or let Freefall start it in Settings > Model."
        ),
        "model",
    )
}

pub fn not_installed(chosen: &str) -> Problem {
    let chosen = match chosen.trim() {
        "" => String::new(),
        folder => format!(" {folder} has no {PROGRAM}."),
    };
    Problem::new(
        "Ollama is not installed",
        format!(
            "Ollama runs the model on this PC, and Freefall did not find it.{chosen} Install it from ollama.com, or choose its folder in Settings > Model."
        ),
        "model",
    )
}

/// Something else listens where Ollama should.
pub fn port_taken(addr: SocketAddr) -> Problem {
    Problem::new(
        "Another program uses Ollama's port",
        format!(
            "Ollama needs port {} on this PC, and another program uses it. Close that program, then try again.",
            addr.port()
        ),
        "retry",
    )
}

/// Windows did not start it: `error` is Windows' own number.
pub fn why_not_started(error: u32, program: &Path) -> Problem {
    let program = program.display();
    let (short, full) = match error {
        5 | 225 | 1260 | 4551 => (
            "Windows blocked Ollama",
            format!("Windows or an antivirus did not let Ollama start. Allow {program} there, then try again."),
        ),
        8 | 14 | 1450 | 1455 => (
            "Not enough memory",
            "Ollama could not start because this PC is out of memory. Close some apps, then try again.".into(),
        ),
        _ => (
            "Ollama did not start",
            format!("Windows could not start {program} (error {error}). Install Ollama again from ollama.com."),
        ),
    };
    Problem::new(short, full, "retry")
}

/// It ended by itself, more than once. `output`: what it printed.
pub fn why_ended(addr: SocketAddr, code: u32, output: &[String]) -> Problem {
    let last = output
        .iter()
        .rev()
        .find(|l| l.starts_with("Error") || l.contains("level=ERROR") || l.starts_with("panic"));
    if output
        .iter()
        .any(|l| l.contains("Only one usage of each socket address") || l.contains("forbidden by its access"))
    {
        return port_taken(addr);
    }
    let said = last
        .map(|l| format!(" It said: {}.", message(l).trim_end_matches('.')))
        .unwrap_or_default();
    Problem::new(
        "Ollama keeps stopping",
        format!(
            "Ollama ended by itself (code {code}) each time it was started.{said} Try again, or install Ollama again from ollama.com."
        ),
        "retry",
    )
}

pub fn too_slow(wait: Duration) -> Problem {
    Problem::new(
        "Ollama did not answer",
        format!(
            "Ollama was started but did not answer within {} seconds. Close some apps, then try again.",
            wait.as_secs()
        ),
        "retry",
    )
}

/// The words of a log line of Ollama: its `msg` and `error`, or all of it.
fn message(line: &str) -> String {
    let value = |key: &str| {
        let rest = &line[line.find(key)? + key.len()..];
        match rest.strip_prefix('"') {
            Some(quoted) => quoted.split('"').next().map(String::from),
            None => rest.split(' ').next().map(String::from),
        }
    };
    let words = [value(" msg="), value(" error="), value(" err=")];
    let words: Vec<String> = words.into_iter().flatten().collect();
    let text = if words.is_empty() {
        line.to_string()
    } else {
        words.join(": ")
    };
    text.trim_start_matches("Error: ").chars().take(200).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ollama_host_is_read_as_ollama_reads_it_and_stays_on_this_computer() {
        for (host, want) in [
            ("", "127.0.0.1:11434"),
            ("127.0.0.1", "127.0.0.1:11434"),
            ("127.0.0.1:11555", "127.0.0.1:11555"),
            (" \"localhost:8080\" ", "127.0.0.1:8080"),
            (":9000", "127.0.0.1:9000"),
            ("http://127.0.0.1:11434/", "127.0.0.1:11434"),
            ("http://localhost", "127.0.0.1:80"),
            ("0.0.0.0", "127.0.0.1:11434"),
            ("0.0.0.0:8000", "127.0.0.1:8000"),
            ("::1", "[::1]:11434"),
            ("[::1]:8000", "[::1]:8000"),
            ("[::]:8000", "127.0.0.1:8000"),
            ("127.0.0.1:nonsense", "127.0.0.1:11434"),
            // Somebody else's computer, or not plain HTTP: not for this app.
            ("192.168.1.5:11434", "127.0.0.1:11434"),
            ("ollama.example.com", "127.0.0.1:11434"),
            ("https://127.0.0.1:9000", "127.0.0.1:11434"),
        ] {
            assert_eq!(address(Some(host)).to_string(), want, "{host:?}");
        }
        assert_eq!(address(None).to_string(), "127.0.0.1:11434");
    }

    #[test]
    fn it_starts_small_local_and_without_the_users_keys() {
        let user = Environment::of([
            ("Path", "C:\\bin"),
            ("OPENAI_API_KEY", "sk-secret"),
            ("OLLAMA_DEBUG", "2"),
            ("OLLAMA_DEBUG_LOG_REQUESTS", "1"),
            ("OLLAMA_HOST", "0.0.0.0"),
            ("OLLAMA_NUM_PARALLEL", "8"),
            ("OLLAMA_CONTEXT_LENGTH", "8192"),
        ]);
        let env = environment(user, address(None), Some(Path::new("H:\\models")));
        let get = |name| env.get(name).map(|v| v.to_string_lossy().into_owned());
        assert_eq!(get("OLLAMA_HOST").as_deref(), Some("127.0.0.1:11434"));
        assert_eq!(get("OLLAMA_MODELS").as_deref(), Some("H:\\models"));
        assert_eq!(get("OLLAMA_NUM_PARALLEL").as_deref(), Some("1"));
        assert_eq!(get("OLLAMA_MAX_LOADED_MODELS").as_deref(), Some("1"));
        assert_eq!(get("OLLAMA_NO_CLOUD").as_deref(), Some("1"));
        assert_eq!(get("OLLAMA_KEEP_ALIVE").as_deref(), Some("30m"));
        assert_eq!(
            get("OLLAMA_CONTEXT_LENGTH").as_deref(),
            Some("8192"),
            "the user's own choice"
        );
        assert_eq!(get("PATH").as_deref(), Some("C:\\bin"));
        for gone in ["OPENAI_API_KEY", "OLLAMA_DEBUG", "OLLAMA_DEBUG_LOG_REQUESTS"] {
            assert_eq!(get(gone), None, "{gone}");
        }
        let env = environment(Environment::default(), address(None), None);
        assert!(env.get("OLLAMA_MODELS").is_none(), "Ollama's own default");
    }

    /// Ollama 0.40.24, shortened.
    const TAGS: &str = r#"{"models":[
        {"name":"LiquidAI/lfm2.5-350m:q4_0","model":"LiquidAI/lfm2.5-350m:q4_0","size":219310661,"digest":"43a2",
         "details":{"family":"lfm2","families":["lfm2"]},"capabilities":["tools","thinking","completion"]},
        {"name":"qwen3-vl:4b-instruct","size":3300000000,"digest":"b1","details":{"families":null},
         "capabilities":["completion","vision"]},
        {"name":"all-minilm:22m","size":45960996,"digest":"c1","details":{"families":["bert"]},"capabilities":["embedding"]},
        {"name":"gpt-oss:120b-cloud","size":382,"digest":"d1","remote_host":"https://ollama.com:443","remote_model":"gpt-oss:120b"},
        {"name":"old:cloud","size":382,"digest":"d2"},
        {"name":"llava:7b","size":4700000000,"digest":"e1","details":{"families":["llama","clip"]}},
        {"name":"mystery:1b","size":1,"digest":"f1"},
        {"size":3}
    ]}"#;
    const PS: &str =
        r#"{"models":[{"name":"qwen3-vl:4b-instruct","size":310619667,"expires_at":"2026-12-19T01:09:58Z"}]}"#;

    #[test]
    fn the_list_says_what_is_here_what_sees_and_what_is_loaded() {
        let list = models(&TAGS.parse().unwrap(), &PS.parse().unwrap());
        let names: Vec<_> = list.iter().map(|l| l.model.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "LiquidAI/lfm2.5-350m:q4_0",
                "qwen3-vl:4b-instruct",
                "all-minilm:22m",
                "llava:7b",
                "mystery:1b"
            ],
            "nothing that runs on Ollama's servers"
        );
        let (text, sees, search, old, mystery) = (&list[0], &list[1], &list[2], &list[3], &list[4]);
        assert!(!text.model.vision && !text.model.loaded && text.answers());
        assert_eq!((text.model.bytes, text.digest.as_str()), (219_310_661, "43a2"));
        assert!(sees.model.vision && sees.model.loaded && sees.answers());
        assert!(!search.answers(), "it only makes embeddings");
        assert!(
            old.can.is_none() && old.model.vision && old.answers(),
            "a guess until /api/show"
        );
        assert!(mystery.can.is_none() && !mystery.model.vision && mystery.answers());
        let mut asked = mystery.clone();
        asked.learn(abilities(&json!({"capabilities": ["completion", "vision"]})).unwrap());
        assert!(asked.model.vision);
        assert!(models(&json!({"models": null}), &json!([])).is_empty());
        assert!(models(&json!("nonsense"), &json!(null)).is_empty());
    }

    #[test]
    fn only_ollama_has_ollamas_version() {
        assert_eq!(version(&json!({"version": "0.40.24"})).as_deref(), Some("0.40.24"));
        for other in [json!({}), json!({"version": 3}), json!([]), json!({"version": ""})] {
            assert_eq!(version(&other), None);
        }
    }

    #[test]
    fn a_load_that_failed_says_why_and_what_to_do() {
        let bad = r#"{"error":"read GGUF metadata \"C:\\Users\\x\\blobs\\sha256-85e3\": unsupported tensor \"blk.0\" offset+size exceeds file size"}"#;
        for (status, body, want) in [
            (404, r#"{"error":"model 'nothere:1b' not found"}"#, LoadFailure::Missing),
            (
                404,
                r#"{"error":"model \"a:b\" not found, try pulling it first"}"#,
                LoadFailure::Missing,
            ),
            (500, bad, LoadFailure::Damaged),
            (
                500,
                r#"{"error":"read GGUF metadata \"x\": unsupported file type [0 0 0 0]"}"#,
                LoadFailure::Damaged,
            ),
            (
                500,
                r#"{"error":"model is too large for system memory"}"#,
                LoadFailure::Memory,
            ),
            (
                500,
                r#"{"error":"model requires more system memory (5.6 GiB) than is available (2.3 GiB)"}"#,
                LoadFailure::Memory,
            ),
            (
                500,
                r#"{"error":"model runner has unexpectedly stopped, this may be due to resource limitations or an internal error, check ollama server logs for details"}"#,
                LoadFailure::Memory,
            ),
            (
                500,
                r#"{"error":"llama-server process has terminated: exit status 0xc0000005"}"#,
                LoadFailure::Crashed,
            ),
            (
                400,
                r#"{"error":"\"all-minilm:22m\" does not support generate"}"#,
                LoadFailure::NoAnswers,
            ),
            (
                500,
                r#"{"error":"error loading model architecture: unknown model architecture: 'new'"}"#,
                LoadFailure::OldOllama,
            ),
            (500, r#"{"error":"something else"}"#, LoadFailure::Other),
        ] {
            let error = error_of(body);
            let failure = load_failure(status, &error);
            assert_eq!(failure, want, "{body}");
            let p = load_problem("a:b", failure, &error);
            assert!(
                p.short.chars().count() <= 40 && p.full.contains("a:b") && p.action == "model",
                "{p:?}"
            );
            assert!(p.full.contains("Settings > Model"), "what to do: {}", p.full);
        }
        assert_eq!(error_of("<html>\n 502 </html>"), "<html> 502 </html>");
        assert_eq!(
            error_of(r#"{"error":{"message":"as OpenAI writes it"}}"#),
            "as OpenAI writes it"
        );
        assert_eq!(error_of(&"x".repeat(1000)).len(), 300);
    }

    #[test]
    fn the_layers_of_a_download_are_one_value() {
        let line = r#"{"status":"pulling 8664","digest":"sha256:8664","total":30000000,"completed":6600000}"#;
        let layer = Step::Layer {
            digest: "sha256:8664".into(),
            total: 30_000_000,
            done: 6_600_000,
        };
        assert_eq!(step(line), layer);
        let none_yet = r#"{"status":"pulling d80d","digest":"sha256:d80d","total":19}"#;
        assert!(matches!(step(none_yet), Step::Layer { total: 19, done: 0, .. }));
        assert_eq!(step(r#"{"status":"pulling manifest"}"#), Step::Other);
        assert_eq!(step(r#"{"status":"success"}"#), Step::Success);
        assert_eq!(step(r#"{"error":"no"}"#), Step::Failed("no".into()));
        assert_eq!(step("nonsense"), Step::Other);

        let mut l = Layers::default();
        assert_eq!(l.value(), 0.0);
        l.add("a", 900, 450);
        assert_eq!(l.value(), 0.5);
        l.add("a", 900, 300);
        assert_eq!(l.value(), 0.5, "a break does not move the bar back");
        l.add("a", 900, 900);
        assert_eq!(l.value(), 0.99, "not over before Ollama says so");
        l.add("b", 100, 0);
        assert_eq!(l.value(), 0.9, "a layer nobody knew of");
        l.add("b", 100, 50);
        assert_eq!((l.value(), l.total() - l.done()), (0.95, 50));
    }

    #[test]
    fn a_break_is_tried_again_and_a_wrong_name_is_not() {
        for again in [
            r#"pull model manifest: Get "https://registry.ollama.ai/v2/library/x/manifests/latest": dial tcp: lookup registry.ollama.ai: no such host"#,
            "pull model manifest: Get \"http://127.0.0.1:5599/v2/library/tiny/manifests/latest\": dial tcp 127.0.0.1:5599: connectex: No connection could be made because the target machine actively refused it.",
            "max retries exceeded: unexpected EOF",
            "digest mismatch, file must be downloaded again",
            "read tcp 10.0.0.2:1->2.2.2.2:443: wsarecv: An existing connection was forcibly closed by the remote host.",
            "unexpected status code 503",
        ] {
            assert_eq!(pull_failure("a:b", again), PullFailure::Again, "{again}");
        }
        for (stop, says) in [
            ("pull model manifest: file does not exist", "no model a:b"),
            (
                "write H:\\x-partial: There is not enough space on the disk.",
                "not enough free space",
            ),
            ("invalid model name", "not the name"),
            ("this model requires a newer version of Ollama", "newer Ollama"),
            ("pull model manifest: unauthorized", "not open"),
            ("what is this", "what is this"),
        ] {
            let PullFailure::Stop(why) = pull_failure("a:b", stop) else {
                panic!("{stop} cannot get better");
            };
            assert!(why.contains(says) && why.contains("a:b"), "{why}");
        }
    }

    #[test]
    fn a_download_that_cannot_fit_says_so_with_numbers() {
        let folder = Path::new(if cfg!(windows) { "H:\\ollama\\models" } else { "/models" });
        assert_eq!(too_large("a:b", 3_300_000_000, 50_000_000_000, folder), None);
        assert_eq!(too_large("a:b", 0, 0, folder), None, "everything is here already");
        let why = too_large("a:b", 3_300_000_000, 2_000_000_000, folder).unwrap();
        assert!(why.contains("3.8 GB") && why.contains("2.0 GB is free"), "{why}");
        assert!(!cfg!(windows) || why.contains("drive H:"), "{why}");
        assert!(
            too_large("a:b", 1_000, 100_000_000, folder).is_some(),
            "some room stays free"
        );
        assert_eq!((size(219_310_661), size(1)), ("220 MB".into(), "1 MB".into()));
    }

    #[test]
    fn a_few_starts_then_no_more() {
        let start = Instant::now();
        let mut r = Starts::default();
        let waits: Vec<_> = (0..5).map(|i| r.next(start + Duration::from_secs(i))).collect();
        assert_eq!((waits[0], waits[4]), (Some(Duration::ZERO), None));
        assert!(waits[..4].is_sorted() && waits[3].is_some());
        // Long after that it may fail again.
        assert!(r.next(start + WITHIN + Duration::from_secs(5)).is_some());
    }

    #[test]
    fn it_is_looked_for_where_the_user_said_then_where_it_usually_is() {
        let path = |s: &str| {
            if cfg!(windows) {
                format!("C:\\{s}")
            } else {
                format!("/{s}")
            }
        };
        let list =
            |folders: &[&str]| std::env::join_paths(folders.iter().map(|f| path(f)).chain(["here".into()])).unwrap();
        let on_path = [list(&["bin", "ollama"]), list(&["ollama", "user"])];
        let installed = [PathBuf::from(path("Programs"))];
        let found = |chosen: &str| -> Vec<PathBuf> { candidates(chosen, &on_path, &installed) };
        let want = |folders: &[&str]| -> Vec<PathBuf> {
            folders.iter().map(|f| PathBuf::from(path(f)).join(PROGRAM)).collect()
        };
        assert_eq!(
            found(""),
            want(&["bin", "ollama", "user", "Programs"]),
            "once each, and no relative folder"
        );
        assert_eq!(found(&format!(" \"{}\" ", path("mine")))[..2], want(&["mine", "bin"]));
        let itself = PathBuf::from(path("mine")).join("Ollama.EXE");
        assert_eq!(found(itself.to_str().unwrap())[0], want(&["mine"])[0]);
        assert_eq!(found("somewhere")[0], want(&["bin"])[0]);
    }

    #[test]
    fn every_way_not_to_run_has_its_words() {
        let addr = address(None);
        let lines = |text: &str| text.lines().map(String::from).collect::<Vec<_>>();
        let taken = lines(
            "Error: listen tcp 127.0.0.1:11434: bind: Only one usage of each socket address (protocol/network address/port) is normally permitted.",
        );
        assert_eq!(why_ended(addr, 1, &taken), port_taken(addr));
        let log = lines(
            "time=2026-12-19T00:39:53.204+05:30 level=ERROR source=x.go:1 msg=\"no models folder\" error=\"access is denied.\"\nsrv x",
        );
        let ended = why_ended(addr, 2, &log);
        assert!(
            ended.full.contains("It said: no models folder: access is denied. Try"),
            "{}",
            ended.full
        );
        assert!(
            why_ended(addr, 2, &lines("Error: mkdir Q:\\x: not found"))
                .full
                .contains("It said: mkdir Q:\\x: not found.")
        );
        let exe = Path::new("H:\\ollama\\ollama.exe");
        for p in [
            not_running(addr),
            not_installed(""),
            not_installed("H:\\nothing"),
            port_taken(addr),
            why_not_started(1260, exe),
            why_not_started(8, exe),
            why_not_started(193, exe),
            ended,
            too_slow(Duration::from_secs(120)),
        ] {
            assert!(p.short.chars().count() <= 40, "{p:?}");
            assert!(
                p.full.ends_with('.') && !p.full.contains("  ") && !p.action.is_empty(),
                "{p:?}"
            );
        }
        assert!(
            not_installed("H:\\nothing")
                .full
                .contains("H:\\nothing has no ollama.exe")
        );
        assert!(why_not_started(225, exe).full.contains("Allow H:\\ollama\\ollama.exe"));
    }

    #[test]
    fn a_model_on_somebody_elses_computer_is_known_by_its_name() {
        assert!(in_the_cloud("gpt-oss:120b-cloud") && in_the_cloud("kimi-k2:cloud"));
        assert!(!in_the_cloud("cloud:1b") && !in_the_cloud("cloud") && !in_the_cloud("x/y:q4_0"));
    }
}
