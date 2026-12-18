//! The engine behind the Windows app (`clients/windows/APP.md`): it keeps
//! the session with the brain, the microphone, the keys and the services
//! together and tells the app what to show. It owns every rule: what may be
//! captured, what may act, when a question counts as answered.
//!
//! Everything here is OS-neutral and tested with fakes.

pub mod board;
pub mod ear;
pub mod engine;
pub mod http;
pub mod pick;
pub mod services;
pub mod settings;
pub mod store;
pub mod words;
