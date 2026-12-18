//! What the app's engine asks of this computer besides the session's seams
//! (`freefall_client_core::app::services`): the brain's process, Ollama and its
//! models, speech models, notes, and the diagnostic report.
//!
//! What decides something is OS-neutral and tested on any OS: `ollama` (what
//! Ollama is started with, what its answers mean), `speech`, `notes`, `report`,
//! `lane` (the newest request wins) and, for the brain, `crate::brain`. The
//! modules compiled on Windows only start programs, wait and ask.
//!
//! Memory: everything that is started here lives in a job object that Windows
//! ends with the engine. So the brain and an Ollama this app started, with the
//! model in it, are gone when Freefall is, after a crash too. An Ollama that
//! ran before is never ended; only the model this app loaded into it is
//! unloaded when Freefall closes.

pub mod environment;
pub mod lane;
pub mod notes;
pub mod ollama;
pub mod output;
pub mod report;
pub mod speech;

#[cfg(windows)]
mod brain;
#[cfg(windows)]
pub mod machine;
#[cfg(windows)]
pub mod process;
#[cfg(windows)]
mod server;
#[cfg(windows)]
mod tools;
#[cfg(windows)]
mod win;

#[cfg(windows)]
pub use win::{Keys, WinServices};
