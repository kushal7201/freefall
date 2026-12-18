//! [`Services`] for Windows: each request gets its own thread and its turn in
//! a [`Lane`]; the methods themselves only hand it over.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex, MutexGuard};

use freefall_client_core::app::services::{BrainSpec, CANCELLED, Event, Problem, Progress, Services};

use super::environment::wipe;
use super::lane::{Lane, Turn};
use super::notes::Change;
use super::{brain, machine, report, server, tools};
use crate::brain as rules;

/// Reads a saved key by the name of its variable (`OPENAI_API_KEY`).
pub type Keys = Box<dyn Fn(&str) -> Option<String> + Send + Sync>;

/// What the threads work with.
pub struct Shared {
    /// The engine's own program: the bundled brain is found from where it is.
    pub exe: PathBuf,
    pub keys: Keys,
    folder: PathBuf,
    closing: AtomicBool,
    pub brain: brain::State,
    pub ollama: server::State,
    pub tools: tools::State,
}

impl Shared {
    /// The current folder of what is started: the user's own, where nobody
    /// leaves a `freefall.toml` that the brain would read.
    pub fn folder(&self) -> PathBuf {
        if std::fs::create_dir_all(&self.folder).is_ok() {
            self.folder.clone()
        } else {
            std::env::temp_dir()
        }
    }

    pub fn logs(&self) -> PathBuf {
        self.folder.join("logs")
    }

    /// The app closes: nothing may be started any more.
    pub fn is_closing(&self) -> bool {
        self.closing.load(Ordering::SeqCst)
    }
}

pub fn lock<T>(what: &Mutex<T>) -> MutexGuard<'_, T> {
    what.lock().unwrap_or_else(|e| e.into_inner())
}

/// Everything the engine asks of this computer. Dropping it, or the end of
/// the engine's process in any way, ends all it started.
pub struct WinServices {
    shared: Arc<Shared>,
    events: Sender<Event>,
    brain: Lane,
    ollama: Lane,
    models: Lane,
    warm: Lane,
    pull: Lane,
    speech: Lane,
    speech_list: Lane,
    report: Lane,
}

impl WinServices {
    /// `exe`: `<install>\bin\freefall-windows.exe`. `keys`: reads a saved API
    /// key by the name of its variable.
    pub fn new(
        events: Sender<Event>,
        exe: PathBuf,
        keys: impl Fn(&str) -> Option<String> + Send + Sync + 'static,
    ) -> WinServices {
        Self::in_folder(events, exe, keys, &machine::local_folder())
    }

    /// The same with another folder than `%LOCALAPPDATA%\Freefall` for logs.
    pub fn in_folder(
        events: Sender<Event>,
        exe: PathBuf,
        keys: impl Fn(&str) -> Option<String> + Send + Sync + 'static,
        folder: &Path,
    ) -> WinServices {
        let lane = || Lane::new(events.clone());
        WinServices {
            shared: Arc::new(Shared {
                exe,
                keys: Box::new(keys),
                folder: folder.into(),
                closing: AtomicBool::new(false),
                brain: Default::default(),
                ollama: Default::default(),
                tools: Default::default(),
            }),
            brain: lane(),
            ollama: lane(),
            models: lane(),
            warm: lane(),
            pull: lane(),
            speech: lane(),
            speech_list: lane(),
            report: lane(),
            events,
        }
    }

    /// Runs `job` on a thread of its own. `sorry`: what the engine hears when
    /// there is no memory for one.
    fn work(&self, turn: Turn, sorry: Option<Event>, job: impl FnOnce(&Shared, &Turn) + Send + 'static) {
        let (shared, its) = (self.shared.clone(), turn.clone());
        let started = std::thread::Builder::new()
            .name("services".into())
            .spawn(move || job(&shared, &its));
        if let (Err(_), Some(sorry)) = (started, sorry) {
            turn.finish(sorry);
        }
    }

    fn change_notes(&self, change: Change) {
        if tools::add_change(&self.shared, change) {
            let (shared, events) = (self.shared.clone(), self.events.clone());
            let say = move |event| drop(events.send(event));
            let _ = std::thread::Builder::new()
                .name("notes".into())
                .spawn(move || tools::work_on_notes(&shared, say));
        }
    }
}

fn no_memory() -> Problem {
    let full = "This PC is out of memory. Close some apps, then try again.";
    Problem::new("Not enough memory", full, "retry")
}

fn failed(why: String) -> Progress {
    Progress {
        done: 0.0,
        end: Some(Err(why)),
    }
}

impl Services for WinServices {
    fn start_brain(&mut self, run: u64, spec: &BrainSpec) {
        let turn = self.brain.next(None);
        self.shared.brain.stop();
        let spec = spec.clone();
        let problem = no_memory();
        self.work(turn, Some(Event::BrainDown { run, problem }), move |shared, turn| {
            brain::run(shared, turn, run, &spec);
        });
    }

    fn stop_brain(&mut self) {
        self.brain.stop();
        self.shared.brain.stop();
    }

    fn ensure_ollama(&mut self, dir: &str, start: bool) {
        let turn = self.ollama.next(None);
        let dir = dir.to_string();
        let problem = no_memory();
        self.work(turn, Some(Event::OllamaDown { problem }), move |shared, turn| {
            server::watch(shared, turn, &dir, start);
        });
    }

    fn list_models(&mut self) {
        let turn = self.models.next(None);
        self.work(turn, Some(Event::Models(None)), |shared, turn| {
            turn.finish(Event::Models(server::list(shared, turn.cancel())));
        });
    }

    /// "" unloads the model this app loaded (the planner is not on Ollama any
    /// more, or its memory is wanted). No event follows that.
    fn warm(&mut self, model: &str) {
        let turn = self.warm.next(None);
        let model = model.to_string();
        let sorry = Event::Warm {
            model: model.clone(),
            result: Err(no_memory()),
        };
        self.work(turn, Some(sorry), move |shared, turn| {
            let result = server::warm(shared, turn.cancel(), &model);
            if !model.is_empty() {
                turn.finish(Event::Warm { model, result });
            }
        });
    }

    fn pull(&mut self, name: &str) {
        let name = name.trim().to_string();
        let cut = Event::Pull {
            name: name.clone(),
            progress: failed(CANCELLED.into()),
        };
        let turn = self.pull.next(Some(cut.clone()));
        self.work(turn, Some(cut), move |shared, turn| server::pull(shared, turn, &name));
    }

    fn cancel_pull(&mut self) {
        self.pull.stop();
    }

    fn list_speech(&mut self) {
        let turn = self.speech_list.next(None);
        self.work(turn, Some(Event::SpeechModels(Vec::new())), |shared, turn| {
            let models = tools::list_speech(shared, Some(turn)).unwrap_or_default();
            turn.finish(Event::SpeechModels(models));
        });
    }

    fn install_speech(&mut self, id: &str) {
        let id = id.to_string();
        let cut = Event::Speech {
            id: id.clone(),
            progress: failed(CANCELLED.into()),
        };
        let turn = self.speech.next(Some(cut.clone()));
        self.work(turn, Some(cut), move |shared, turn| {
            tools::install_speech(shared, turn, &id);
        });
    }

    /// `SpeechModels` follows, after a `Speech` with the error if there was one.
    fn remove_speech(&mut self, id: &str) {
        let turn = self.speech_list.next(None);
        let (id, events) = (id.to_string(), self.events.clone());
        self.work(turn, None, move |shared, turn| {
            if let Some(why) = tools::remove_speech(shared, &id) {
                let progress = failed(why);
                let _ = events.send(Event::Speech { id, progress });
            }
            let models = tools::list_speech(shared, Some(turn)).unwrap_or_default();
            turn.finish(Event::SpeechModels(models));
        });
    }

    fn cancel_speech(&mut self) {
        self.speech.stop();
    }

    fn list_notes(&mut self) {
        self.change_notes(Change::None);
    }

    fn set_note(&mut self, app: &str, text: &str) {
        let app = app.trim().to_string();
        self.change_notes(match text.trim() {
            "" => Change::Remove { app },
            // Longer than any note: the command refuses it, and Windows would
            // not take all of it as an argument.
            text => Change::Add {
                app,
                text: text.chars().take(1000).collect(),
            },
        });
    }

    fn has_key(&mut self, vendor: &str) -> bool {
        let key = rules::key_name(vendor).and_then(|name| (self.shared.keys)(name));
        let saved = key.as_ref().is_some_and(|k| !k.is_empty());
        wipe(key.unwrap_or_default().into_bytes());
        saved
    }

    fn report(&mut self) {
        let turn = self.report.next(None);
        self.work(turn, None, |shared, turn| {
            turn.finish(Event::Report(write_report(shared, turn)));
        });
    }

    fn shutdown(&mut self) {
        if self.shared.closing.swap(true, Ordering::SeqCst) {
            return;
        }
        for lane in [
            &self.brain,
            &self.ollama,
            &self.models,
            &self.warm,
            &self.pull,
            &self.speech,
            &self.speech_list,
            &self.report,
        ] {
            lane.stop();
        }
        self.shared.brain.stop();
        server::close(&self.shared);
    }
}

impl Drop for WinServices {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn write_report(shared: &Shared, turn: &Turn) -> String {
    let (brain, brain_output) = shared.brain.facts();
    let (ollama, models_folder, ollama_output) = server::facts(shared, turn.cancel());
    let folder = |what, folder: PathBuf| {
        let free = machine::free_space(&folder);
        (what, folder, free)
    };
    let models = ollama
        .version
        .as_ref()
        .and_then(|_| server::list(shared, turn.cancel()));
    let facts = report::Facts {
        freefall: env!("CARGO_PKG_VERSION").into(),
        windows: machine::windows(),
        processor: machine::processor(),
        memory: machine::memory(),
        folders: vec![
            folder("Ollama's models", models_folder),
            folder("Speech models", tools::speech_folder()),
            folder("Logs", shared.logs()),
        ],
        speech: tools::known_speech(shared),
        brain,
        ollama,
        models,
        brain_output,
        ollama_output,
    };
    // Every saved key, not only the ones in use: older lines may hold another.
    let scrub = report::Scrub {
        secrets: rules::key_names().filter_map(|name| (shared.keys)(name)).collect(),
        home: machine::home().to_string_lossy().into_owned(),
    };
    report::text(&facts, &scrub)
}
