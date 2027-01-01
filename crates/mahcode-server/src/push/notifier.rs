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
use super::notice_rules::{Ask, Prompt, ask_kind, outcome, top_session, turn_kind};
use crate::AppState;
use crate::bot_compactor::is_compacting;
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
    /// One push per session in this window; a further prompt waits it out.
    pub burst: Duration,
    /// How long a turn end waits for the compaction that followed it.
    pub compaction: Duration,
}

impl Default for Timing {
    fn default() -> Self {
        Self {
            grace: Duration::from_secs(3),
            burst: Duration::from_secs(10),
            compaction: Duration::from_secs(10 * 60),
        }
    }
}

/// A turn end that is waiting.
#[derive(Clone, Copy)]
struct TurnEnd {
    /// The session's `status_changed_at`: which turn this is.
    at: DateTime<Utc>,
    /// `None` when compaction had begun before it could be read.
    kind: Option<PushKind>,
    observed: Instant,
    due: Instant,
}

/// The prompts waiting for one session to open.
struct Asks {
    list: Vec<Ask>,
    due: Instant,
}

enum Observed {
    TurnEnd(SessionId),
    Prompt(SessionId, Prompt),
}

#[derive(Default)]
struct Notifier {
    turns: HashMap<SessionId, TurnEnd>,
    asks: HashMap<SessionId, Asks>,
    /// Turns already dealt with: compaction announces them a second time.
    handled: HashMap<SessionId, DateTime<Utc>>,
    /// When a session got its last push, and whether that one needed the person.
    recent: HashMap<SessionId, (Instant, bool)>,
}

impl Notifier {
    fn next_due(&self) -> Option<Instant> {
        let turns = self.turns.values().map(|turn| turn.due);
        turns.chain(self.asks.values().map(|asks| asks.due)).min()
    }

    fn observe(&mut self, state: &AppState, event: Observed, timing: Timing) {
        // Without a device there is nothing to find out about a session.
        if !state.db.has_push_devices().unwrap_or(false) {
            return;
        }
        match event {
            Observed::TurnEnd(id) => self.turn_ended(state, id, timing),
            Observed::Prompt(origin, prompt) => self.asked(state, origin, prompt, timing),
        }
    }

    fn turn_ended(&mut self, state: &AppState, id: SessionId, timing: Timing) {
        let Ok(Some(record)) = state.db.get_session(&id) else {
            return;
        };
        let Some(at) = record.status_changed_at else {
            return;
        };
        self.handled.retain(|_, at| Utc::now() - *at <= FRESH);
        if Utc::now() - at > FRESH || self.handled.get(&id) == Some(&at) {
            return;
        }
        let kind = if is_compacting(&id) {
            None
        } else if let Some(kind) = outcome(&record) {
            Some(kind)
        } else {
            self.turns.remove(&id);
            self.handled.insert(id, at);
            return;
        };
        let now = Instant::now();
        let entry = TurnEnd {
            at,
            kind,
            observed: now,
            due: now + timing.grace,
        };
        self.turns
            .entry(id)
            .and_modify(|old| {
                if old.at != at {
                    // The first of a burst sets the time.
                    *old = TurnEnd {
                        due: old.due,
                        ..entry
                    };
                }
            })
            .or_insert(entry);
    }

    fn asked(&mut self, state: &AppState, origin: SessionId, prompt: Prompt, timing: Timing) {
        let target = top_session(state, origin);
        self.turns.remove(&target);
        let asks = self.asks.entry(target).or_insert_with(|| Asks {
            list: Vec::new(),
            due: Instant::now() + timing.grace,
        });
        asks.list
            .retain(|ask| (ask.origin, ask.prompt) != (origin, prompt));
        asks.list.push(Ask {
            origin,
            prompt,
            observed: Utc::now(),
        });
    }

    /// The pushes that are due now.
    fn take_due(&mut self, state: &AppState, timing: Timing) -> Vec<(PushKind, SessionId)> {
        let now = Instant::now();
        let mut out = Vec::new();
        self.recent
            .retain(|_, (at, _)| now.duration_since(*at) < timing.burst);
        // Prompts first, so a finished turn never takes their place.
        let due: Vec<SessionId> = self
            .asks
            .iter()
            .filter(|(_, asks)| asks.due <= now)
            .map(|(id, _)| *id)
            .collect();
        for id in due {
            if let Some((sent, true)) = self.recent.get(&id) {
                // Not lost: looked at again when the burst is over.
                if let Some(asks) = self.asks.get_mut(&id) {
                    asks.due = *sent + timing.burst;
                }
                continue;
            }
            let Some(asks) = self.asks.remove(&id) else {
                continue;
            };
            let kind = asks
                .list
                .iter()
                .rev()
                .find_map(|ask| ask_kind(state, id, ask));
            if let Some(kind) = kind {
                self.recent.insert(id, (now, true));
                out.push((kind, id));
            }
        }
        let due: Vec<SessionId> = self
            .turns
            .iter()
            .filter(|(_, turn)| turn.due <= now)
            .map(|(id, _)| *id)
            .collect();
        for id in due {
            let Some(turn) = self.turns.remove(&id) else {
                continue;
            };
            if is_compacting(&id) {
                if now.duration_since(turn.observed) < timing.compaction {
                    let due = now + timing.grace;
                    self.turns.insert(id, TurnEnd { due, ..turn });
                } else {
                    self.handled.insert(id, turn.at);
                }
                continue;
            }
            self.handled.insert(id, turn.at);
            if self.recent.contains_key(&id) {
                continue;
            }
            if let Some(kind) = turn_kind(state, id, turn.kind) {
                self.recent.insert(id, (now, false));
                out.push((kind, id));
            }
        }
        out
    }
}

pub(crate) fn spawn_push_notifier(state: AppState) -> JoinHandle<()> {
    spawn_with(state, Timing::default())
}

pub(crate) fn spawn_with(state: AppState, timing: Timing) -> JoinHandle<()> {
    let events = state.event_bus.subscribe();
    let permissions = state.permission_service.subscribe();
    tokio::spawn(run(state, events, permissions, timing))
}

async fn run(
    state: AppState,
    mut events: broadcast::Receiver<SystemEvent>,
    mut permissions: broadcast::Receiver<PermissionPrompt>,
    timing: Timing,
) {
    let (jobs, queue) = mpsc::channel(MAX_WAITING);
    tokio::spawn(send_queued(state.clone(), queue));
    let mut notifier = Notifier::default();
    let mut permissions_open = true;

    loop {
        let next_due = notifier.next_due();
        let observed = tokio::select! {
            event = events.recv() => match event {
                Ok(SystemEvent::SessionStatusChanged { session_id, status })
                    if status != SessionStatus::Running =>
                {
                    Some(Observed::TurnEnd(session_id))
                }
                Ok(SystemEvent::QuestionRequested { session_id, .. }) => {
                    Some(Observed::Prompt(session_id, Prompt::Question))
                }
                Ok(_) => None,
                Err(RecvError::Lagged(skipped)) => {
                    tracing::debug!(skipped, "push: event subscriber lagged");
                    None
                }
                Err(RecvError::Closed) => break,
            },
            prompt = permissions.recv(), if permissions_open => match prompt {
                Ok(prompt) => Some(Observed::Prompt(prompt.session_id, Prompt::Permission)),
                Err(RecvError::Lagged(_)) => None,
                Err(RecvError::Closed) => {
                    permissions_open = false;
                    None
                }
            },
            () = tokio::time::sleep_until(next_due.unwrap_or_else(Instant::now)),
                if next_due.is_some() => None,
        };
        if let Some(event) = observed {
            notifier.observe(&state, event, timing);
        }
        for job in notifier.take_due(&state, timing) {
            if jobs.try_send(job).is_err() {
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
    if let Err((_, reason)) =
        super::delivery::deliver(state, kind, Some(session_id), &devices).await
    {
        tracing::debug!(reason, "push: not sent");
    }
}
