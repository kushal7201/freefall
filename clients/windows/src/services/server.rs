//! Ollama: found or started, watched, asked. What to start it with and what
//! its answers mean is decided in `ollama.rs`.
//!
//! An Ollama that already answers is the user's: it is used and never ended,
//! and the model this app loaded into it is unloaded when the app closes. One
//! that this app started ends with the app, runner and all.

use std::collections::HashMap;
use std::ffi::OsString;
use std::net::{SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use freefall_client_core::app::http::{Cancel, Client, Error, Limits, Response, Value, json};
use freefall_client_core::app::services::{Event, Model, Problem, Progress};

use super::environment::Environment;
use super::lane::Turn;
use super::ollama::{self, Layers, LoadFailure, PullFailure, Starts, Step};
use super::output::{LogFile, Tail, follow};
use super::process::{Process, Program};
use super::win::{Shared, lock};
use super::{machine, report};

/// How long Ollama may take to answer after its start.
const START_WAIT: Duration = Duration::from_secs(120);
/// How often somebody else's Ollama is looked at, and an address where none is.
const LOOK_EVERY: Duration = Duration::from_secs(15);
/// An `ollama.exe` that appears while the app runs is left alone this long:
/// its installer still writes the files next to it, and starts it itself.
const INSTALLING: Duration = Duration::from_secs(120);
/// Loading a model of several gigabytes from a hard disk.
const LOAD_WAIT: Duration = Duration::from_secs(15 * 60);
/// A download that got no byte for this long is given up.
const PULL_PATIENCE: Duration = Duration::from_secs(10 * 60);
const LOG_BYTES: u64 = 1 << 20;

#[derive(Default)]
pub struct State(Mutex<Known>);

#[derive(Default)]
struct Known {
    ours: Option<Arc<Ours>>,
    program: Option<PathBuf>,
    output: Tail,
    /// What models can do, by their digest, so each is asked about once.
    abilities: HashMap<String, Vec<String>>,
    /// The model that is in memory because of this app.
    warmed: Option<String>,
    /// Models whose files are damaged: a download has to replace them.
    damaged: Vec<String>,
}

struct Ours {
    process: Process,
    program: PathBuf,
    models: Option<PathBuf>,
    since: Instant,
}

/// Where Ollama is expected.
pub fn address() -> SocketAddr {
    let host = machine::user_variable("OLLAMA_HOST");
    ollama::address(host.as_deref().and_then(|h| h.to_str()))
}

fn client() -> Result<Client, Error> {
    Client::new(address())
}

/// The folder of its models, as far as this app can tell.
fn models_folder(shared: &Shared) -> PathBuf {
    let ours = lock(&shared.ollama.0).ours.as_ref().and_then(|o| o.models.clone());
    ours.or_else(|| machine::user_variable("OLLAMA_MODELS").map(PathBuf::from))
        .unwrap_or_else(|| machine::home().join(".ollama").join("models"))
}

/// What answers at Ollama's address.
enum Look {
    Ollama(String),
    Other,
    Nobody,
}

fn look(cancel: &Cancel) -> Look {
    let limits = Limits {
        connect: Duration::from_millis(400),
        // It may have to wait for the processor behind everything else.
        silence: Duration::from_secs(20),
        ..Limits::default()
    };
    match client().and_then(|c| c.limits(limits).get("/api/version", cancel)) {
        Ok(r) if r.ok() => match r.json().ok().as_ref().and_then(ollama::version) {
            Some(version) => Look::Ollama(version),
            None => Look::Other,
        },
        Err(Error::NoServer | Error::Cancelled | Error::Broken(_)) => Look::Nobody,
        Ok(_) | Err(_) => Look::Other,
    }
}

/// Makes Ollama answer and keeps an eye on it until a newer request comes.
/// `OllamaUp` each time it answers again, `OllamaDown` for each new reason why
/// it does not; after one of those it still notices an Ollama that the user
/// starts or installs.
pub fn watch(shared: &Shared, turn: &Turn, chosen: &str, start: bool) {
    let addr = address();
    let mut starts = Starts::default();
    let mut told: Option<Problem> = None;
    let mut absent = false;
    let mut appeared: Option<Instant> = None;
    use_chosen(shared, chosen);
    while turn.is_current() {
        let ours = lock(&shared.ollama.0).ours.clone();
        let code = ours.as_ref().and_then(|o| o.process.ended(Some(Duration::ZERO)));
        let problem = match look(turn.cancel()) {
            Look::Ollama(_) => {
                let ours = ours.filter(|_| code.is_none());
                if let Some(ours) = &ours {
                    ours.process.give_way();
                }
                told = None;
                if turn.say(Event::OllamaUp) {
                    stay(turn, addr, ours.as_deref());
                }
                continue;
            }
            Look::Other => ollama::port_taken(addr),
            Look::Nobody => match &ours {
                // Still starting, maybe for an older request.
                Some(ours) if code.is_none() && ours.since.elapsed() < START_WAIT => {
                    turn.pause(Duration::from_millis(100));
                    continue;
                }
                Some(_) if code.is_none() => {
                    end_ours(shared);
                    ollama::too_slow(START_WAIT)
                }
                _ if !start => ollama::not_running(addr),
                _ => match find(chosen) {
                    None => {
                        absent = true;
                        ollama::not_installed(chosen)
                    }
                    Some(_) if absent && appeared.get_or_insert_with(Instant::now).elapsed() < INSTALLING => {
                        turn.pause(LOOK_EVERY);
                        continue;
                    }
                    Some(program) => {
                        let output = lock(&shared.ollama.0).output.lines();
                        end_ours(shared); // its runner may be left
                        match starts.next(Instant::now()) {
                            None => ollama::why_ended(addr, code.unwrap_or(1), &output),
                            Some(wait) if !turn.pause(wait) => return,
                            Some(_) => match launch(shared, turn, addr, &program) {
                                Ok(()) => continue,
                                Err(problem) => problem,
                            },
                        }
                    }
                },
            },
        };
        if told.as_ref() != Some(&problem) {
            turn.say(Event::OllamaDown {
                problem: problem.clone(),
            });
            told = Some(problem);
        }
        turn.pause(LOOK_EVERY);
    }
}

/// Returns when the Ollama that answered has gone, or with the turn.
fn stay(turn: &Turn, addr: SocketAddr, ours: Option<&Ours>) {
    let there = || TcpStream::connect_timeout(&addr, Duration::from_secs(1)).is_ok();
    if let Some(ours) = ours {
        while turn.pause(Duration::from_secs(1)) && ours.process.ended(Some(Duration::ZERO)).is_none() {}
    } else {
        // Twice: a busy server whose queue is full looks the same once.
        while turn.pause(LOOK_EVERY) && (there() || turn.pause(Duration::from_secs(2)) && there()) {}
    }
}

fn find(chosen: &str) -> Option<PathBuf> {
    let paths = [std::env::var_os("PATH"), machine::saved_variable("Path")];
    let paths: Vec<OsString> = paths.into_iter().flatten().collect();
    let folder = |variable, below: &str| std::env::var_os(variable).map(|f| Path::new(&f).join(below));
    let installed = [
        folder("LOCALAPPDATA", "Programs\\Ollama"),
        folder("ProgramFiles", "Ollama"),
    ];
    // A small system disk: many keep Ollama, with its models, on another one.
    let other_disks = machine::fixed_drives().into_iter().map(|d| d.join("ollama"));
    let installed: Vec<PathBuf> = installed.into_iter().flatten().chain(other_disks).collect();
    let mut places = ollama::candidates(chosen, &paths, &installed).into_iter();
    places.find(|p| p.is_file())
}

/// The user chose another folder: an Ollama this app started elsewhere ends.
fn use_chosen(shared: &Shared, chosen: &str) {
    let wanted = ollama::candidates(chosen, &[], &[]).into_iter().find(|p| p.is_file());
    let ours = lock(&shared.ollama.0).ours.clone();
    if let (Some(wanted), Some(ours)) = (wanted, ours)
        && !wanted.as_os_str().eq_ignore_ascii_case(ours.program.as_os_str())
    {
        end_ours(shared);
        ours.process.ended(Some(Duration::from_secs(5)));
    }
}

fn launch(shared: &Shared, turn: &Turn, addr: SocketAddr, program: &Path) -> Result<(), Problem> {
    let beside = program.parent().map(|f| f.join("models")).filter(|m| m.is_dir());
    let models = machine::user_variable("OLLAMA_MODELS").map(PathBuf::from).or(beside);
    let env = ollama::environment(Environment::inherited(), addr, models.as_deref());
    let (process, printed) = Process::start(&Program {
        path: program,
        args: &["serve".to_string()],
        env: &env,
        folder: Some(&shared.folder()),
    })
    .map_err(|error| ollama::why_not_started(error, program))?;
    let output = Tail::default();
    let into = output.clone();
    let mut log = LogFile::open(&shared.logs().join("ollama.log"), LOG_BYTES);
    follow(printed, move |line| {
        if report::ollama_writes(line) {
            into.push(line);
            log.write(line);
        }
    });
    let mut known = lock(&shared.ollama.0);
    // A closing app ends what it knows of, and it does not know this one yet.
    if shared.is_closing() || !turn.is_current() && known.ours.is_some() {
        return Ok(()); // dropped here, and so ended
    }
    known.output = output;
    known.program = Some(program.into());
    known.ours = Some(Arc::new(Ours {
        process,
        program: program.into(),
        models,
        since: Instant::now(),
    }));
    Ok(())
}

fn end_ours(shared: &Shared) {
    let mut known = lock(&shared.ollama.0);
    if let Some(ours) = known.ours.take() {
        ours.process.kill();
        known.warmed = None;
    }
}

/// The app closes: an Ollama it started ends, and in another one the model it
/// loaded gives its memory back. Waits a moment at most.
pub fn close(shared: &Shared) {
    let (ours, warmed) = {
        let mut known = lock(&shared.ollama.0);
        (known.ours.is_some(), known.warmed.take())
    };
    if ours {
        end_ours(shared);
    } else if let Some(model) = warmed {
        unload(&model, Duration::from_millis(300));
    }
}

fn unload(model: &str, longest: Duration) {
    let limits = Limits {
        connect: Duration::from_millis(200),
        silence: longest,
        ..Limits::default()
    };
    if let Ok(client) = client() {
        let body = json!({"model": model, "keep_alive": 0});
        let _ = client.limits(limits).post("/api/generate", &body, &Cancel::default());
    }
}

fn good_json(answer: Result<Response, Error>) -> Option<Value> {
    answer.ok().filter(Response::ok)?.json().ok()
}

/// The models that can be the planner; None while Ollama does not answer.
pub fn list(shared: &Shared, cancel: &Cancel) -> Option<Vec<Model>> {
    let client = client().ok()?;
    let tags = good_json(client.get("/api/tags", cancel))?;
    let ps = good_json(client.get("/api/ps", cancel)).unwrap_or(Value::Null);
    let mut models = ollama::models(&tags, &ps);
    for m in models.iter_mut().filter(|m| m.can.is_none()) {
        let remembered = lock(&shared.ollama.0).abilities.get(&m.digest).cloned();
        let can = remembered.or_else(|| {
            let answer = good_json(client.post("/api/show", &json!({"model": m.model.name}), cancel))?;
            ollama::abilities(&answer)
        });
        if let Some(can) = can {
            lock(&shared.ollama.0).abilities.insert(m.digest.clone(), can.clone());
            m.learn(can);
        }
    }
    Some(models.into_iter().filter(|m| m.answers()).map(|m| m.model).collect())
}

/// Loads `model`, after the one this app loaded before it has made room.
/// "" only makes room.
pub fn warm(shared: &Shared, cancel: &Cancel, model: &str) -> Result<(), Problem> {
    let before = {
        let mut known = lock(&shared.ollama.0);
        let other = known.warmed.as_deref().is_some_and(|m| m != model);
        if other { known.warmed.take() } else { None }
    };
    if let Some(before) = before {
        unload(&before, Duration::from_secs(10));
    }
    if model.is_empty() {
        return Ok(());
    }
    let gone = || {
        let full = format!("Ollama did not answer, so {model} was not loaded. Try again in a moment.");
        Problem::new("Ollama is not running", full, "retry")
    };
    let client = client().map_err(|_| gone())?;
    let ps = good_json(client.get("/api/ps", cancel)).unwrap_or(Value::Null);
    let of_others = ps["models"]
        .as_array()
        .is_some_and(|all| all.iter().any(|m| m["name"] == model));
    let about = good_json(client.post("/api/show", &json!({"model": model}), cancel));
    let sees = about
        .as_ref()
        .and_then(ollama::abilities)
        .is_some_and(|can| can.iter().any(|c| c == "vision"));
    let answer = client
        .silence(LOAD_WAIT)
        .post("/api/generate", &ollama::load(model, sees), cancel);
    let (status, body) = match answer.and_then(|r| Ok((r.status, r.text()?))) {
        Ok(answer) => answer,
        Err(Error::NoServer | Error::Cancelled) => return Err(gone()),
        Err(Error::Silent) => {
            let full = format!(
                "{model} was not loaded after {} minutes. Close some apps, or pick a smaller model in Settings > Model.",
                LOAD_WAIT.as_secs() / 60
            );
            return Err(Problem::new("The model takes too long to load", full, "model"));
        }
        // It went away in the middle: what a model too large does to it.
        Err(_) => (500, "terminated".into()),
    };
    let mut known = lock(&shared.ollama.0);
    if (200..300).contains(&status) {
        if !of_others {
            known.warmed = Some(model.into());
        }
        return Ok(());
    }
    let error = ollama::error_of(&body);
    let mut failure = ollama::load_failure(status, &error);
    if matches!(failure, LoadFailure::Crashed | LoadFailure::Other) {
        // The runner's own last words say more than "it ended".
        let said = known.output.lines();
        let said = said[said.len().saturating_sub(40)..].join("\n");
        if ollama::load_failure(500, &said) == LoadFailure::Memory {
            failure = LoadFailure::Memory;
        }
    }
    if failure == LoadFailure::Damaged && !known.damaged.iter().any(|m| m == model) {
        known.damaged.push(model.into());
    }
    let error = report::Scrub::default().words(&error);
    Err(ollama::load_problem(model, failure, &error))
}

/// Downloads `name`, over breaks of the network, until it is here or cannot be.
pub fn pull(shared: &Shared, turn: &Turn, name: &str) {
    let say = |done| {
        let progress = Progress { done, end: None };
        let name = name.to_string();
        turn.say(Event::Pull { name, progress });
    };
    let mut layers = Layers::default();
    say(0.0);
    let end = loop {
        if ollama::in_the_cloud(name) {
            break Err(format!(
                "{name} runs on Ollama's servers, not on this PC. Pick another model at ollama.com/library."
            ));
        }
        match fetch(shared, turn, name, &mut layers, &say) {
            Fetched::All => break Ok(()),
            Fetched::Cut => return,
            Fetched::Failed(why) => break Err(why),
            Fetched::Broke if layers.quiet() > PULL_PATIENCE => {
                break Err(format!(
                    "The download of {name} broke off again and again. Check the connection, then download it \
                     again: it continues where it stopped."
                ));
            }
            // Ollama itself tries for a minute before it says so.
            Fetched::Broke if turn.pause(Duration::from_secs(3)) => {}
            Fetched::Broke => return,
        }
    };
    let done = if end.is_ok() { 1.0 } else { layers.value() };
    turn.finish(Event::Pull {
        name: name.into(),
        progress: Progress { done, end: Some(end) },
    });
}

enum Fetched {
    All,
    /// The request is not wanted any more.
    Cut,
    Failed(String),
    /// Try again.
    Broke,
}

/// One request to `/api/pull`, from where the last one stopped.
fn fetch(shared: &Shared, turn: &Turn, name: &str, layers: &mut Layers, say: &dyn Fn(f64)) -> Fetched {
    let Ok(client) = client() else {
        return Fetched::Broke;
    };
    if lock(&shared.ollama.0).damaged.iter().any(|m| m == name) {
        // What is on the disk counts as downloaded, so it has to go first.
        let _ = client.delete("/api/delete", &json!({"model": name}), turn.cancel());
        lock(&shared.ollama.0).damaged.retain(|m| m != name);
    }
    // Ollama writes a line every moment, also while it waits for the network.
    let client = client.silence(Duration::from_secs(90));
    let mut answer = match client.post("/api/pull", &json!({"model": name, "stream": true}), turn.cancel()) {
        Ok(answer) => answer,
        Err(Error::Cancelled) => return Fetched::Cut,
        Err(_) if layers.quiet() > START_WAIT => {
            return Fetched::Failed("Ollama is not running. Start it, then download the model again.".into());
        }
        // It may be starting, or starting again.
        Err(_) => return Fetched::Broke,
    };
    let mut shown = (Instant::now(), layers.value());
    loop {
        let failed = match answer.line() {
            Ok(Some(line)) => match ollama::step(&line) {
                Step::Layer { digest, total, done } => {
                    let known = layers.total();
                    layers.add(&digest, total, done);
                    if layers.total() > known {
                        let folder = models_folder(shared);
                        let left = layers.total() - layers.done();
                        let free = machine::free_space(&folder).unwrap_or(u64::MAX);
                        if let Some(why) = ollama::too_large(name, left, free, &folder) {
                            return Fetched::Failed(why); // dropping the answer ends the download
                        }
                    }
                    let value = layers.value();
                    if value != shown.1 && shown.0.elapsed() >= Duration::from_millis(200) {
                        shown = (Instant::now(), value);
                        say(value);
                    }
                    continue;
                }
                Step::Success => return Fetched::All,
                Step::Other => continue,
                Step::Failed(error) => error,
            },
            Err(Error::Cancelled) => return Fetched::Cut,
            // The stream ended without a word of success.
            Ok(None) | Err(_) => return Fetched::Broke,
        };
        return match ollama::pull_failure(name, &failed) {
            PullFailure::Again => Fetched::Broke,
            PullFailure::Stop(why) => Fetched::Failed(report::Scrub::default().words(&why)),
        };
    }
}

/// For the report: what is known of it, its models' folder and what it printed.
pub fn facts(shared: &Shared, cancel: &Cancel) -> (report::Ollama, PathBuf, Vec<String>) {
    let version = match look(cancel) {
        Look::Ollama(version) => Some(version),
        Look::Other | Look::Nobody => None,
    };
    let folder = models_folder(shared);
    let known = lock(&shared.ollama.0);
    let facts = report::Ollama {
        addr: Some(address()),
        version,
        ours: known.ours.is_some(),
        program: known.program.clone(),
    };
    (facts, folder, known.output.lines())
}
