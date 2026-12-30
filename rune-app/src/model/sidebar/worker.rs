//! Reads sidebar data off the UI thread. Live events ask for single reads; a slow poll covers
//! what no event reports. At most [`MAX_READS`] run at once, a read already waiting is not queued
//! twice, and an unchanged polled answer delivers nothing.

use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};

use super::api::{self, Data, Want};
use crate::model::source::Source;

/// Reads under way at once.
pub const MAX_READS: usize = 3;
/// How often everything is read again in case no event told of a change.
pub const POLL: Duration = Duration::from_secs(60);
/// A failed read is tried again after this long.
const RETRY: Duration = Duration::from_secs(5);
/// A burst of events reads the same thing at most this often.
const GAP: Duration = Duration::from_millis(750);

#[derive(Debug)]
pub enum Command {
    /// Read one thing, and deliver the answer even if it is the one delivered last.
    Fetch(Want),
    /// Read projects, sessions, UI state and every known project's workspaces.
    RefreshAll,
    /// A read's thread finished. Only the worker sends this.
    Done(Want, Result<Data, String>),
    /// Stop the worker loop immediately.
    Stop,
}

#[derive(Debug)]
pub struct Message {
    pub want: Want,
    pub started: Instant,
    pub result: Result<Data, String>,
}

#[derive(Default)]
struct Queue {
    /// Waiting, oldest first; `true` delivers even an unchanged answer.
    waiting: Vec<(Want, bool)>,
    running: HashMap<Want, bool>,
    started: HashMap<Want, Instant>,
    retry: HashMap<Want, Instant>,
    seen: HashMap<Want, Result<Data, String>>,
    projects: Vec<String>,
    /// Query for the workspaces reads, from the sidebar preferences.
    query: &'static str,
}

impl Queue {
    fn want(&mut self, want: Want, asked: bool) {
        match self.waiting.iter_mut().find(|(w, _)| *w == want) {
            Some(entry) => entry.1 |= asked,
            None => self.waiting.push((want, asked)),
        }
    }

    fn all(&mut self, asked: bool) {
        for want in [Want::UiState, Want::Projects, Want::Sessions] {
            self.want(want, asked);
        }
        self.workspaces(asked);
    }

    fn workspaces(&mut self, asked: bool) {
        for id in self.projects.clone() {
            self.want(Want::Workspaces(id), asked);
        }
    }

    /// Takes the next read that may start now.
    fn next(&mut self, now: Instant) -> Option<(Want, bool)> {
        if self.running.len() >= MAX_READS {
            return None;
        }
        let at = self.waiting.iter().position(|(want, _)| {
            !self.running.contains_key(want)
                && self.started.get(want).is_none_or(|t| now >= *t + GAP)
        })?;
        let (want, asked) = self.waiting.remove(at);
        self.running.insert(want.clone(), asked);
        self.started.insert(want.clone(), now);
        self.retry.remove(&want);
        Some((want, asked))
    }

    /// Takes in an answer; the message to deliver, if there is news in it.
    fn done(&mut self, want: Want, result: Result<Data, String>, now: Instant) -> Option<Message> {
        let asked = self.running.remove(&want).unwrap_or(false);
        match &result {
            Ok(Data::Projects(list)) => {
                let ids: Vec<String> = list.iter().map(|p| p.id.clone()).collect();
                let known: HashSet<&String> = self.projects.iter().collect();
                let new: Vec<String> = ids.iter().filter(|i| !known.contains(i)).cloned().collect();
                self.projects = ids;
                // A project's workspaces are read as soon as it is known.
                for id in new {
                    self.want(Want::Workspaces(id), true);
                }
            }
            Ok(Data::UiState(ui)) => {
                let prefs = &ui.prefs.sidebar;
                let query = match (prefs.show_external_worktrees, prefs.show_archived) {
                    (true, true) => "?include_external=true&include_archived=true",
                    (true, false) => "?include_external=true",
                    (false, true) => "?include_archived=true",
                    (false, false) => "",
                };
                if query != self.query {
                    self.query = query;
                    self.workspaces(true);
                }
            }
            Ok(_) => {}
            Err(_) => {
                self.retry.insert(want.clone(), now + RETRY);
            }
        }
        let changed = self.seen.get(&want) != Some(&result);
        self.seen.insert(want.clone(), result.clone());
        let started = self.started.get(&want).copied().unwrap_or(now);
        (changed || asked).then_some(Message {
            want,
            result,
            started,
        })
    }

    /// When something has to happen without a command.
    fn wake(&self, poll: Instant) -> Instant {
        let free = self.running.len() < MAX_READS;
        self.waiting
            .iter()
            .filter(|(want, _)| free && !self.running.contains_key(want))
            .filter_map(|(want, _)| self.started.get(want).map(|t| *t + GAP))
            .chain(self.retry.values().copied())
            .fold(poll, Instant::min)
    }
}

/// Reads everything on this thread: for fixtures and tests.
pub fn fetch_all_sync(source: &Source, mut deliver: impl FnMut(Want, Result<Data, String>)) {
    let projects = api::fetch(source, &Want::Projects);
    let ids: Vec<String> = match &projects {
        Ok(Data::Projects(list)) => list.iter().map(|p| p.id.clone()).collect(),
        _ => Vec::new(),
    };
    deliver(Want::UiState, api::fetch(source, &Want::UiState));
    deliver(Want::Projects, projects);
    deliver(Want::Sessions, api::fetch(source, &Want::Sessions));
    for id in ids {
        let want = Want::Workspaces(id);
        let result = api::fetch(source, &want);
        deliver(want, result);
    }
}

/// Serves `commands` for as long as the process runs. `me` is the sender of `commands`, which
/// the read threads answer on.
pub fn run(
    source: Source,
    commands: Receiver<Command>,
    me: Sender<Command>,
    poll: Duration,
    deliver: impl Fn(Message),
) {
    let mut queue = Queue::default();
    let mut due = Instant::now() + poll;
    loop {
        while let Some((want, _)) = queue.next(Instant::now()) {
            let (source, me, query) = (source.clone(), me.clone(), queue.query);
            std::thread::spawn(move || {
                let result = api::fetch_with(&source, &want, query);
                let _ = me.send(Command::Done(want, result));
            });
        }
        let wake = queue.wake(due);
        match commands.recv_timeout(wake.saturating_duration_since(Instant::now())) {
            Ok(Command::Fetch(want)) => queue.want(want, true),
            Ok(Command::RefreshAll) => queue.all(true),
            Ok(Command::Done(want, result)) => {
                if let Some(message) = queue.done(want, result, Instant::now()) {
                    deliver(message);
                }
            }
            Ok(Command::Stop) => return,
            Err(RecvTimeoutError::Disconnected) => return,
            Err(RecvTimeoutError::Timeout) => {}
        }
        let now = Instant::now();
        if now >= due {
            due = now + poll;
            queue.all(false);
        }
        let failed: Vec<Want> = queue
            .retry
            .iter()
            .filter(|(_, at)| now >= **at)
            .map(|(want, _)| want.clone())
            .collect();
        for want in failed {
            queue.retry.remove(&want);
            queue.want(want, false);
        }
    }
}

#[cfg(test)]
#[path = "worker_tests.rs"]
mod tests;
