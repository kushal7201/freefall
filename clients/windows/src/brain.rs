//! The bundled brain (public #1213).
//!
//! The MSI puts the client in `bin\` (on PATH) and the brain's Python one
//! folder up, in `brain\python\`. A client started by hand connected to a
//! brain nobody had started and stopped at "connection refused". Now, when
//! nothing listens at `--brain` and the bundled brain is there, the client
//! starts it, waits until it listens, and stops it when the run ends, as the
//! Linux AppImage's AppRun does. If the brain exits first, or never listens,
//! the error carries the brain's own output.
//!
//! The app's engine starts the same brain its own way (`services/brain.rs`):
//! watched while it runs, with the models and the keys picked in the app. What
//! it is started with and what its end means is decided here too.
//!
//! OS-neutral: the tests stand a shell script in for the brain's Python.

use std::io::{BufRead, BufReader, Read};
use std::net::{SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use freefall_client_core::app::services::{BrainSpec, Problem};
use freefall_client_core::owner::{self, Listener, Place};
use freefall_client_core::transport::{Incoming, Transport, WsTransport};

use crate::services::environment::Environment;

/// How long a brain may take to listen. Its first start can be slow while
/// Windows scans the files; the Start menu entry waits as long.
pub const START_WAIT: Duration = Duration::from_secs(60);
/// The most brain output lines kept for an error (the last ones).
const KEEP_LINES: usize = 200;

/// The bundled brain's Python for the client at `exe`:
/// `<install>\bin\freefall-windows.exe` -> `<install>\brain\python\python.exe`.
/// None outside an install (a cargo build, a copied binary).
pub fn bundled_python(exe: &Path) -> Option<PathBuf> {
    let python = exe.parent()?.parent()?.join("brain").join("python").join("python.exe");
    python.is_file().then_some(python)
}

/// The brain command `freefall-brain.cmd` runs, on `addr`.
/// `token`: the owner token the brain proves to this client.
pub fn command(python: &Path, addr: SocketAddr, token: &str) -> Command {
    let mut cmd = Command::new(python);
    // -I: isolated, so user site-packages, PYTHONPATH and PYTHONUSERBASE
    // cannot load code into the brain (as freefall-brain.cmd).
    cmd.args(["-I", "-B", "-m", "freefall.cli", "serve", "--host"])
        .arg(addr.ip().to_string())
        .arg("--port")
        .arg(addr.port().to_string())
        // The brain keeps the shell's keys (the planner's key lives there),
        // but uses a hosted safety checker or speech-to-text only when the
        // user named one (config file, FREEFALL_DECIDER / _STT): a key
        // in the environment alone never sends anything to its company.
        .arg("--only-named-hosted")
        // The brain exits when its stdin closes: when this client exits,
        // even if it crashes, so no brain outlives the run.
        .env("FREEFALL_EXIT_WITH_APP", "1")
        // A brain given an owner token serves only the app holding it.
        // The brain reads it once and removes it from its environment.
        .env(owner::TOKEN_ENV, token);
    cmd
}

/// The same brain for the app: the planner, speech-to-text and language the
/// user picked. `stt`: never empty, "off" for none. Values go as `--flag=value`
/// so that one that starts with a dash stays a value.
pub fn app_args(addr: SocketAddr, spec: &BrainSpec, stt: &str) -> Vec<String> {
    // -I and -B as above. -u and utf8: the engine reads what the brain prints
    // as it comes, and -I makes Python ignore the variables for both.
    let flags = "-I -B -u -X utf8 -m freefall.cli serve --only-named-hosted";
    let mut args: Vec<String> = flags.split(' ').map(String::from).collect();
    args.push(format!("--host={}", addr.ip()));
    args.push(format!("--port={}", addr.port()));
    // As the Mac app: a model the user's config file names for the same
    // service wins over the app's.
    args.push(format!("--app-provider={}", spec.provider));
    args.push(format!("--stt={stt}"));
    // The brain refuses to start with a language it cannot read.
    let code = spec.stt_language.split(['-', '_']).next().unwrap_or("");
    if (2..=3).contains(&code.len()) && code.bytes().all(|b| b.is_ascii_alphabetic()) {
        args.push(format!("--stt-language={code}"));
    }
    args
}

/// The variable that holds a vendor's key, by the names a spec can start with
/// (`config.py` DEFAULT_KEY_ENVS, `cli.py` _key_vendor).
const KEYS: &[(&str, &[&str])] = &[
    (
        "OPENAI_API_KEY",
        &[
            "openai",
            "openai-responses",
            "openai-realtime",
            "realtime",
            "openai-decisions",
            "decisions",
        ],
    ),
    ("ANTHROPIC_API_KEY", &["anthropic", "claude"]),
    (
        "GEMINI_API_KEY",
        &[
            "gemini",
            "google",
            "gemini-live",
            "gemini-duplex",
            "gemini-computer-use",
            "gemini-decision",
        ],
    ),
    ("OPENROUTER_API_KEY", &["openrouter"]),
    ("DEEPSEEK_API_KEY", &["deepseek"]),
    ("AI_GATEWAY_API_KEY", &["vercel"]),
    ("OPENAI_COMPATIBLE_API_KEY", &["openai-compatible"]),
    ("DEEPGRAM_API_KEY", &["deepgram"]),
    ("TYPESAFE_API_KEY", &["jev", "typesafe"]),
    ("DASHSCOPE_API_KEY", &["dashscope", "qwen", "qwen-omni"]),
];

/// Every key the app may have saved.
pub fn key_names() -> impl Iterator<Item = &'static str> {
    KEYS.iter().map(|(name, _)| *name)
}

/// The key that `spec` (`vendor:model`, or the vendor alone) needs; None for
/// what runs on this computer.
pub fn key_name(spec: &str) -> Option<&'static str> {
    let vendor = spec.split(':').next().unwrap_or("").trim().to_lowercase();
    let (name, _) = KEYS.iter().find(|(_, vendors)| vendors.contains(&vendor.as_str()))?;
    Some(name)
}

/// The keys the brain for `spec` gets, and no others: a key that is saved but
/// not used stays in Credential Manager.
pub fn keys_for(spec: &BrainSpec) -> Vec<&'static str> {
    let mut names: Vec<&str> = Vec::new();
    for name in [&spec.provider, &spec.stt, &spec.live]
        .into_iter()
        .filter_map(|s| key_name(s))
    {
        if !names.contains(&name) {
            names.push(name);
        }
    }
    names
}

/// Whether a variable (its name in capitals) holds an API key: none of the
/// user's own reaches a program the app starts.
pub fn is_key(name: &str) -> bool {
    name.ends_with("_API_KEY") || name == "FREEFALL_DEXTER_KEY"
}

/// The environment of the app's brain: the user's without API keys, plus
/// `keys` (what Credential Manager held a moment ago), their names so that the
/// brain can say what is missing, and the owner token.
/// `ollama`: where Ollama listens, when the planner runs on it.
pub fn app_environment(
    mut env: Environment,
    token: &str,
    keys: Vec<(&'static str, String)>,
    ollama: Option<SocketAddr>,
) -> Environment {
    env.remove(|name| is_key(name) || name == owner::TOKEN_ENV || name == owner::BRAIN_ENV);
    let names: Vec<&str> = keys.iter().map(|(name, _)| *name).collect();
    env.set("FREEFALL_APP_KEYS", names.join(","));
    for (name, key) in keys {
        env.set(name, key);
    }
    env.set("FREEFALL_EXIT_WITH_APP", "1");
    env.set(owner::TOKEN_ENV, token);
    if let Some(addr) = ollama
        && env.get(OLLAMA_URL_ENV).is_none()
    {
        // Also for the usual port: the brain's own default says localhost,
        // which Windows first looks for at ::1, a quarter of a second each time.
        env.set(OLLAMA_URL_ENV, format!("http://{addr}/v1"));
    }
    env
}

const OLLAMA_URL_ENV: &str = "FREEFALL_OLLAMA_BASE_URL";

/// What listens at `addr`, as [`owner::listener`], except that a brain which
/// serves only the app that started it counts as another program: the one of
/// another Windows user, or of an app that is just closing. It would refuse us.
pub fn listener(addr: SocketAddr, timeout: Duration) -> Listener {
    match owner::listener(addr, timeout) {
        Listener::Freefall if serves_only_its_app(addr, timeout) => Listener::Other,
        found => found,
    }
}

/// Asks for a session that no brain grants (`modes` is no list). One that
/// belongs to an app checks for the owner first and says so.
fn serves_only_its_app(addr: SocketAddr, timeout: Duration) -> bool {
    let Ok(mut ws) = WsTransport::connect(&owner::url(addr), timeout) else {
        return false;
    };
    let ask = r#"{"type":"session.create","data":{"modes":""}}"#;
    if ws.send_text(ask.into()).is_err() {
        return false;
    }
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        match ws.recv(Duration::from_millis(50)) {
            Ok(Some(Incoming::Closed)) => {
                return ws
                    .close_reason()
                    .is_some_and(|why| why.contains("only the app that started it"));
            }
            Ok(_) => {}
            Err(_) => return false,
        }
    }
    false
}

/// Whether the brain's output says that its port was taken in the meantime.
pub fn port_was_taken(output: &[String]) -> bool {
    output
        .iter()
        .any(|l| l.starts_with("error: port ") && l.contains("already in use"))
}

const REINSTALL: &str = "Install Freefall again: your settings stay.";

/// There is no bundled brain next to the client.
pub fn not_installed() -> Problem {
    Problem::new(
        "Freefall's brain is missing",
        format!("The part of Freefall that plans is not in its folder. {REINSTALL}"),
        "retry",
    )
}

/// Windows did not start the brain's Python: `error` is Windows' own number.
pub fn why_not_started(error: u32, python: &Path) -> Problem {
    match error {
        2 | 3 => not_installed(),
        // Access denied, a virus found, a policy, Smart App Control.
        5 | 225 | 1260 | 4551 => blocked(python),
        // Not enough memory, or the page file is too small.
        8 | 14 | 1450 | 1455 => no_memory(),
        // Not a program, or one for another kind of processor.
        193 | 216 => damaged(),
        _ => Problem::new(
            "Freefall's brain did not start",
            format!(
                "Windows could not start Freefall's brain (error {error}). Try again. If it stays like this, {}",
                lower(REINSTALL)
            ),
            "retry",
        ),
    }
}

/// Why the brain is gone, from its exit code and the lines it printed.
/// `listened`: it answered before. `said`: the last of those lines that may be
/// shown (never what the user asked).
pub fn why_ended(code: u32, output: &[String], said: Option<&str>, listened: bool) -> Problem {
    let has = |words: &str| output.iter().any(|l| l.contains(words));
    // What Windows itself ends a program with (NTSTATUS).
    match code {
        0xC000_0135 => return no_runtime(),
        0xC000_007B | 0xC000_0139 | 0xC000_0142 => return damaged(),
        0xC000_0017 | 0xC000_012D => return no_memory(),
        0xC000_0022 | 0xC0E9_0002 => return blocked(Path::new("Freefall")),
        _ => {}
    }
    if has("Application Control policy has blocked") || has("blocked by group policy") {
        return blocked(Path::new("Freefall"));
    }
    if has("DLL load failed") {
        return no_runtime();
    }
    if has("ModuleNotFoundError") || has("No module named") || has("Fatal Python error") || has("SyntaxError") {
        return damaged();
    }
    if has("MemoryError") || has("not enough memory") {
        return no_memory();
    }
    if let Some(line) = output.iter().rev().find(|l| l.starts_with("error: cannot read config")) {
        return Problem::new(
            "The brain's config file has an error",
            format!(
                "{}. Correct that file or delete it, then try again.",
                line["error: ".len()..].trim_end_matches('.')
            ),
            "retry",
        );
    }
    let said = said
        .map(|s| format!(" It said: {}.", s.trim_end_matches('.')))
        .unwrap_or_default();
    if listened {
        Problem::new(
            "Freefall's brain stopped",
            format!(
                "Freefall's brain stopped by itself (code {}).{said} Try again.",
                code_text(code)
            ),
            "retry",
        )
    } else {
        Problem::new(
            "Freefall's brain did not start",
            format!(
                "Freefall's brain ended while it started (code {}).{said} Try again. If it stays like this, {}",
                code_text(code),
                lower(REINSTALL)
            ),
            "retry",
        )
    }
}

/// It runs and does not answer.
pub fn too_slow(wait: Duration, said: Option<&str>) -> Problem {
    let said = said
        .map(|s| format!(" It said: {}.", s.trim_end_matches('.')))
        .unwrap_or_default();
    Problem::new(
        "Freefall's brain did not answer",
        format!(
            "Freefall's brain started but did not answer within {} seconds.{said} Close some apps and try again: \
             the first start takes the longest.",
            wait.as_secs()
        ),
        "retry",
    )
}

fn blocked(program: &Path) -> Problem {
    Problem::new(
        "Windows blocked Freefall's brain",
        format!(
            "Windows or an antivirus did not let Freefall's brain start. Allow {} there, then try again.",
            program.display()
        ),
        "retry",
    )
}

fn no_memory() -> Problem {
    Problem::new(
        "Not enough memory",
        "Freefall's brain could not run because this PC is out of memory. Close some apps, then try again.",
        "retry",
    )
}

fn damaged() -> Problem {
    Problem::new(
        "Freefall's brain is damaged",
        format!("Files of Freefall's brain are missing or damaged. {REINSTALL}"),
        "retry",
    )
}

fn no_runtime() -> Problem {
    Problem::new(
        "Visual C++ runtime missing",
        "Freefall's brain needs the Microsoft Visual C++ runtime, and Windows did not find it. Install it from \
         aka.ms/vs/17/release/vc_redist.x64.exe, then try again. If it is installed already, install Freefall again.",
        "retry",
    )
}

/// Windows' own codes are written in hexadecimal, a program's are not.
fn code_text(code: u32) -> String {
    if code >= 0x8000_0000 {
        format!("{code:#X}")
    } else {
        code.to_string()
    }
}

fn lower(sentence: &str) -> String {
    let mut chars = sentence.chars();
    chars
        .next()
        .map_or(String::new(), |c| c.to_lowercase().collect::<String>() + chars.as_str())
}

/// Whether something accepts connections at `addr`.
pub fn listening(addr: SocketAddr) -> bool {
    TcpStream::connect_timeout(&addr, Duration::from_millis(300)).is_ok()
}

/// A brain this client started. Dropping it stops the brain.
pub struct StartedBrain {
    child: Child,
    output: Arc<Mutex<Vec<String>>>,
    readers: Vec<JoinHandle<()>>,
}

impl StartedBrain {
    /// Start `cmd` and wait up to `wait` for it to listen at `addr`. The
    /// error says why it did not, with what the brain printed.
    pub fn start(mut cmd: Command, addr: SocketAddr, wait: Duration) -> Result<Self, String> {
        let mut child = cmd
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| {
                format!(
                    "cannot start the bundled brain ({}): {e}",
                    cmd.get_program().to_string_lossy()
                )
            })?;
        let output = Arc::new(Mutex::new(Vec::new()));
        let mut readers = Vec::new();
        if let Some(out) = child.stdout.take() {
            readers.push(read_lines(out, output.clone()));
        }
        if let Some(err) = child.stderr.take() {
            readers.push(read_lines(err, output.clone()));
        }
        let mut brain = StartedBrain { child, output, readers };
        let start = Instant::now();
        loop {
            if let Ok(Some(status)) = brain.child.try_wait() {
                brain.stop();
                return Err(format!(
                    "the brain exited ({}) before it listened on {addr}.{}",
                    describe(status),
                    brain.printed()
                ));
            }
            if listening(addr) {
                return Ok(brain);
            }
            if start.elapsed() >= wait {
                brain.stop();
                return Err(format!(
                    "the brain did not listen on {addr} within {} s, so it was stopped.{}",
                    wait.as_secs(),
                    brain.printed()
                ));
            }
            std::thread::sleep(Duration::from_millis(200));
        }
    }

    /// The brain's notes so far (missing keys, the checker it fell back to).
    pub fn notes(&self) -> Vec<String> {
        let lines = self.output.lock().unwrap_or_else(|e| e.into_inner());
        lines.iter().filter(|l| l.starts_with("note:")).cloned().collect()
    }

    /// When the brain has exited during the run: why, with its output.
    pub fn exited(&mut self) -> Option<String> {
        let status = self.child.try_wait().ok().flatten()?;
        self.stop();
        Some(format!(
            "the brain exited ({}) during the run.{}",
            describe(status),
            self.printed()
        ))
    }

    /// Stop the brain and collect the rest of its output. Safe to repeat.
    fn stop(&mut self) {
        drop(self.child.stdin.take());
        let _ = self.child.kill();
        let _ = self.child.wait();
        for reader in self.readers.drain(..) {
            let _ = reader.join();
        }
    }

    /// What the brain printed, one `brain:` line each, for an error.
    fn printed(&self) -> String {
        let lines = self.output.lock().unwrap_or_else(|e| e.into_inner());
        if lines.is_empty() {
            return " It printed nothing.".into();
        }
        let mut text = String::from(" Its output:");
        for line in lines.iter() {
            text.push_str("\nbrain: ");
            text.push_str(line);
        }
        text
    }
}

impl Drop for StartedBrain {
    fn drop(&mut self) {
        self.stop();
    }
}

fn read_lines(stream: impl Read + Send + 'static, output: Arc<Mutex<Vec<String>>>) -> JoinHandle<()> {
    std::thread::spawn(move || {
        let mut reader = BufReader::new(stream);
        let mut buf = Vec::new();
        while matches!(reader.read_until(b'\n', &mut buf), Ok(n) if n > 0) {
            let line = String::from_utf8_lossy(&buf).trim_end().to_string();
            buf.clear();
            let mut lines = output.lock().unwrap_or_else(|e| e.into_inner());
            lines.push(line);
            if lines.len() > KEEP_LINES {
                lines.remove(0);
            }
        }
    })
}

fn describe(status: ExitStatus) -> String {
    match status.code() {
        Some(code) => format!("exit code {code}"),
        None => "stopped by a signal".into(),
    }
}

/// The brain a real run talks to.
pub struct Ensured {
    /// The brain this run started; dropping it stops the brain.
    pub started: Option<StartedBrain>,
    /// Where to connect: the asked URL, or the next free port when another
    /// program holds the asked one.
    pub url: String,
    /// The token the brain must prove (None: a brain this run did not start).
    pub owner_token: Option<String>,
}

/// How long one probe of the brain port may take.
pub const PROBE_WAIT: Duration = Duration::from_secs(1);

/// Before a run. A launcher (the Start menu entry) that started a brain for
/// `url` gave its token in the environment: while something listens there,
/// that brain must prove it. Otherwise,
/// in an install, start the bundled brain with a fresh owner token when
/// nothing listens at `url`, or on the next free port when another program
/// (not a Freefall brain) holds it. A Freefall brain someone else runs is
/// used as it is, unverified. Outside an install nothing is started.
pub fn ensure(url: &str, exe: &Path, wait: Duration) -> Result<Ensured, String> {
    ensure_with(url, exe, wait, owner::from_env(url))
}

/// [`ensure`] with the launcher's token for `url` (None: no launcher).
pub fn ensure_with(url: &str, exe: &Path, wait: Duration, launcher: Option<String>) -> Result<Ensured, String> {
    let unverified = || Ensured {
        started: None,
        url: url.to_string(),
        owner_token: None,
    };
    let addr = freefall_client_core::transport::loopback_addr(url)?;
    // The launcher's brain, while it still listens. If it has gone (its
    // window was closed), start our own below with a fresh token, as when no
    // launcher was involved.
    if let Some(token) = launcher
        && listening(addr)
    {
        return Ok(Ensured {
            owner_token: Some(token),
            ..unverified()
        });
    }
    let Some(python) = bundled_python(exe) else {
        return Ok(unverified());
    };
    match owner::place(addr, &|a| listener(a, PROBE_WAIT))? {
        Place::Use(_) => Ok(unverified()),
        Place::Start { addr, moved } => {
            if let Some(note) = moved {
                eprintln!("{note}");
            }
            eprintln!("Starting the bundled brain on {addr}. It stops when this run ends.");
            let token = owner::random_hex()?;
            let started = StartedBrain::start(command(&python, addr, &token), addr, wait)?;
            Ok(Ensured {
                started: Some(started),
                url: owner::url(addr),
                owner_token: Some(token),
            })
        }
    }
}

/// The hint added to "cannot reach the brain" when this client did not
/// start one (no bundled brain next to it, or a brain that stopped).
pub const START_HINT: &str = "Start the brain first: run freefall-brain.cmd in another terminal and leave it open, \
     or start Freefall from the Start menu. If you pass --brain with another port, give the brain the same port \
     (freefall-brain.cmd --port N).";

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    fn free_addr() -> SocketAddr {
        TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap()
    }

    #[test]
    fn the_bundled_python_is_one_folder_above_bin() {
        let root = std::env::temp_dir().join(format!("freefall-brain-layout-{}", std::process::id()));
        let python = root.join("brain").join("python");
        std::fs::create_dir_all(&python).unwrap();
        std::fs::create_dir_all(root.join("bin")).unwrap();
        let exe = root.join("bin").join("freefall-windows.exe");
        assert_eq!(bundled_python(&exe), None, "no python.exe yet");
        std::fs::write(python.join("python.exe"), b"").unwrap();
        assert_eq!(bundled_python(&exe), Some(python.join("python.exe")));
        assert_eq!(bundled_python(Path::new("freefall-windows.exe")), None);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn the_command_is_freefall_brain_cmd_on_the_clients_port() {
        let addr: SocketAddr = "127.0.0.1:8799".parse().unwrap();
        let cmd = command(Path::new("python.exe"), addr, &"a".repeat(64));
        let args: Vec<_> = cmd.get_args().map(|a| a.to_string_lossy().into_owned()).collect();
        assert_eq!(
            args,
            [
                "-I",
                "-B",
                "-m",
                "freefall.cli",
                "serve",
                "--host",
                "127.0.0.1",
                "--port",
                "8799",
                "--only-named-hosted"
            ]
        );
        let envs: Vec<_> = cmd.get_envs().collect();
        assert!(envs.contains(&("FREEFALL_EXIT_WITH_APP".as_ref(), Some("1".as_ref()))));
        let token = "a".repeat(64);
        assert!(envs.contains(&("FREEFALL_OWNER_TOKEN".as_ref(), Some(token.as_ref()))));
    }

    fn spec(provider: &str, stt: &str, live: &str) -> BrainSpec {
        BrainSpec {
            provider: provider.into(),
            stt: stt.into(),
            live: live.into(),
            ..BrainSpec::default()
        }
    }

    #[test]
    fn the_apps_brain_is_the_same_one_with_the_users_choices() {
        let addr: SocketAddr = "127.0.0.1:8766".parse().unwrap();
        let mut s = spec("ollama:qwen3-vl:4b-instruct", "", "local");
        s.stt_language = "pt-BR".into();
        assert_eq!(
            app_args(addr, &s, "off").join(" "),
            "-I -B -u -X utf8 -m freefall.cli serve --only-named-hosted --host=127.0.0.1 --port=8766 \
             --app-provider=ollama:qwen3-vl:4b-instruct --stt=off --stt-language=pt"
        );
        for bad in ["", "x", "english", "--port", "1a"] {
            s.stt_language = bad.into();
            assert!(
                !app_args(addr, &s, "off").iter().any(|a| a.contains("language")),
                "{bad}"
            );
        }
        // A value cannot become a flag.
        let args = app_args(addr, &spec("--decider", "", ""), "--stt");
        assert!(args.contains(&"--app-provider=--decider".into()) && args.contains(&"--stt=--stt".into()));
    }

    #[test]
    fn only_the_keys_of_the_chosen_services_go_to_the_brain() {
        assert_eq!(keys_for(&spec("ollama:x", "whisper:small", "local")), [""; 0]);
        assert_eq!(keys_for(&spec("openrouter:a/b", "", "")), ["OPENROUTER_API_KEY"]);
        assert_eq!(
            keys_for(&spec(
                "openai:gpt-6-luna",
                "openai:gpt-4o-mini-transcribe",
                "gemini-live:gemini-live-1"
            )),
            ["OPENAI_API_KEY", "GEMINI_API_KEY"]
        );
        assert_eq!(key_name("Anthropic"), Some("ANTHROPIC_API_KEY"));
        assert_eq!(key_name("fake:demo"), None);
        assert!(key_names().all(is_key));

        let user = Environment::of([
            ("Path", "C:\\bin"),
            ("openai_api_key", "from the shell"),
            ("DEEPSEEK_API_KEY", "from the shell"),
            ("FREEFALL_DEXTER_KEY", "from the shell"),
            ("FREEFALL_OWNER_TOKEN", "of an older brain"),
            ("FREEFALL_OWNER_BRAIN", "ws://127.0.0.1:1/v1/session"),
        ]);
        let keys = vec![("OPENAI_API_KEY", "saved".to_string())];
        let env = app_environment(user, "the token", keys, "127.0.0.1:11555".parse().ok());
        let all: Vec<String> = env
            .iter()
            .map(|(n, v)| format!("{}={}", n.to_string_lossy(), v.to_string_lossy()))
            .collect();
        assert_eq!(
            all,
            [
                "FREEFALL_APP_KEYS=OPENAI_API_KEY",
                "FREEFALL_EXIT_WITH_APP=1",
                "FREEFALL_OLLAMA_BASE_URL=http://127.0.0.1:11555/v1",
                "FREEFALL_OWNER_TOKEN=the token",
                "OPENAI_API_KEY=saved",
                "Path=C:\\bin",
            ]
        );
        // The user's own address stays, and a hosted planner needs none.
        let user = Environment::of([("FREEFALL_OLLAMA_BASE_URL", "http://[::1]:9/v1")]);
        let env = app_environment(user, "t", vec![], "127.0.0.1:11434".parse().ok());
        assert_eq!(env.get("FREEFALL_OLLAMA_BASE_URL").unwrap(), "http://[::1]:9/v1");
        assert!(
            app_environment(Environment::default(), "t", vec![], None)
                .get("FREEFALL_OLLAMA_BASE_URL")
                .is_none()
        );
    }

    #[test]
    fn every_end_has_its_words() {
        let lines = |text: &str| text.lines().map(String::from).collect::<Vec<_>>();
        let traceback =
            "brain python: x\nTraceback (most recent call last):\nModuleNotFoundError: No module named 'freefall'";
        for (code, output, want) in [
            (0xC000_0135, "", "Visual C++ runtime"),
            (
                1,
                "ImportError: DLL load failed while importing _x: The specified module could not be found.",
                "Visual C++",
            ),
            (0xC000_007B, "", "missing or damaged"),
            (1, traceback, "missing or damaged"),
            (1, "Fatal Python error: init_fs_encoding: failed", "missing or damaged"),
            (0xC000_0017, "", "out of memory"),
            (0xC0E9_0002, "", "antivirus"),
            (
                2,
                "error: cannot read config C:\\x\\config.toml: Expected '='",
                "C:\\x\\config.toml: Expected '='. Correct",
            ),
            (3, "something", "(code 3)"),
            (0xC000_0005, "", "0xC0000005"),
        ] {
            for listened in [false, true] {
                let p = why_ended(code, &lines(output), None, listened);
                assert!(p.full.contains(want), "{want}: {}", p.full);
                assert!(p.short.chars().count() <= 40 && p.action == "retry", "{p:?}");
                assert!(p.full.contains("again"), "what to do: {}", p.full);
            }
        }
        let p = why_ended(1, &lines("x"), Some("OSError: boom."), true);
        assert!(
            p.full.contains("stopped by itself") && p.full.contains("It said: OSError: boom. Try"),
            "{}",
            p.full
        );
        for error in [2, 5, 1260, 8, 1455, 193, 999] {
            let p = why_not_started(error, Path::new("C:\\F\\python.exe"));
            assert!(p.short.chars().count() <= 40 && p.full.ends_with('.'), "{p:?}");
        }
        assert!(
            why_not_started(1260, Path::new("C:\\F\\python.exe"))
                .full
                .contains("Allow C:\\F\\python.exe")
        );
        assert!(too_slow(Duration::from_secs(120), None).full.contains("120 seconds"));
        let taken = lines("note: x\nerror: port 8765 is already in use. Another brain may be running");
        assert!(port_was_taken(&taken) && !port_was_taken(&lines("brain listening on ws://127.0.0.1:8765")));
    }

    /// With the real brain, when FREEFALL_PYTHON names a Python that has it
    /// (`make test-clients` sets it).
    #[test]
    fn a_brain_that_serves_its_own_app_only_is_another_program() {
        let Some(python) = std::env::var_os("FREEFALL_PYTHON") else {
            eprintln!("skipped: set FREEFALL_PYTHON to a Python with the brain installed");
            return;
        };
        let home = std::env::temp_dir().join(format!("freefall-brain-home-{}", std::process::id()));
        std::fs::create_dir_all(&home).unwrap();
        for (token, want) in [("t".repeat(64), Listener::Other), (String::new(), Listener::Freefall)] {
            let addr = free_addr();
            let mut cmd = command(Path::new(&python), addr, &token);
            cmd.env("USERPROFILE", &home).env("HOME", &home);
            let brain = StartedBrain::start(cmd, addr, START_WAIT).unwrap();
            assert_eq!(listener(addr, Duration::from_secs(5)), want);
            drop(brain);
            assert_eq!(listener(addr, Duration::from_secs(5)), Listener::Nothing);
        }
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn nothing_starts_outside_an_install_or_when_a_brain_listens() {
        let exe = Path::new("freefall-windows.exe");
        let addr = free_addr();
        assert!(
            ensure(&format!("ws://{addr}/v1/session"), exe, START_WAIT)
                .unwrap()
                .started
                .is_none()
        );
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("ws://{}/v1/session", listener.local_addr().unwrap());
        let ensured = ensure(&url, exe, START_WAIT).unwrap();
        assert!(ensured.started.is_none() && ensured.owner_token.is_none());
        assert_eq!(ensured.url, url);
        assert!(ensure("ws://example.com:8765/v1/session", exe, START_WAIT).is_err());
    }

    #[test]
    fn a_launcher_token_is_used_only_while_its_brain_listens() {
        let exe = Path::new("freefall-windows.exe");
        let token = Some("a".repeat(64));
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("ws://{}/v1/session", listener.local_addr().unwrap());
        let ensured = ensure_with(&url, exe, START_WAIT, token.clone()).unwrap();
        assert_eq!(ensured.owner_token, token, "the launcher's brain proves its token");
        // The launcher's brain has gone: the token is not offered to whatever
        // comes next; the run goes on as if no launcher were involved (here
        // outside an install, so nothing starts and nothing is verified).
        // (Port 1: nothing listens there, and no other test can take it.)
        let gone = "ws://127.0.0.1:1/v1/session";
        let ensured = ensure_with(gone, exe, START_WAIT, token).unwrap();
        assert!(ensured.started.is_none() && ensured.owner_token.is_none());
    }

    #[test]
    fn a_missing_brain_program_says_so() {
        let err = StartedBrain::start(Command::new("freefall-no-such-python"), free_addr(), START_WAIT)
            .err()
            .unwrap();
        assert!(
            err.starts_with("cannot start the bundled brain (freefall-no-such-python):"),
            "{err}"
        );
    }

    #[cfg(unix)]
    fn sh(script: &str) -> Command {
        let mut cmd = Command::new("sh");
        cmd.args(["-c", script]);
        cmd
    }

    #[cfg(unix)]
    #[test]
    fn a_brain_that_exits_at_once_reports_its_own_output() {
        let cmd = sh("echo 'brain python: test'; echo 'ModuleNotFoundError: No module named freefall' >&2; exit 3");
        let addr = free_addr();
        let err = StartedBrain::start(cmd, addr, START_WAIT).err().unwrap();
        assert!(
            err.starts_with(&format!("the brain exited (exit code 3) before it listened on {addr}.")),
            "{err}"
        );
        assert!(
            err.contains("\nbrain: ModuleNotFoundError: No module named freefall"),
            "{err}"
        );
        assert!(err.contains("\nbrain: brain python: test"), "{err}");
    }

    #[cfg(unix)]
    #[test]
    fn a_silent_brain_that_never_listens_is_stopped() {
        let start = Instant::now();
        let err = StartedBrain::start(sh("exec sleep 30"), free_addr(), Duration::from_millis(500))
            .err()
            .unwrap();
        assert!(err.contains("did not listen"), "{err}");
        assert!(err.ends_with("It printed nothing."), "{err}");
        assert!(start.elapsed() < Duration::from_secs(10), "stopped, not waited out");
    }

    #[cfg(unix)]
    #[test]
    fn a_listening_brain_is_used_and_stopped_on_drop() {
        // A stand-in brain that prints a note and then listens until killed.
        let addr = free_addr();
        let script = format!(
            "echo 'note: model x needs KEY, which is not set'; \
             exec python3 -c 'import socket, time; s = socket.socket(); \
             s.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1); s.bind((\"127.0.0.1\", {})); s.listen(); time.sleep(60)'",
            addr.port()
        );
        let mut brain = StartedBrain::start(sh(&script), addr, Duration::from_secs(20)).unwrap();
        assert_eq!(brain.notes(), ["note: model x needs KEY, which is not set"]);
        assert!(brain.exited().is_none(), "still running");
        drop(brain);
        assert!(!listening(addr), "the brain stopped with the run");
    }

    #[cfg(unix)]
    #[test]
    fn a_brain_that_dies_during_the_run_says_why() {
        let addr = free_addr();
        let script = format!(
            "exec python3 -c 'import socket, sys, time; s = socket.socket(); \
             s.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1); s.bind((\"127.0.0.1\", {})); s.listen(); \
             time.sleep(1); print(\"error: boom\", file=sys.stderr); sys.exit(4)'",
            addr.port()
        );
        let mut brain = StartedBrain::start(sh(&script), addr, Duration::from_secs(20)).unwrap();
        let deadline = Instant::now() + Duration::from_secs(20);
        let why = loop {
            if let Some(why) = brain.exited() {
                break why;
            }
            assert!(Instant::now() < deadline, "the stand-in brain should exit");
            std::thread::sleep(Duration::from_millis(100));
        };
        assert_eq!(
            why,
            "the brain exited (exit code 4) during the run. Its output:\nbrain: error: boom"
        );
    }
}
