//! Runs a [`Launcher`] on a thread of its own. Starting an app takes seconds
//! on a slow disk, and Esc twice, the stop button and a question must work
//! meanwhile, so the session starts a job and comes back for its result.

use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};

use crate::backend::{Launcher, OpenKind, Opened, Show};

/// What a job found or opened.
#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    /// Dry run: what it is.
    Found(OpenKind),
    Opened(Opened),
}

enum Job {
    Find(String),
    Open { name: String, show: Show },
}

pub struct Opener {
    jobs: Sender<(u64, Job)>,
    done: Receiver<(u64, Result<Outcome, String>)>,
    serial: u64,
    gone: bool,
}

impl Opener {
    /// `make` builds the launcher on its thread (COM objects belong to the
    /// thread that made them). When it fails, every job answers with its error.
    pub fn new(make: impl FnOnce() -> Result<Box<dyn Launcher>, String> + Send + 'static) -> Opener {
        let (jobs, todo) = channel::<(u64, Job)>();
        let (tx, done) = channel();
        let spawned = std::thread::Builder::new()
            .name("freefall-opener".into())
            .spawn(move || {
                let mut launcher = make();
                while let Ok((id, job)) = todo.recv() {
                    let result = match &mut launcher {
                        Err(e) => Err(format!("open_failed: {e}")),
                        Ok(l) => match job {
                            Job::Find(name) => l.find(&name).map(Outcome::Found),
                            Job::Open { name, show } => l.open(&name, show).map(Outcome::Opened),
                        },
                    };
                    if tx.send((id, result)).is_err() {
                        return;
                    }
                }
            });
        Opener {
            jobs,
            done,
            serial: 0,
            gone: spawned.is_err(),
        }
    }

    fn start(&mut self, job: Job) -> u64 {
        self.serial += 1;
        if self.jobs.send((self.serial, job)).is_err() {
            self.gone = true;
        }
        self.serial
    }

    /// Dry run: only say what `name` is.
    pub fn find(&mut self, name: &str) -> u64 {
        self.start(Job::Find(name.into()))
    }

    pub fn open(&mut self, name: &str, show: Show) -> u64 {
        self.start(Job::Open {
            name: name.into(),
            show,
        })
    }

    /// The result of `job`, once it is there. Results of jobs given up are dropped.
    pub fn poll(&mut self, job: u64) -> Option<Result<Outcome, String>> {
        loop {
            match self.done.try_recv() {
                Ok((id, result)) if id == job => return Some(result),
                Ok(_) => continue,
                Err(TryRecvError::Empty) if !self.gone => return None,
                Err(_) => {
                    return Some(Err(
                        "open_failed: opening apps stopped working. Restart Freefall.".into()
                    ));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    struct Fake;
    impl Launcher for Fake {
        fn find(&mut self, name: &str) -> Result<OpenKind, String> {
            match name {
                "Notes" => Ok(OpenKind::App),
                _ => Err("open_not_found".into()),
            }
        }
        fn open(&mut self, name: &str, _show: Show) -> Result<Opened, String> {
            if name == "panic" {
                panic!("a launcher bug");
            }
            Ok(Opened {
                kind: OpenKind::App,
                app: Some(name.into()),
                target: None,
            })
        }
    }

    fn wait(o: &mut Opener, job: u64) -> Result<Outcome, String> {
        let start = Instant::now();
        loop {
            if let Some(r) = o.poll(job) {
                return r;
            }
            assert!(start.elapsed() < Duration::from_secs(5));
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    #[test]
    fn results_come_back_to_their_own_job() {
        let mut o = Opener::new(|| Ok(Box::new(Fake)));
        let given_up = o.open("A", Show::Behind);
        let job = o.find("Notes");
        assert_ne!(given_up, job);
        assert_eq!(wait(&mut o, job), Ok(Outcome::Found(OpenKind::App)));
        let job = o.find("Nope");
        assert_eq!(wait(&mut o, job), Err("open_not_found".into()));
    }

    #[test]
    fn a_launcher_that_cannot_start_or_dies_answers_in_words() {
        let mut o = Opener::new(|| Err("no COM".into()));
        let job = o.open("A", Show::Must);
        assert_eq!(wait(&mut o, job), Err("open_failed: no COM".into()));
        let mut o = Opener::new(|| Ok(Box::new(Fake)));
        let job = o.open("panic", Show::Must);
        assert!(wait(&mut o, job).unwrap_err().starts_with("open_failed: "));
        let job = o.open("A", Show::Must);
        assert!(wait(&mut o, job).unwrap_err().starts_with("open_failed: "));
    }
}
