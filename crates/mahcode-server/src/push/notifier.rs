//! Turns daemon events into pushes.
//!
//! An event is not sent at once: it waits a few seconds and is then checked
//! against the live state. A client that shows the session marks it read in
//! that time, a prompt gets answered, a queued message starts the next turn.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use chrono::{DateTime, Utc};
use mahcode_core::{SessionId, SessionStatus, SystemEvent};
use tokio::sync::broadcast::error::RecvError;
use tokio::sync::{Semaphore, broadcast, mpsc};
use tokio::task::JoinHandle;
use tokio::time::Instant;

use super::db::DeviceKind;
use crate::AppState;
use crate::permissions::PermissionPrompt;
use crate::push_types::PushKind;

/// Sends running at once.
const MAX_SENDS: usize = 4;
/// Pushes waiting for a free send; more are dropped.
const MAX_WAITING: usize = 64;
/// A turn end older than this when it was announced is an old one again
/// (compaction restores the status without changing its time).
const FRESH: chrono::Duration = chrono::Duration::seconds(10);

#[derive(Clone, Copy)]
pub(crate) struct Timing {
    /// How long an event waits before it is checked and sent.
    pub grace: Duration,
    /// One push per session in this window, unless a question follows.
    pub burst: Duration,
}

impl Default for Timing {
    fn default() -> Self {
        Self {
            grace: Duration::from_secs(3),
            burst: Duration::from_secs(10),
        }
    }
}

#[derive(Clone, Copy)]
enum Cause {
    TurnEnd,
    Question,
    Permission,
}

#[derive(Clone, Copy)]
struct Waiting {
    /// The session the event happened in.
    origin: SessionId,
    cause: Cause,
    observed: DateTime<Utc>,
    due: Instant,
}

/// `(session to open, needs the person)`: a finished turn and a question of
/// one session wait separately.
type Key = (SessionId, bool);

pub(crate) fn spawn_push_notifier(state: AppState) -> JoinHandle<()> {
    spawn_with(state, Timing::default())
}

pub(crate) fn spawn_with(state: AppState, timing: Timing) -> JoinHandle<()> {
    let events = state.event_bus.subscribe();
    let permissions = state.permission_service.subscribe();
    tokio::spawn(run(state, events, permissions, timing))
}

/// The session the person has to open: the top of the subagent chain.
fn top_session(state: &AppState, id: SessionId) -> SessionId {
    let mut top = id;
    for _ in 0..16 {
        match state.db.get_session(&top) {
            Ok(Some(record)) => match record.parent_session_id {
                Some(parent) => top = parent,
                None => break,
            },
            _ => break,
        }
    }
    top
}

fn turn_kind(state: &AppState, id: SessionId, waiting: &Waiting) -> Option<PushKind> {
    let record = state.db.get_session(&id).ok().flatten()?;
    let other_than_chat = record.parent_session_id.is_some()
        || record.owner_session_id.is_some()
        || record.hidden
        || record.archived_at.is_some();
    // `unread` is false while running and once somebody has read it.
    let stale = record
        .status_changed_at
        .is_none_or(|at| waiting.observed - at > FRESH);
    if other_than_chat || !record.unread || stale {
        return None;
    }
    if crate::session_attention::session_attention_for(state, id).is_some() {
        return None;
    }
    match (record.status, record.last_outcome.as_deref()) {
        (_, Some("cancelled" | "input_required")) => None,
        (SessionStatus::Faulted, _) => Some(PushKind::TurnFailed),
        (SessionStatus::Completed, _) | (SessionStatus::Idle, Some("completed")) => {
            Some(PushKind::TurnFinished)
        }
        (SessionStatus::Idle, Some(_)) => Some(PushKind::TurnFailed),
        _ => None,
    }
}

fn attention_kind(state: &AppState, id: SessionId, waiting: &Waiting) -> Option<PushKind> {
    let kind = match waiting.cause {
        Cause::Permission => (!state
            .permission_service
            .pending_for_session(waiting.origin)
            .is_empty())
        .then_some(PushKind::Permission)?,
        Cause::Question => matches!(state.db.pending_question_call(&waiting.origin), Ok(Some(_)))
            .then_some(PushKind::NeedsInput)?,
        Cause::TurnEnd => return None,
    };
    let record = state.db.get_session(&id).ok().flatten()?;
    let read_since = record
        .last_read_at
        .is_some_and(|read| read >= waiting.observed);
    (!read_since).then_some(kind)
}

async fn run(
    state: AppState,
    mut events: broadcast::Receiver<SystemEvent>,
    mut permissions: broadcast::Receiver<PermissionPrompt>,
    timing: Timing,
) {
    let (jobs, queue) = mpsc::channel(MAX_WAITING);
    tokio::spawn(send_queued(state.clone(), queue));
    let mut waiting: HashMap<Key, Waiting> = HashMap::new();
    // When a session got its last push, and whether that one needed the person.
    let mut recent: HashMap<SessionId, (Instant, bool)> = HashMap::new();
    let mut permissions_open = true;

    loop {
        let next_due = waiting.values().map(|w| w.due).min();
        let observed = tokio::select! {
            event = events.recv() => match event {
                Ok(SystemEvent::SessionStatusChanged { session_id, status })
                    if status != SessionStatus::Running =>
                {
                    Some((session_id, Cause::TurnEnd))
                }
                Ok(SystemEvent::QuestionRequested { session_id, .. }) => {
                    Some((session_id, Cause::Question))
                }
                Ok(_) => None,
                Err(RecvError::Lagged(skipped)) => {
                    tracing::debug!(skipped, "push: event subscriber lagged");
                    None
                }
                Err(RecvError::Closed) => break,
            },
            prompt = permissions.recv(), if permissions_open => match prompt {
                Ok(prompt) => Some((prompt.session_id, Cause::Permission)),
                Err(RecvError::Lagged(_)) => None,
                Err(RecvError::Closed) => {
                    permissions_open = false;
                    None
                }
            },
            () = tokio::time::sleep_until(next_due.unwrap_or_else(Instant::now)),
                if next_due.is_some() => None,
        };

        let now = Instant::now();
        if let Some((origin, cause)) = observed {
            let attention = !matches!(cause, Cause::TurnEnd);
            let target = if attention {
                top_session(&state, origin)
            } else {
                origin
            };
            if attention {
                waiting.remove(&(target, false));
            }
            let entry = Waiting {
                origin,
                cause,
                observed: Utc::now(),
                due: now + timing.grace,
            };
            waiting
                .entry((target, attention))
                .and_modify(|old| {
                    // The first of a burst sets the time.
                    *old = Waiting {
                        due: old.due,
                        ..entry
                    };
                })
                .or_insert(entry);
        }

        let mut due: Vec<Key> = waiting
            .iter()
            .filter(|(_, w)| w.due <= now)
            .map(|(key, _)| *key)
            .collect();
        // Questions first, so a finished turn never takes their place.
        due.sort_by_key(|(_, attention)| !attention);
        for key @ (session_id, attention) in due {
            let Some(entry) = waiting.remove(&key) else {
                continue;
            };
            recent.retain(|_, (at, _)| now.duration_since(*at) < timing.burst);
            if recent
                .get(&session_id)
                .is_some_and(|(_, needed)| *needed || !attention)
            {
                continue;
            }
            let kind = if attention {
                attention_kind(&state, session_id, &entry)
            } else {
                turn_kind(&state, session_id, &entry)
            };
            let Some(kind) = kind else { continue };
            recent.insert(session_id, (now, attention));
            if jobs.try_send((kind, session_id)).is_err() {
                tracing::debug!("push: too many pushes are waiting, one dropped");
            }
        }
    }
}

/// Sending happens away from the event loop: a slow relay must not stall it.
async fn send_queued(state: AppState, mut queue: mpsc::Receiver<(PushKind, SessionId)>) {
    let sends = Arc::new(Semaphore::new(MAX_SENDS));
    while let Some((kind, session_id)) = queue.recv().await {
        let Ok(permit) = sends.clone().acquire_owned().await else {
            break;
        };
        let state = state.clone();
        tokio::spawn(async move {
            send(&state, kind, session_id).await;
            drop(permit);
        });
    }
}

async fn send(state: &AppState, kind: PushKind, session_id: SessionId) {
    let mut devices = match state.db.push_devices() {
        Ok(devices) => devices,
        Err(error) => {
            tracing::warn!(%error, "push: cannot list devices");
            return;
        }
    };
    devices.retain(|device| device.kinds.contains(&DeviceKind::of(kind)));
    if devices.is_empty() {
        return;
    }
    if let Err((_, reason)) = super::delivery::deliver(state, kind, session_id, &devices).await {
        tracing::debug!(reason, "push: not sent");
    }
}
