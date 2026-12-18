//! What the app engine needs besides the session's seams: the brain's
//! process, Ollama, speech models, notes and the report. All of it is slow
//! (processes, disk, downloads), so every call returns at once and the answer
//! comes as an [`Event`] through the channel the engine gave. No call may
//! block the engine: Esc twice is handled on the same thread.

/// How to start the brain. Another value in any field needs a restart.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct BrainSpec {
    /// `ws://127.0.0.1:8765/v1/session`.
    pub url: String,
    /// Start the bundled brain when none of ours listens there.
    pub start: bool,
    /// The planner, `vendor:model`; never empty.
    pub provider: String,
    /// Speech-to-text; empty: one on this computer, else off.
    pub stt: String,
    /// ISO 639-1, empty detects.
    pub stt_language: String,
    /// The hands-free provider (`local`, or a hosted one whose key the brain needs).
    pub live: String,
}

/// Something went wrong, in words a person understands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem {
    /// For the companion, 40 characters at most.
    pub short: String,
    /// What happened and what to do.
    pub full: String,
    /// The button next to it: `model`, `voice`, `retry` or empty.
    pub action: &'static str,
}

impl Problem {
    pub fn new(short: impl Into<String>, full: impl Into<String>, action: &'static str) -> Self {
        Problem {
            short: short.into(),
            full: full.into(),
            action,
        }
    }
}

/// A model Ollama has on disk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Model {
    /// As Ollama names it, `lfm2.5:1.2b`.
    pub name: String,
    pub bytes: u64,
    /// Takes pictures.
    pub vision: bool,
    /// In memory now.
    pub loaded: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpeechState {
    Missing,
    Installing,
    Ready,
    Error,
}

/// An on-device speech model the brain offers.
#[derive(Debug, Clone, PartialEq)]
pub struct SpeechModel {
    /// The stt spec it is picked with, `whisper-local:base`.
    pub id: String,
    pub name: String,
    pub size_mb: u32,
    /// "English, fast".
    pub note: String,
    pub state: SpeechState,
}

/// The error of a download that the user cancelled or another one replaced.
pub const CANCELLED: &str = "Cancelled";

#[derive(Debug, Clone, PartialEq)]
pub struct Progress {
    /// 0 to 1.
    pub done: f64,
    /// Set once: it is over, with the error or without ([`CANCELLED`]).
    pub end: Option<Result<(), String>>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Notes {
    pub app: String,
    pub lines: Vec<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// The brain started as `run` answers at `url` (another port when the
    /// asked one is taken). `token`: what it must prove; None: a brain
    /// somebody else started.
    BrainUp {
        run: u64,
        url: String,
        token: Option<String>,
    },
    /// Brain `run` did not start, or it ended by itself.
    BrainDown {
        run: u64,
        problem: Problem,
    },
    /// Ollama answers on this computer.
    OllamaUp,
    /// It is not installed, did not start or went away.
    OllamaDown {
        problem: Problem,
    },
    /// Answer to `list_models`; None while Ollama does not run.
    Models(Option<Vec<Model>>),
    /// Answer to `warm`: the model is in memory, or why not.
    Warm {
        model: String,
        result: Result<(), Problem>,
    },
    Pull {
        name: String,
        progress: Progress,
    },
    SpeechModels(Vec<SpeechModel>),
    Speech {
        id: String,
        progress: Progress,
    },
    Notes(Vec<Notes>),
    /// Answer to `report`.
    Report(String),
}

pub trait Services {
    /// Start the brain as `run`, stopping an earlier one. `BrainUp` or
    /// `BrainDown` follows, and `BrainDown` later if it ends by itself.
    fn start_brain(&mut self, run: u64, spec: &BrainSpec);
    /// Stop it. No event follows.
    fn stop_brain(&mut self);
    /// Make Ollama answer, starting `dir\ollama.exe` (empty: the usual
    /// places) when `start` and nothing listens. `OllamaUp` or `OllamaDown`.
    fn ensure_ollama(&mut self, dir: &str, start: bool);
    /// `Models`.
    fn list_models(&mut self);
    /// Load `model` into memory, ready for the first request. `Warm`.
    fn warm(&mut self, model: &str);
    /// Download `name`. `Pull` events until one with `end`.
    fn pull(&mut self, name: &str);
    fn cancel_pull(&mut self);
    /// `SpeechModels`.
    fn list_speech(&mut self);
    /// Download a speech model. `Speech` events until one with `end`.
    fn install_speech(&mut self, id: &str);
    fn remove_speech(&mut self, id: &str);
    fn cancel_speech(&mut self);
    /// `Notes`.
    fn list_notes(&mut self);
    /// Add a note for `app`; empty removes the app's notes. `Notes` follows.
    fn set_note(&mut self, app: &str, text: &str);
    /// A key for `vendor` (`openai`, `openrouter`, ...) is saved.
    fn has_key(&mut self, vendor: &str) -> bool;
    /// What is installed, what runs and the last lines the brain and Ollama
    /// wrote, without keys, names of files or anything the user said. `Report`.
    fn report(&mut self);
    /// Stop everything this app started.
    fn shutdown(&mut self);
}
