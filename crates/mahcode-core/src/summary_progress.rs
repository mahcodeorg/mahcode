//! What a progress card needs when a client opens a session in the middle of a
//! compaction, handoff or migration.
//!
//! [`EventBus::publish`](crate::event::EventBus::publish) feeds every event
//! through here, so the state matches what live clients were told. It is kept
//! in memory only and holds counts and timestamps, never the summary text.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Instant;

use serde::{Deserialize, Serialize};

use crate::event::{ModelRetry, SystemEvent};
use crate::model::{SessionId, SessionStatus};

/// The running operations of one session, as sent with `GET /api/sessions/{id}`.
/// Times are elapsed rather than absolute, so client and server clocks may differ.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SummaryProgressSnapshot {
    /// Milliseconds since the running compaction started.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compaction_ms: Option<u64>,
    /// Milliseconds since the running handoff started.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub handoff_ms: Option<u64>,
    /// Milliseconds since the running engine migration started.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub migration_ms: Option<u64>,
    /// Words of the summary written so far.
    pub words: usize,
    /// Summary text has started to arrive.
    pub writing: bool,
    /// The model's reasoning has started to arrive.
    pub thinking: bool,
    /// The request is waiting for a free slot.
    pub queued: bool,
    /// Set while a failed request waits to be repeated.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retry: Option<ModelRetry>,
}

#[derive(Clone, Debug, Default)]
struct Output {
    words: usize,
    in_word: bool,
    writing: bool,
    thinking: bool,
    queued: bool,
    retry: Option<ModelRetry>,
}

impl Output {
    fn count(&mut self, delta: &str) {
        for c in delta.chars() {
            let part_of_word = !c.is_whitespace();
            if part_of_word && !self.in_word {
                self.words += 1;
            }
            self.in_word = part_of_word;
        }
    }
}

#[derive(Debug, Default)]
struct Entry {
    compaction: Option<Instant>,
    handoff: Option<Instant>,
    migration: Option<Instant>,
    output: Output,
}

impl Entry {
    fn is_idle(&self) -> bool {
        self.compaction.is_none() && self.handoff.is_none() && self.migration.is_none()
    }
}

/// Shared by all clones of one event bus.
#[derive(Clone, Debug, Default)]
pub(crate) struct SummaryProgressTracker {
    sessions: Arc<Mutex<HashMap<SessionId, Entry>>>,
}

impl SummaryProgressTracker {
    fn lock(&self) -> MutexGuard<'_, HashMap<SessionId, Entry>> {
        self.sessions.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn snapshot(&self, session_id: &SessionId) -> Option<SummaryProgressSnapshot> {
        let sessions = self.lock();
        let entry = sessions.get(session_id)?;
        let elapsed = |start: Option<Instant>| start.map(|at| at.elapsed().as_millis() as u64);
        Some(SummaryProgressSnapshot {
            compaction_ms: elapsed(entry.compaction),
            handoff_ms: elapsed(entry.handoff),
            migration_ms: elapsed(entry.migration),
            words: entry.output.words,
            writing: entry.output.writing,
            thinking: entry.output.thinking,
            queued: entry.output.queued,
            retry: entry.output.retry.clone(),
        })
    }

    /// Record what `event` says, and stamp progress events with the word count.
    pub(crate) fn observe(&self, event: &mut SystemEvent) {
        match event {
            SystemEvent::CompactionStarted { session_id } => {
                self.start(*session_id, |e| &mut e.compaction);
            }
            SystemEvent::SessionHandoffStarted { session_id, .. } => {
                self.start(*session_id, |e| &mut e.handoff);
            }
            SystemEvent::SessionMigrationStarted { session_id, .. } => {
                self.start(*session_id, |e| &mut e.migration);
            }
            SystemEvent::CompactionCompleted { session_id, .. }
            | SystemEvent::TurnCompleted { session_id, .. } => self.end_compaction(session_id),
            SystemEvent::SessionStatusChanged { session_id, status }
                if *status != SessionStatus::Running =>
            {
                self.end_compaction(session_id);
            }
            SystemEvent::SessionHandoffFinished { session_id, .. } => {
                self.end(session_id, |e| e.handoff = None);
            }
            SystemEvent::SessionMigrationFinished { session_id, .. } => {
                self.end(session_id, |e| e.migration = None);
            }
            SystemEvent::SessionDeleted { session_id, .. } => {
                self.lock().remove(session_id);
            }
            SystemEvent::SessionSummaryProgress {
                session_id,
                delta,
                thinking,
                words,
            } => self.update(session_id, |output| {
                output.queued = false;
                output.retry = None;
                if *thinking {
                    output.thinking = true;
                } else {
                    output.writing = true;
                    output.count(delta);
                }
                *words = output.words;
            }),
            SystemEvent::UtilityQueued {
                session_id,
                waiting,
            } => self.update(session_id, |output| output.queued = *waiting),
            SystemEvent::UtilityRetry {
                session_id,
                attempt,
                max_retries,
                retry_in_seconds,
                error,
                discard_preview,
            } => self.update(session_id, |output| {
                if *discard_preview {
                    *output = Output::default();
                }
                output.retry = Some(ModelRetry {
                    attempt: *attempt,
                    max_retries: *max_retries,
                    retry_in_seconds: *retry_in_seconds,
                    error: error.clone(),
                });
            }),
            _ => {}
        }
    }

    fn start(&self, session_id: SessionId, slot: fn(&mut Entry) -> &mut Option<Instant>) {
        let mut sessions = self.lock();
        let entry = sessions.entry(session_id).or_default();
        entry.output = Output::default();
        *slot(entry) = Some(Instant::now());
    }

    pub(crate) fn end_compaction(&self, session_id: &SessionId) {
        self.end(session_id, |e| e.compaction = None);
    }

    fn end(&self, session_id: &SessionId, clear: impl FnOnce(&mut Entry)) {
        let mut sessions = self.lock();
        if let Some(entry) = sessions.get_mut(session_id) {
            clear(entry);
            if entry.is_idle() {
                sessions.remove(session_id);
            }
        }
    }

    fn update(&self, session_id: &SessionId, change: impl FnOnce(&mut Output)) {
        if let Some(entry) = self.lock().get_mut(session_id) {
            change(&mut entry.output);
        }
    }
}

/// Ends the compaction record of a session when dropped, so a compaction that
/// fails or is cancelled without a completion event leaves nothing behind.
#[derive(Debug)]
pub struct CompactionProgressScope {
    tracker: SummaryProgressTracker,
    session_id: SessionId,
}

impl CompactionProgressScope {
    pub(crate) fn new(tracker: SummaryProgressTracker, session_id: SessionId) -> Self {
        Self {
            tracker,
            session_id,
        }
    }
}

impl Drop for CompactionProgressScope {
    fn drop(&mut self) {
        self.tracker.end_compaction(&self.session_id);
    }
}

#[cfg(test)]
#[path = "summary_progress_tests.rs"]
mod summary_progress_tests;
