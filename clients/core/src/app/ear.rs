//! The microphone on a thread of its own. The engine may be busy for half a
//! second reading a browser when the user presses the talk keys; the first
//! word must not wait for that. So the keys go here first, the microphone
//! opens at once, and the engine gets what happened in order.
//!
//! The microphone is open only between a start and its end, and never while
//! the engine does not allow it (no consent, hands-free owns it).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::audio::{MicDevice, MicEvent, Microphone};

/// A talk shorter than this is a tap of the keys, not speech.
pub const TAP: Duration = Duration::from_millis(180);
/// The longest push to talk. The brain takes no more either.
pub const MAX_TALK: Duration = Duration::from_secs(120);
/// How long the last words of a closing microphone may take to arrive.
const TAIL: Duration = Duration::from_millis(400);

/// What the talk keys did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Talk {
    Down,
    Up,
    /// Pressed and let go at once, or another key joined: nothing was said.
    Cancel,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Heard {
    /// The microphone opened for push to talk.
    Open,
    Audio(Vec<u8>),
    Level(f32),
    /// The user let go: transcribe it.
    Done,
    /// Nothing was meant.
    Cancelled,
    /// It is open and delivers silence, and why.
    Muted(String),
    /// It could not open, or stopped by itself.
    Failed(String),
    Devices(Vec<MicDevice>),
}

enum Order {
    Talk(Talk),
    /// Hands-free: stays open until `Close`.
    Stream,
    Close,
    Device(String),
    Devices,
    Quit,
}

pub struct Ear {
    orders: Sender<Order>,
    allowed: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

/// Hands the talk keys to the ear from the key hook's thread.
#[derive(Clone)]
pub struct TalkKeys(Sender<Order>);

impl TalkKeys {
    pub fn send(&self, t: Talk) {
        let _ = self.0.send(Order::Talk(t));
    }
}

impl Ear {
    /// `make` builds the microphone on the ear's thread. `out` hears
    /// everything, in order.
    pub fn new(
        make: impl FnOnce() -> Result<Box<dyn Microphone>, String> + Send + 'static,
        out: impl Fn(Heard) + Send + Sync + 'static,
    ) -> Ear {
        let (orders, inbox) = channel();
        let allowed = Arc::new(AtomicBool::new(false));
        let may = allowed.clone();
        let thread = std::thread::Builder::new()
            .name("freefall-ear".into())
            .spawn(move || listen(make(), inbox, may, Arc::new(out)))
            .ok();
        Ear {
            orders,
            allowed,
            thread,
        }
    }

    pub fn keys(&self) -> TalkKeys {
        TalkKeys(self.orders.clone())
    }
    /// Whether push to talk may open the microphone.
    pub fn allow(&self, yes: bool) {
        self.allowed.store(yes, Ordering::SeqCst);
    }
    /// The microphone button of the app does what the talk keys do.
    pub fn talk(&self, t: Talk) {
        let _ = self.orders.send(Order::Talk(t));
    }
    /// Hands-free: open until `close`.
    pub fn stream(&self) {
        let _ = self.orders.send(Order::Stream);
    }
    pub fn close(&self) {
        let _ = self.orders.send(Order::Close);
    }
    /// The device to open next; "" is the system default.
    pub fn device(&self, id: &str) {
        let _ = self.orders.send(Order::Device(id.into()));
    }
    /// Ask for the list of microphones (`Heard::Devices`).
    pub fn devices(&self) {
        let _ = self.orders.send(Order::Devices);
    }
}

impl Drop for Ear {
    fn drop(&mut self) {
        let _ = self.orders.send(Order::Quit);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Open {
    No,
    Talk(Instant),
    Stream,
}

type Out = Arc<dyn Fn(Heard) + Send + Sync>;

fn listen(
    mic: Result<Box<dyn Microphone>, String>,
    inbox: Receiver<Order>,
    allowed: Arc<AtomicBool>,
    out: Arc<impl Fn(Heard) + Send + Sync + 'static>,
) {
    let out: Out = out;
    let (mut mic, broken) = match mic {
        Ok(m) => (Some(m), None),
        Err(e) => (None, Some(e)),
    };
    let mut device = String::new();
    let mut open = Open::No;
    // Audio of the current opening only: a late chunk of an earlier one is dropped.
    let current = Arc::new(Mutex::new(0u64));
    // Ends when everything of the opening was handed over.
    let mut tail: Option<Receiver<()>> = None;
    let start = |mic: &mut Option<Box<dyn Microphone>>, device: &str| -> Result<Receiver<()>, String> {
        let Some(mic) = mic.as_mut() else {
            return Err(broken
                .clone()
                .unwrap_or_else(|| "The microphone does not work here.".into()));
        };
        let (tx, rx) = channel::<MicEvent>();
        let run = {
            let mut n = current.lock().unwrap_or_else(|e| e.into_inner());
            *n += 1;
            *n
        };
        let (out, current) = (out.clone(), current.clone());
        let (ended, tail) = channel::<()>();
        let spawned = std::thread::Builder::new()
            .name("freefall-ear-audio".into())
            .spawn(move || {
                let _ended = ended;
                for e in rx {
                    if *current.lock().unwrap_or_else(|e| e.into_inner()) != run {
                        return;
                    }
                    match e {
                        MicEvent::Chunk(pcm) => out(Heard::Audio(pcm)),
                        MicEvent::Level(v) => out(Heard::Level(v)),
                        MicEvent::Muted(why) => out(Heard::Muted(why)),
                        MicEvent::Failed(why) => out(Heard::Failed(why)),
                    }
                }
            });
        spawned.map_err(|e| format!("The microphone could not start: {e}"))?;
        mic.start(device, tx).map(|()| tail)
    };
    // Close it and wait for its last words, but not for a device that hangs.
    let stop = |mic: &mut Option<Box<dyn Microphone>>, tail: &mut Option<Receiver<()>>| {
        if let Some(m) = mic.as_mut() {
            m.stop();
        }
        if let Some(t) = tail.take() {
            let _ = t.recv_timeout(TAIL);
        }
        *current.lock().unwrap_or_else(|e| e.into_inner()) += 1;
    };
    loop {
        // A key-up that never came must not leave the microphone open.
        let order = match open {
            Open::Talk(since) => match inbox.recv_timeout(MAX_TALK.saturating_sub(since.elapsed())) {
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => Order::Talk(Talk::Up),
                Err(_) => return,
                Ok(o) => o,
            },
            _ => match inbox.recv() {
                Ok(o) => o,
                Err(_) => return,
            },
        };
        match (order, open) {
            (Order::Talk(Talk::Down), Open::No) if allowed.load(Ordering::SeqCst) => {
                // Said before the device opens, so the rings show at once.
                let since = Instant::now();
                out(Heard::Open);
                match start(&mut mic, &device) {
                    Ok(t) => {
                        tail = Some(t);
                        open = Open::Talk(since);
                    }
                    Err(e) => out(Heard::Failed(e)),
                }
            }
            // Not allowed, or hands-free already listens.
            (Order::Talk(Talk::Down), Open::No) => out(Heard::Open),
            (Order::Talk(Talk::Down), _) => {}
            (Order::Talk(end), Open::Talk(since)) => {
                let held = since.elapsed();
                stop(&mut mic, &mut tail);
                open = Open::No;
                out(match end {
                    Talk::Up if held >= TAP => Heard::Done,
                    _ => Heard::Cancelled,
                });
            }
            (Order::Talk(_), Open::No) => out(Heard::Cancelled),
            (Order::Talk(_), Open::Stream) => {}
            (Order::Stream, Open::Stream) => {}
            (Order::Stream, was) => {
                if was != Open::No {
                    stop(&mut mic, &mut tail);
                }
                match start(&mut mic, &device) {
                    Ok(t) => {
                        tail = Some(t);
                        open = Open::Stream;
                    }
                    Err(e) => {
                        open = Open::No;
                        out(Heard::Failed(e));
                    }
                }
            }
            (Order::Close, Open::No) => {}
            (Order::Close, _) => {
                stop(&mut mic, &mut tail);
                open = Open::No;
            }
            (Order::Device(id), _) => {
                let changed = id != device;
                device = id;
                // Opening a slow device costs the first words: ready it now.
                if open == Open::No
                    && allowed.load(Ordering::SeqCst)
                    && let Some(m) = mic.as_mut()
                {
                    m.prepare(&device);
                }
                if changed && open == Open::Stream {
                    stop(&mut mic, &mut tail);
                    match start(&mut mic, &device) {
                        Ok(t) => tail = Some(t),
                        Err(e) => {
                            open = Open::No;
                            out(Heard::Failed(e));
                        }
                    }
                }
            }
            (Order::Devices, _) => out(Heard::Devices(mic.as_mut().map(|m| m.devices()).unwrap_or_default())),
            (Order::Quit, _) => {
                stop(&mut mic, &mut tail);
                return;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Sends one chunk when it opens and a tail when it stops.
    struct FakeMic {
        open: Option<Sender<MicEvent>>,
        fail: Option<String>,
        used: Arc<Mutex<Vec<String>>>,
    }
    impl Microphone for FakeMic {
        fn devices(&mut self) -> Vec<MicDevice> {
            vec![MicDevice {
                id: "a".into(),
                name: "Mic A".into(),
                default: true,
            }]
        }
        fn start(&mut self, device: &str, events: Sender<MicEvent>) -> Result<(), String> {
            self.used.lock().unwrap().push(format!("start {device}"));
            if let Some(e) = &self.fail {
                return Err(e.clone());
            }
            events.send(MicEvent::Chunk(vec![1; 4])).unwrap();
            self.open = Some(events);
            Ok(())
        }
        fn stop(&mut self) {
            if let Some(tx) = self.open.take() {
                self.used.lock().unwrap().push("stop".into());
                tx.send(MicEvent::Chunk(vec![2; 2])).unwrap();
            }
        }
    }

    fn ear(fail: Option<&str>) -> (Ear, Receiver<Heard>, Arc<Mutex<Vec<String>>>) {
        let (tx, rx) = channel();
        let used = Arc::new(Mutex::new(Vec::new()));
        let mic = FakeMic {
            open: None,
            fail: fail.map(str::to_string),
            used: used.clone(),
        };
        // Sender is Sync since Rust 1.72, so the closure may be shared.
        let e = Ear::new(
            move || Ok(Box::new(mic)),
            move |h| {
                let _ = tx.send(h);
            },
        );
        (e, rx, used)
    }
    fn heard(rx: &Receiver<Heard>, n: usize) -> Vec<Heard> {
        (0..n)
            .map(|_| rx.recv_timeout(Duration::from_secs(5)).unwrap())
            .collect()
    }

    #[test]
    fn speech_arrives_whole_and_before_its_end() {
        let (e, rx, used) = ear(None);
        e.allow(true);
        e.device("a");
        let keys = e.keys();
        keys.send(Talk::Down);
        std::thread::sleep(TAP + Duration::from_millis(50));
        keys.send(Talk::Up);
        assert_eq!(
            heard(&rx, 4),
            [
                Heard::Open,
                Heard::Audio(vec![1; 4]),
                Heard::Audio(vec![2; 2]),
                Heard::Done
            ]
        );
        assert_eq!(used.lock().unwrap().as_slice(), ["start a", "stop"]);
    }

    #[test]
    fn a_tap_or_another_shortcut_says_nothing() {
        let (e, rx, _) = ear(None);
        e.allow(true);
        for end in [Talk::Up, Talk::Cancel] {
            e.talk(Talk::Down);
            e.talk(end);
            assert_eq!(heard(&rx, 4)[3], Heard::Cancelled);
        }
    }

    #[test]
    fn the_microphone_stays_closed_without_consent() {
        let (e, rx, used) = ear(None);
        e.talk(Talk::Down);
        e.talk(Talk::Up);
        assert_eq!(heard(&rx, 2), [Heard::Open, Heard::Cancelled]);
        assert!(used.lock().unwrap().is_empty());
    }

    #[test]
    fn a_broken_microphone_says_why() {
        let (e, rx, _) = ear(Some("No microphone is connected."));
        e.allow(true);
        e.talk(Talk::Down);
        assert_eq!(
            heard(&rx, 2),
            [Heard::Open, Heard::Failed("No microphone is connected.".into())]
        );
        e.devices();
        assert!(matches!(&heard(&rx, 1)[0], Heard::Devices(d) if d.len() == 1));
    }

    #[test]
    fn hands_free_owns_the_microphone_until_it_is_closed() {
        let (e, rx, used) = ear(None);
        e.allow(true);
        e.stream();
        assert_eq!(heard(&rx, 1), [Heard::Audio(vec![1; 4])]);
        e.talk(Talk::Down);
        e.talk(Talk::Up);
        e.device("b");
        assert_eq!(
            heard(&rx, 2),
            [Heard::Audio(vec![2; 2]), Heard::Audio(vec![1; 4])],
            "the last words of the old one, then the new one"
        );
        e.close();
        drop(e);
        assert_eq!(used.lock().unwrap().as_slice(), ["start ", "stop", "start b", "stop"]);
    }
}
