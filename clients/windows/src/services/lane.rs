//! One kind of work at a time, the newest request wins.
//!
//! The engine asks on its own thread and never waits; the work runs on other
//! threads and answers through one channel. A [`Lane`] keeps the two in step:
//! a newer request cancels the one that runs, and from that moment nothing of
//! the older one reaches the channel any more. So events of one kind always
//! come in the order of the requests, whatever the threads do.

use std::sync::mpsc::Sender;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::Duration;

use freefall_client_core::app::http::Cancel;
use freefall_client_core::app::services::Event;

pub struct Lane(Arc<Inner>);

struct Inner {
    events: Sender<Event>,
    state: Mutex<State>,
    changed: Condvar,
}

#[derive(Default)]
struct State {
    /// The number of the request that may speak.
    turn: u64,
    cancel: Cancel,
    /// What the engine hears if the request is cut short.
    closing: Option<Event>,
}

/// One request's right to speak, until a newer one takes it.
#[derive(Clone)]
pub struct Turn {
    lane: Arc<Inner>,
    number: u64,
    cancel: Cancel,
}

impl Lane {
    pub fn new(events: Sender<Event>) -> Lane {
        Lane(Arc::new(Inner {
            events,
            state: Mutex::default(),
            changed: Condvar::new(),
        }))
    }

    /// Ends the request that runs and gives the next one its turn. `closing`
    /// is sent if that one is cut short before it finished.
    pub fn next(&self, closing: Option<Event>) -> Turn {
        let mut state = self.0.lock();
        self.0.end(&mut state);
        state.closing = closing;
        Turn {
            lane: self.0.clone(),
            number: state.turn,
            cancel: state.cancel.clone(),
        }
    }

    /// Ends the request that runs. Its closing event, if it has one, is in the
    /// channel when this returns, and nothing of it comes later.
    pub fn stop(&self) {
        let mut state = self.0.lock();
        self.0.end(&mut state);
    }
}

impl Inner {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn end(&self, state: &mut State) {
        state.cancel.cancel();
        if let Some(closing) = state.closing.take() {
            let _ = self.events.send(closing);
        }
        state.turn += 1;
        state.cancel = Cancel::default();
        self.changed.notify_all();
    }
}

impl Turn {
    pub fn is_current(&self) -> bool {
        self.lane.lock().turn == self.number
    }

    /// Ends a request to Ollama when this turn is over.
    pub fn cancel(&self) -> &Cancel {
        &self.cancel
    }

    /// Sends an event, unless a newer request took the turn: then false.
    pub fn say(&self, event: Event) -> bool {
        let state = self.lane.lock();
        // Under the lock: between the check and the send nobody takes the turn.
        state.turn == self.number && self.lane.events.send(event).is_ok()
    }

    /// The last event of this request: its closing one is not needed any more.
    pub fn finish(&self, event: Event) -> bool {
        let mut state = self.lane.lock();
        if state.turn != self.number {
            return false;
        }
        state.closing = None;
        self.lane.events.send(event).is_ok()
    }

    /// Sleeps for `time`, or until the turn is over: then false.
    pub fn pause(&self, time: Duration) -> bool {
        let state = self.lane.lock();
        let (state, _) = self
            .lane
            .changed
            .wait_timeout_while(state, time, |s| s.turn == self.number)
            .unwrap_or_else(|e| e.into_inner());
        state.turn == self.number
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use freefall_client_core::app::services::Progress;
    use std::sync::mpsc::channel;
    use std::time::Instant;

    fn pull(name: &str, done: f64, end: Option<Result<(), String>>) -> Event {
        Event::Pull {
            name: name.into(),
            progress: Progress { done, end },
        }
    }

    #[test]
    fn a_newer_request_silences_the_older_one_after_its_closing_word() {
        let (tx, rx) = channel();
        let lane = Lane::new(tx);
        let cut = |name| Some(pull(name, 0.0, Some(Err("Cancelled".into()))));
        let a = lane.next(cut("a"));
        assert!(a.say(pull("a", 0.5, None)));
        let b = lane.next(cut("b"));
        assert!(a.cancel().is_cancelled() && !b.cancel().is_cancelled());
        assert!(!a.is_current() && !a.say(pull("a", 0.6, None)) && !a.finish(pull("a", 1.0, Some(Ok(())))));
        assert!(b.finish(pull("b", 1.0, Some(Ok(())))));
        lane.stop();
        assert!(!b.is_current() && b.cancel().is_cancelled());
        lane.stop();
        let heard: Vec<Event> = rx.try_iter().collect();
        assert_eq!(
            heard,
            [pull("a", 0.5, None), cut("a").unwrap(), pull("b", 1.0, Some(Ok(()))),],
            "a finished request has no closing word, and stopping twice says nothing"
        );
    }

    #[test]
    fn a_pause_ends_with_the_turn() {
        let (tx, _rx) = channel();
        let lane = Lane::new(tx);
        let turn = lane.next(None);
        let start = Instant::now();
        assert!(turn.pause(Duration::from_millis(30)));
        assert!(start.elapsed() >= Duration::from_millis(30));
        let waiting = turn.clone();
        let t = std::thread::spawn(move || waiting.pause(Duration::from_secs(60)));
        std::thread::sleep(Duration::from_millis(50));
        lane.stop();
        assert!(!t.join().unwrap());
        assert!(start.elapsed() < Duration::from_secs(30));
        assert!(!turn.pause(Duration::from_secs(60)), "at once when it is over already");
    }
}
