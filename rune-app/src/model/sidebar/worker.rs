//! Reads sidebar data off the UI thread. An unchanged polled answer delivers nothing, so the
//! window is not redrawn when nothing changed.

use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use super::api::{self, Data, Want};
use crate::model::source::Source;

#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    Fetch(Want),
    /// Fetch projects, sessions, ui-state and workspaces for the known projects.
    RefreshAll(Vec<String>),
    /// Poll periodically.
    Watch(Duration),
}

#[derive(Debug)]
pub struct Message {
    pub want: Want,
    pub result: Result<Data, String>,
}

#[derive(Default)]
struct Shared {
    busy: HashSet<Want>,
    seen: HashMap<Want, Result<Data, String>>,
    project_ids: Vec<String>,
}

pub fn fetch_all_sync(source: &Source, store: &mut super::store::Store) {
    let projects_res = api::fetch(source, &Want::Projects);
    let ids: Vec<String> = match &projects_res {
        Ok(Data::Projects(list)) => list.iter().map(|p| p.id.clone()).collect(),
        _ => Vec::new(),
    };
    store.apply(&Want::Projects, projects_res);
    store.apply(&Want::Sessions, api::fetch(source, &Want::Sessions));
    store.apply(&Want::UiState, api::fetch(source, &Want::UiState));
    for id in ids {
        let want = Want::Workspaces(id);
        store.apply(&want, api::fetch(source, &want));
    }
}

pub fn run(
    source: Source,
    commands: Receiver<Command>,
    deliver: impl Fn(Message) + Send + Sync + 'static,
) {
    let deliver = Arc::new(deliver);
    let shared = Arc::new(Mutex::new(Shared::default()));
    let mut interval: Option<Duration> = None;
    let mut due: Option<Instant> = None;

    let read = |want: Want, polled: bool| {
        let (source, deliver, shared) = (source.clone(), deliver.clone(), shared.clone());
        let fresh = shared
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .busy
            .insert(want.clone());
        if !fresh && polled {
            return;
        }
        std::thread::spawn(move || {
            let result = api::fetch(&source, &want);
            if let Ok(Data::Projects(ref list)) = result {
                let ids: Vec<String> = list.iter().map(|p| p.id.clone()).collect();
                shared
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .project_ids = ids;
            }
            let changed = {
                let mut guard = shared.lock().unwrap_or_else(PoisonError::into_inner);
                guard.busy.remove(&want);
                guard.seen.insert(want.clone(), result.clone()) != Some(result.clone())
            };
            if changed || !polled {
                deliver(Message { want, result });
            }
        });
    };

    loop {
        let command = match due {
            Some(at) => commands.recv_timeout(at.saturating_duration_since(Instant::now())),
            None => commands.recv().map_err(|_| RecvTimeoutError::Disconnected),
        };
        match command {
            Ok(Command::Fetch(want)) => read(want, false),
            Ok(Command::RefreshAll(ids)) => {
                if !ids.is_empty() {
                    shared
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .project_ids = ids.clone();
                }
                read(Want::Projects, false);
                read(Want::Sessions, false);
                read(Want::UiState, false);
                for id in ids {
                    read(Want::Workspaces(id), false);
                }
            }
            Ok(Command::Watch(every)) => {
                interval = Some(every);
                due = Some(Instant::now() + every);
            }
            Err(RecvTimeoutError::Disconnected) => return,
            Err(RecvTimeoutError::Timeout) => {
                if let Some(every) = interval {
                    due = Some(Instant::now() + every);
                    let ids = shared
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .project_ids
                        .clone();
                    read(Want::Projects, true);
                    read(Want::Sessions, true);
                    read(Want::UiState, true);
                    for id in ids {
                        read(Want::Workspaces(id), true);
                    }
                }
            }
        }
    }
}
