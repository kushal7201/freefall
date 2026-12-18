//! The brain's short commands: speech models and notes. Each is a run of the
//! bundled Python that prints lines and ends.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{RecvTimeoutError, channel};
use std::time::{Duration, Instant};

use freefall_client_core::app::services::{Event, Notes, Progress, SpeechModel};

use super::environment::Environment;
use super::lane::Turn;
use super::machine;
use super::notes::{self, Change};
use super::output::follow;
use super::process::{Process, Program};
use super::speech::{self, Line};
use super::win::{Shared, lock};
use crate::brain as rules;

/// A command that only reads or writes a small file. Python's own start takes
/// most of it, half a minute from a cold hard disk.
const SHORT: Duration = Duration::from_secs(120);
/// A download of a gigabyte over a slow line.
const LONG: Duration = Duration::from_secs(12 * 3600);

#[derive(Default)]
pub struct State {
    /// One short command at a time: two would only fight for the disk.
    alone: Mutex<()>,
    /// The models as the last answer had them.
    speech: Mutex<Option<Vec<SpeechModel>>>,
    /// This brain cannot print its models as JSON.
    old_list: AtomicBool,
    /// Changes of notes: each one counts, so none replaces another.
    changes: Mutex<Changes>,
}

#[derive(Default)]
struct Changes {
    waiting: VecDeque<Change>,
    /// A thread works on them.
    busy: bool,
    last: Vec<Notes>,
}

enum Failure {
    /// The request is not wanted any more.
    Cut,
    Why(String),
}

/// Runs `freefall ARGS`, gives each line to `each`, and returns the exit code
/// and all lines. `turn`: the command ends with it.
fn run(
    shared: &Shared,
    args: &[String],
    turn: Option<&Turn>,
    longest: Duration,
    mut each: impl FnMut(&str),
) -> Result<(u32, Vec<String>), Failure> {
    let python = rules::bundled_python(&shared.exe).ok_or_else(|| Failure::Why(rules::not_installed().full))?;
    let mut all: Vec<String> = ["-I", "-B", "-u", "-X", "utf8", "-m", "freefall.cli"]
        .map(String::from)
        .to_vec();
    all.extend_from_slice(args);
    let mut env = Environment::inherited();
    env.remove(rules::is_key);
    let (process, output) = Process::start(&Program {
        path: &python,
        args: &all,
        env: &env,
        folder: Some(&shared.folder()),
    })
    .map_err(|error| Failure::Why(rules::why_not_started(error, &python).full))?;
    let (tx, rx) = channel();
    follow(output, move |line| {
        let _ = tx.send(line.to_string());
    });
    let start = Instant::now();
    let mut lines = Vec::new();
    loop {
        match rx.recv_timeout(Duration::from_millis(100)) {
            Ok(line) => {
                each(&line);
                lines.push(line);
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
        // Dropping the process on the way out ends it.
        if turn.is_some_and(|t| !t.is_current()) || shared.is_closing() {
            process.kill();
            process.ended(Some(Duration::from_secs(5)));
            return Err(Failure::Cut);
        }
        if start.elapsed() > longest {
            return Err(Failure::Why(
                "Freefall's brain took too long to answer. Close some apps, then try again.".into(),
            ));
        }
    }
    let code = process.ended(Some(Duration::from_secs(10))).unwrap_or(1);
    Ok((code, lines))
}

/// Asks the brain for its speech models.
pub fn list_speech(shared: &Shared, turn: Option<&Turn>) -> Option<Vec<SpeechModel>> {
    let _alone = lock(&shared.tools.alone);
    let ask = |words: &str| {
        let args: Vec<String> = words.split(' ').map(String::from).collect();
        run(shared, &args, turn, SHORT, |_| {}).ok()
    };
    let mut found = None;
    if !shared.tools.old_list.load(Ordering::Relaxed) {
        let (_, lines) = ask("speech-model status --json")?;
        found = speech::from_json(&lines);
        shared.tools.old_list.store(found.is_none(), Ordering::Relaxed);
    }
    if found.is_none() {
        found = Some(speech::from_status(&ask("speech-model status")?.1));
    }
    lock(&shared.tools.speech).clone_from(&found);
    found
}

/// The models as they were last seen; asks when nobody did yet.
pub fn known_speech(shared: &Shared) -> Vec<SpeechModel> {
    let known = lock(&shared.tools.speech).clone();
    known.or_else(|| list_speech(shared, None)).unwrap_or_default()
}

/// Where the brain keeps them (`local_speech.py` models_root).
pub fn speech_folder() -> PathBuf {
    match machine::user_variable("FREEFALL_MODELS_DIR") {
        Some(folder) => folder.into(),
        None => machine::home().join(".freefall").join("models"),
    }
}

/// Removes what a cancelled download left behind: it was killed and could not
/// do that itself. After a break of the network the files stay, the next try
/// goes on with them. A file that is being written cannot be deleted, so a
/// download that runs somewhere else is safe.
fn remove_partial() {
    let Ok(folders) = std::fs::read_dir(speech_folder()) else {
        return;
    };
    for folder in folders.flatten() {
        let files = std::fs::read_dir(folder.path()).into_iter().flatten().flatten();
        for file in files.filter(|f| f.path().extension().is_some_and(|e| e == "part")) {
            let _ = std::fs::remove_file(file.path());
        }
        // A folder that holds nothing now is no model. Fails when it holds something.
        let _ = std::fs::remove_dir(folder.path());
    }
}

pub fn install_speech(shared: &Shared, turn: &Turn, id: &str) {
    let event = |done, end| Event::Speech {
        id: id.into(),
        progress: Progress { done, end },
    };
    turn.say(event(0.0, None));
    let mut shown = 0.0;
    let mut end = None;
    let args = ["speech-model", "install", id].map(String::from);
    let ran = run(shared, &args, Some(turn), LONG, |line| match speech::line(line) {
        Line::Progress(done) => {
            shown = done;
            turn.say(event(done, None));
        }
        Line::Ready => end = Some(Ok(())),
        Line::Error(why) => end = Some(Err(why)),
        Line::Missing | Line::Other => {}
    });
    let end = match ran {
        Err(Failure::Cut) => {
            remove_partial();
            return;
        }
        Err(Failure::Why(why)) => Err(why),
        Ok(_) => end.unwrap_or_else(|| Err("The download of the speech model ended early. Try again.".into())),
    };
    *lock(&shared.tools.speech) = None; // asked again when somebody wants to know
    turn.finish(event(if end.is_ok() { 1.0 } else { shown }, Some(end)));
}

/// Why it could not be removed, or None.
pub fn remove_speech(shared: &Shared, id: &str) -> Option<String> {
    let _alone = lock(&shared.tools.alone);
    let args = ["speech-model", "remove", id].map(String::from);
    let mut why = None;
    let ran = run(shared, &args, None, SHORT, |line| {
        if let Line::Error(error) = speech::line(line) {
            why = Some(error);
        }
    });
    match ran {
        Ok((0, _)) | Err(Failure::Cut) => None,
        Ok(_) => Some(why.unwrap_or_else(|| "The speech model could not be removed. Try again.".into())),
        Err(Failure::Why(why)) => Some(why),
    }
}

/// Puts a change in the queue; true when the caller has to start [`work_on_notes`].
pub fn add_change(shared: &Shared, change: Change) -> bool {
    let mut changes = lock(&shared.tools.changes);
    changes.waiting.push_back(change);
    !std::mem::replace(&mut changes.busy, true)
}

/// Makes the waiting changes in their order and says what the notes are after
/// the last one.
pub fn work_on_notes(shared: &Shared, say: impl Fn(Event)) {
    loop {
        let next = {
            let mut changes = lock(&shared.tools.changes);
            let next = changes.waiting.pop_front();
            if next.is_none() || shared.is_closing() {
                changes.busy = false;
                say(Event::Notes(changes.last.clone()));
                return;
            }
            next
        };
        let Some(change) = next else { return };
        // Only to read them, and something else comes after it: that answers too.
        if change == Change::None && !lock(&shared.tools.changes).waiting.is_empty() {
            continue;
        }
        let _alone = lock(&shared.tools.alone);
        if let Ok((_, lines)) = run(shared, &notes::args(&change), None, SHORT, |_| {})
            && let Some(all) = notes::read(&lines)
        {
            lock(&shared.tools.changes).last = all;
        }
    }
}
