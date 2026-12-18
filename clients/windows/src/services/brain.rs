//! The brain's process for the app: started, waited for, watched, ended. What
//! it is started with and what its end means is decided in `crate::brain`.

use std::net::SocketAddr;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use freefall_client_core::app::services::{BrainSpec, Event, Problem};
use freefall_client_core::owner::{self, Listener, Place};
use freefall_client_core::transport::loopback_addr;

use super::environment::Environment;
use super::lane::Turn;
use super::output::{Tail, follow};
use super::process::{Process, Program};
use super::win::{Shared, lock};
use super::{report, server};
use crate::brain as rules;

/// How long a brain may take to answer. From a cold hard disk, with a virus
/// scanner at every file, the first start takes a minute and more.
const START_WAIT: Duration = Duration::from_secs(150);
/// How long an ended brain may take to give its port back.
const STOP_WAIT: Duration = Duration::from_secs(5);

#[derive(Default)]
pub struct State {
    running: Mutex<Option<Arc<Running>>>,
    /// Told to end, maybe not gone yet.
    ending: Mutex<Vec<Arc<Running>>>,
    /// Held while one starts: two at once would look for the same port.
    starting: Mutex<()>,
    /// For the report: what was asked for last, and what it printed.
    asked: Mutex<Option<report::Brain>>,
    output: Mutex<Tail>,
}

struct Running {
    process: Process,
}

impl State {
    /// Ends the brain this app started, if there is one. Does not wait.
    pub fn stop(&self) {
        if let Some(old) = lock(&self.running).take() {
            old.process.kill();
            lock(&self.ending).push(old);
        }
    }

    pub fn facts(&self) -> (Option<report::Brain>, Vec<String>) {
        let runs = lock(&self.running).is_some();
        let brain = lock(&self.asked).clone().map(|b| report::Brain { runs, ..b });
        (brain, lock(&self.output).lines())
    }
}

/// From the request to the end of the brain, on a thread of its own.
pub fn run(shared: &Shared, turn: &Turn, run: u64, spec: &BrainSpec) {
    let state = &shared.brain;
    let started = {
        let _alone = lock(&state.starting);
        for old in std::mem::take(&mut *lock(&state.ending)) {
            old.process.ended(Some(STOP_WAIT));
        }
        if !turn.is_current() {
            return;
        }
        start(shared, turn, run, spec)
    };
    let (running, output) = match started {
        Ok(Some(ours)) => ours,
        Ok(None) => return,
        Err(problem) => {
            turn.say(Event::BrainDown { run, problem });
            return;
        }
    };
    let code = running.process.ended(None).unwrap_or(1);
    {
        let mut slot = lock(&state.running);
        if slot.as_ref().is_some_and(|r| Arc::ptr_eq(r, &running)) {
            *slot = None;
        }
    }
    let problem = why_ended(code, &output, true);
    turn.say(Event::BrainDown { run, problem });
}

type Started = Option<(Arc<Running>, Tail)>;

/// None: somebody else's brain is used, or this request is not wanted any more.
fn start(shared: &Shared, turn: &Turn, run: u64, spec: &BrainSpec) -> Result<Started, Problem> {
    let asked = loopback_addr(&spec.url).map_err(|e| {
        let full = format!(
            "{} is not an address for the brain: {e}. Correct it in Settings.",
            spec.url
        );
        Problem::new("The brain's address is wrong", full, "")
    })?;
    let up = |token| {
        turn.say(Event::BrainUp {
            run,
            url: spec.url.clone(),
            token,
        });
        Ok(None)
    };
    *lock(&shared.brain.asked) = Some(report::Brain {
        runs: false,
        addr: Some(asked),
        provider: spec.provider.clone(),
        stt: spec.stt.clone(),
    });
    // A launcher started one for this address and left its token, or the user
    // runs one and told us to leave it at that.
    let token = owner::from_env(&spec.url);
    if (token.is_some() || !spec.start) && rules::listening(asked) {
        return up(token);
    }
    if !spec.start {
        let full = format!("No brain answers at {asked}. Start it, or let Freefall start its own in Settings.");
        return Err(Problem::new("No brain is running", full, "retry"));
    }
    let Some(python) = rules::bundled_python(&shared.exe) else {
        return match rules::listener(asked, rules::PROBE_WAIT) {
            Listener::Freefall => up(None),
            _ => Err(rules::not_installed()),
        };
    };
    let stt = match spec.stt.trim() {
        // The best model that is installed, looked up for every request: one
        // that is downloaded later works without another start.
        "" => "local".to_string(),
        stt => stt.to_string(),
    };
    for last_try in [false, false, true] {
        let place = owner::place(asked, &|addr| {
            // Nothing there is the usual case, and a probe takes a second to say so.
            if rules::listening(addr) {
                rules::listener(addr, rules::PROBE_WAIT)
            } else {
                Listener::Nothing
            }
        });
        let (addr, moved) = match place {
            Ok(Place::Use(_)) => return up(None),
            Ok(Place::Start { addr, moved }) => (addr, moved),
            Err(why) => return Err(Problem::new("The brain's port is taken", why, "retry")),
        };
        match attempt(shared, turn, spec, &python, addr, &stt, moved)? {
            Attempt::Up(running, output, token) => {
                let url = owner::url(addr);
                let token = Some(token);
                turn.say(Event::BrainUp { run, url, token });
                return Ok(Some((running, output)));
            }
            Attempt::NotWanted => return Ok(None),
            Attempt::PortTaken(problem) if last_try => return Err(problem),
            Attempt::PortTaken(_) => {}
        }
    }
    Ok(None)
}

enum Attempt {
    /// With the token it has to prove.
    Up(Arc<Running>, Tail, String),
    /// A newer request came.
    NotWanted,
    /// Another program took the port while the brain started.
    PortTaken(Problem),
}

fn attempt(
    shared: &Shared,
    turn: &Turn,
    spec: &BrainSpec,
    python: &Path,
    addr: SocketAddr,
    stt: &str,
    moved: Option<String>,
) -> Result<Attempt, Problem> {
    let token = owner::random_hex().map_err(|e| Problem::new("Freefall's brain did not start", e, "retry"))?;
    let output = Tail::default();
    if let Some(note) = moved {
        output.push(&format!("note: {note}"));
    }
    *lock(&shared.brain.output) = output.clone();
    *lock(&shared.brain.asked) = Some(report::Brain {
        runs: false,
        addr: Some(addr),
        provider: spec.provider.clone(),
        stt: stt.into(),
    });
    let args = rules::app_args(addr, spec, stt);
    let ollama = spec.provider.starts_with("ollama:").then(server::address);
    let started = {
        // Read now and wiped at the end of this block.
        let keys = rules::keys_for(spec);
        let keys = keys.into_iter().filter_map(|name| Some((name, (shared.keys)(name)?)));
        let env = rules::app_environment(Environment::inherited(), &token, keys.collect(), ollama);
        Process::start(&Program {
            path: python,
            args: &args,
            env: &env,
            folder: Some(&shared.folder()),
        })
    };
    let (process, printed) = started.map_err(|error| rules::why_not_started(error, python))?;
    let into = output.clone();
    let reader = follow(printed, move |line| into.push(line));
    let running = Arc::new(Running { process });
    {
        let mut slot = lock(&shared.brain.running);
        if !turn.is_current() {
            running.process.kill();
            running.process.ended(Some(STOP_WAIT));
            return Ok(Attempt::NotWanted);
        }
        *slot = Some(running.clone());
    }

    let since = Instant::now();
    let mut asked = since;
    loop {
        if let Some(code) = running.process.ended(Some(Duration::from_millis(50))) {
            if !turn.is_current() {
                return Ok(Attempt::NotWanted);
            }
            shared.brain.stop();
            // Its last words are on their way.
            let deadline = Instant::now() + Duration::from_secs(2);
            while reader.as_ref().is_some_and(|r| !r.is_finished()) && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(10));
            }
            let problem = why_ended(code, &output, false);
            return if rules::port_was_taken(&output.lines()) {
                Ok(Attempt::PortTaken(problem))
            } else {
                Err(problem)
            };
        }
        if !turn.is_current() {
            // Whoever replaced this request has told the process to end.
            running.process.kill();
            running.process.ended(Some(STOP_WAIT));
            return Ok(Attempt::NotWanted);
        }
        // It says when it is about to listen. Now and then also without that.
        let said = output.said("brain listening on");
        if (said || asked.elapsed() > Duration::from_secs(5)) && rules::listening(addr) {
            asked = Instant::now();
            if owner::listener(addr, rules::PROBE_WAIT) == Listener::Freefall {
                return Ok(Attempt::Up(running, output, token));
            }
        }
        if since.elapsed() > START_WAIT {
            shared.brain.stop();
            return Err(rules::too_slow(START_WAIT, last_words(&output).as_deref()));
        }
    }
}

fn why_ended(code: u32, output: &Tail, listened: bool) -> Problem {
    rules::why_ended(code, &output.lines(), last_words(output).as_deref(), listened)
}

/// The last thing it printed that may be shown.
fn last_words(output: &Tail) -> Option<String> {
    let lines = report::brain_lines(&output.lines(), &report::Scrub::default());
    lines
        .into_iter()
        .rfind(|l| !l.starts_with(' ') && !l.starts_with("note:") && !l.starts_with("brain "))
}
