//! `freefall-windows.exe engine`: the app's engine on this computer.
//!
//! The engine itself (`freefall_client_core::app::engine`) is the same loop on
//! any OS. This gives it Windows: the screen, the apps, the keys, the
//! microphone, the services, and the app on the other end of two pipes, one
//! JSON line per message (clients/windows/APP.md).
//!
//! The pipe to the app never holds the engine up. Esc twice is handled on the
//! engine's thread, so an app that hangs and reads nothing must not stop it.

use std::io::{BufRead, BufReader, Read, Write};
use std::rc::Rc;
use std::sync::mpsc::{Receiver, Sender, SyncSender, TrySendError, channel, sync_channel};
use std::time::Duration;

use serde_json::Value;

use freefall_client_core::app::ear::{Ear, Talk};
use freefall_client_core::app::engine::{Engine, Host, Input};
use freefall_client_core::app::pick::Memory;
use freefall_client_core::app::services::Services;
use freefall_client_core::audio::{Microphone, Player};
use freefall_client_core::backend::{AppRef, Backends, Desktop, Extras};
use freefall_client_core::hotkey::{Chords, KeyAction};
use freefall_client_core::opener::Opener;
use freefall_client_core::protocol::Mode;
use freefall_client_core::session::UserMonitor;
use freefall_client_core::transport::WsTransport;

use super::audio::{WinMic, WinPlayer};
use super::desktop::WinDesktop;
use super::launch::WinLauncher;
use super::monitor::Monitor;
use super::system::WinSystem;
use super::{ax, capture, credentials, input, probe};
use crate::services::WinServices;

/// Lines that may wait for an app that reads slowly. More than this and it
/// hangs: what comes then is dropped, the newest state follows with the next
/// change.
const WAITING: usize = 4_096;
/// A line from the app longer than this is not one.
const MAX_LINE: u64 = 1 << 20;
const CONNECT: Duration = Duration::from_secs(5);

/// Run until the app says `quit` or closes its end. The process's exit code.
pub fn main() -> i32 {
    if let Err(e) = super::init() {
        eprintln!("engine: {e}");
        return 1;
    }
    let (inbox, input) = channel();
    let host = match WinHost::new(inbox.clone()) {
        Ok(h) => h,
        Err(e) => {
            // The app shows the last line of this when the engine ends at once.
            eprintln!("engine: {e}");
            return 1;
        }
    };
    listen(std::io::stdin(), inbox);
    // Memory and history are kept next to the app's settings.
    Engine::new(host, crate::services::machine::data_folder()).run(input);
    0
}

/// What the app writes, until it closes its end.
fn listen(from: impl Read + Send + 'static, to: Sender<Input>) {
    let read = move || {
        let mut from = BufReader::new(from);
        loop {
            let mut line = Vec::new();
            match from.by_ref().take(MAX_LINE).read_until(b'\n', &mut line) {
                Ok(0) | Err(_) => break,
                Ok(_) => {}
            }
            let text = line.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&line).trim_ascii();
            match serde_json::from_slice::<Value>(text) {
                Ok(v) => {
                    if to.send(Input::App(v)).is_err() {
                        return;
                    }
                }
                Err(_) if text.is_empty() => {}
                // Never the line itself: it may be what the user typed.
                Err(e) => eprintln!("engine: a line from the app is not JSON ({e})"),
            }
        }
        let _ = to.send(Input::Gone);
    };
    let _ = std::thread::Builder::new().name("freefall-app-in".into()).spawn(read);
}

/// Writes to the app on a thread of its own.
fn speaker(mut to: impl Write + Send + 'static) -> SyncSender<String> {
    let (tx, rx): (SyncSender<String>, Receiver<String>) = sync_channel(WAITING);
    let _ = std::thread::Builder::new()
        .name("freefall-app-out".into())
        .spawn(move || {
            for line in rx {
                if to
                    .write_all(line.as_bytes())
                    .and_then(|_| to.write_all(b"\n"))
                    .and_then(|_| to.flush())
                    .is_err()
                {
                    return; // the app is gone; its end of stdin says so too
                }
            }
        });
    tx
}

struct WinHost {
    out: SyncSender<String>,
    own: Vec<u32>,
    desktop: WinDesktop,
    services: WinServices,
    ear: Ear,
    player: WinPlayer,
    monitor: Rc<Monitor>,
}

impl WinHost {
    fn new(inbox: Sender<Input>) -> Result<WinHost, String> {
        // Without the hooks Esc would stop nothing, so there is no engine.
        let monitor = Rc::new(Monitor::start()?);
        let me = std::process::id();
        // The app that started the engine: its windows are Freefall's too.
        let own: Vec<u32> = [Some(me), probe::parent(me)].into_iter().flatten().collect();

        let heard = inbox.clone();
        let ear = Ear::new(
            || Ok(Box::new(WinMic::new()) as Box<dyn Microphone>),
            move |h| drop(heard.send(Input::Heard(h))),
        );

        let (events, said) = channel();
        let exe = std::env::current_exe().unwrap_or_default();
        let services = WinServices::new(events, exe, credentials::read);
        let to = inbox.clone();
        spawn("freefall-services", move || {
            for e in said {
                if to.send(Input::Service(e)).is_err() {
                    return;
                }
            }
        });

        let (keys, pressed) = (ear.keys(), monitor.key_events());
        spawn("freefall-keys", move || {
            for e in pressed {
                let sent = match e.action {
                    KeyAction::TalkDown => {
                        keys.send(Talk::Down);
                        Ok(())
                    }
                    KeyAction::TalkUp => {
                        keys.send(Talk::Up);
                        Ok(())
                    }
                    KeyAction::TalkCancel => {
                        keys.send(Talk::Cancel);
                        Ok(())
                    }
                    // Pressed and let go at once: no speech, the panel.
                    KeyAction::TalkTap => {
                        keys.send(Talk::Cancel);
                        inbox.send(Input::OpenKey)
                    }
                    KeyAction::Open => inbox.send(Input::OpenKey),
                    KeyAction::Stop => inbox.send(Input::StopKey),
                };
                if sent.is_err() {
                    return;
                }
            }
        });

        Ok(WinHost {
            out: speaker(std::io::stdout()),
            desktop: WinDesktop::new(own.clone()),
            own,
            services,
            ear,
            player: WinPlayer::new(),
            monitor,
        })
    }
}

fn spawn(name: &str, work: impl FnOnce() + Send + 'static) {
    let _ = std::thread::Builder::new().name(name.into()).spawn(work);
}

impl Host for WinHost {
    type Link = WsTransport;

    fn version(&self) -> String {
        env!("CARGO_PKG_VERSION").into()
    }

    fn tell(&mut self, line: Value) {
        if let Err(TrySendError::Full(_)) = self.out.try_send(line.to_string()) {
            eprintln!("engine: the app does not read; a message was dropped");
        }
    }

    fn connect(&mut self, url: &str) -> Result<WsTransport, String> {
        WsTransport::connect(url, CONNECT)
    }

    fn backends(&mut self, mode: Mode, bound: Option<&AppRef>) -> Result<Backends, String> {
        let target = bound.map(|a| a.binding);
        // In Background mode elements act only in ways that leave the user's
        // focus alone. Otherwise UI Automation gives every control the focus
        // before it does anything, and waits two seconds when it cannot.
        let mut elements = ax::WinAx::new(mode == Mode::Background)?;
        elements.set_own(&self.own);
        let own = self.own.clone();
        Ok(Backends {
            capture: Box::new(capture::WinCapture::new(target)?),
            ax: Box::new(elements),
            input: Box::new(input::WinInput::new(&self.own)),
            probe: Box::new(probe::WinProbe),
            extras: Extras {
                launcher: Some(Opener::new(move || {
                    super::init()?;
                    Ok(Box::new(WinLauncher::new(own)?) as Box<dyn freefall_client_core::backend::Launcher>)
                })),
                system: Some(Box::new(WinSystem::new(&self.own))),
                desktop: Some(Box::new(WinDesktop::new(self.own.clone()))),
            },
        })
    }

    fn memory(&self) -> Option<Memory> {
        crate::services::machine::memory().map(|(total, free)| Memory { total, free })
    }

    fn find_app(&mut self, exe: &str) -> Option<AppRef> {
        let wanted = exe.trim().trim_end_matches(".exe");
        self.desktop
            .apps()
            .into_iter()
            .find(|a| a.exe.eq_ignore_ascii_case(wanted))
    }

    fn desktop(&mut self) -> &mut dyn Desktop {
        &mut self.desktop
    }

    fn services(&mut self) -> &mut dyn Services {
        &mut self.services
    }

    fn ear(&self) -> &Ear {
        &self.ear
    }

    fn play(&mut self, pcm: &[u8]) {
        if pcm.is_empty() {
            self.player.stop();
        } else {
            self.player.play(pcm);
        }
    }

    fn set_keys(&mut self, talk: &str, open: &str, stop: &str) -> Result<(), String> {
        let (chords, problems) = Chords::read(talk, open, stop);
        self.monitor.set_keys(chords);
        if problems.is_empty() {
            Ok(())
        } else {
            Err(problems.join(" "))
        }
    }

    fn monitor(&mut self) -> UserMonitor {
        let monitor = self.monitor.clone();
        Box::new(move || monitor.drain())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn heard(text: &str) -> Vec<Input> {
        let (tx, rx) = channel();
        listen(Cursor::new(text.as_bytes().to_vec()), tx);
        rx.iter().collect()
    }

    #[test]
    fn every_json_line_reaches_the_engine_and_the_end_too() {
        let got = heard("\u{feff}{\"do\":\"stop\"}\r\n\nnot json\n{\"do\":\"quit\"}");
        assert_eq!(
            got,
            [
                Input::App(serde_json::json!({ "do": "stop" })),
                Input::App(serde_json::json!({ "do": "quit" })),
                Input::Gone,
            ]
        );
    }

    #[test]
    fn an_app_that_reads_nothing_does_not_hold_the_engine_up() {
        struct Stuck;
        impl Write for Stuck {
            fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
                loop {
                    std::thread::sleep(Duration::from_secs(1));
                }
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        let out = speaker(Stuck);
        let began = std::time::Instant::now();
        let full = (0..WAITING + 10).filter(|_| out.try_send("x".into()).is_err()).count();
        assert!(full > 0);
        assert!(began.elapsed() < Duration::from_secs(2));
    }
}
