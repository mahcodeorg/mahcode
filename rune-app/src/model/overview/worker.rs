//! Reads and runs what the overview asks for, off the UI thread. Every request gets its own
//! thread, so a slow or failing one never holds back another or the chats.

use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use super::api::{self, Act, Data, Outcome, Refusal, Want};
use crate::model::source::Source;

#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    Fetch(Want),
    Act(Act),
    /// Read these again and again at their intervals, replacing what was watched before. Sent
    /// empty when the panel is gone.
    Watch(Vec<(Want, Duration)>),
}

#[derive(Debug)]
pub enum Message {
    Fetched(Want, Result<Data, String>),
    SessionsFetched(Instant, Result<Data, String>),
    Done(Act, Result<Outcome, Refusal>),
}

#[derive(Default)]
struct Shared {
    busy: HashSet<Want>,
    /// The last answer by key, so an unchanged poll redraws nothing.
    seen: HashMap<Want, Result<Data, String>>,
}

pub fn run(
    source: Source,
    commands: Receiver<Command>,
    deliver: impl Fn(Message) + Send + Sync + 'static,
) {
    let deliver = Arc::new(deliver);
    let shared = Arc::new(Mutex::new(Shared::default()));
    let mut watched: Vec<(Want, Duration, Instant)> = Vec::new();
    let read = |want: Want, polled: bool| {
        let (source, deliver, shared) = (source.clone(), deliver.clone(), shared.clone());
        let fresh = shared
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .busy
            .insert(want.key());
        // A poll does not pile onto a read still under way; a person's request always goes.
        if !fresh && polled {
            return;
        }
        std::thread::spawn(move || {
            let started = Instant::now();
            let result = api::fetch(&source, &want);
            let changed = {
                let mut shared = shared.lock().unwrap_or_else(PoisonError::into_inner);
                shared.busy.remove(&want.key());
                shared.seen.insert(want.key(), result.clone()) != Some(result.clone())
            };
            if changed || !polled {
                if want == Want::Sessions {
                    deliver(Message::SessionsFetched(started, result));
                } else {
                    deliver(Message::Fetched(want, result));
                }
            }
        });
    };
    loop {
        let due = watched.iter().map(|w| w.2).min();
        let command = match due {
            Some(at) => commands.recv_timeout(at.saturating_duration_since(Instant::now())),
            None => commands.recv().map_err(|_| RecvTimeoutError::Disconnected),
        };
        match command {
            Ok(Command::Fetch(want)) => read(want, false),
            Ok(Command::Act(act)) => {
                let (source, deliver) = (source.clone(), deliver.clone());
                std::thread::spawn(move || {
                    let result = api::run(&source, &act);
                    deliver(Message::Done(act, result));
                });
            }
            Ok(Command::Watch(wants)) => {
                let now = Instant::now();
                watched = wants
                    .into_iter()
                    .map(|(want, every)| (want, every, now + every))
                    .collect();
            }
            Err(RecvTimeoutError::Disconnected) => return,
            Err(RecvTimeoutError::Timeout) => {
                let now = Instant::now();
                for (want, every, due) in &mut watched {
                    if *due <= now {
                        *due = now + *every;
                        read(want.clone(), true);
                    }
                }
            }
        }
    }
}
