//! Live session-combine lock registry, cancellation tokens, and WS event helpers.
//!
//! Source sessions stay locked while their combine job is `summarizing`,
//! `synthesizing`, `saving_memory`, `committing`, `cleaning_up`, `paused`, or
//! `failed` — until the job either finishes (`done`) or is explicitly cancelled
//! so a crashed or paused job never allows accidental mutation mid-combine.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock, RwLock};

use mahcode_core::{SessionId, SystemEvent};
use serde::{Deserialize, Serialize};
use tokio::sync::Notify;

use crate::AppState;

/// Lightweight cooperative cancellation token backed by `AtomicBool` + `Notify`.
#[derive(Clone, Debug, Default)]
pub struct CancelToken {
    cancelled: Arc<AtomicBool>,
    notify: Arc<Notify>,
}

impl CancelToken {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn cancel(&self) {
        if !self.cancelled.swap(true, Ordering::SeqCst) {
            self.notify.notify_waiters();
        }
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::SeqCst)
    }

    pub async fn cancelled(&self) {
        let notified = self.notify.notified();
        if self.is_cancelled() {
            return;
        }
        notified.await;
    }
}

/// Process-wide registry mapping locked source session ids to their combine state.
static ACTIVE_COMBINES: LazyLock<RwLock<HashMap<SessionId, ActiveCombine>>> =
    LazyLock::new(|| RwLock::new(HashMap::new()));

/// Process-wide registry mapping active combine job ids to their cancellation token.
static COMBINE_CANCELS: LazyLock<RwLock<HashMap<String, CancelToken>>> =
    LazyLock::new(|| RwLock::new(HashMap::new()));

/// Live combine snapshot projected onto `GET /api/sessions/{id}`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActiveCombine {
    pub job_id: String,
    pub stage: String,
    pub completed: usize,
    pub total: usize,
    pub status: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// Read the active combine lock snapshot for `session_id`, if locked.
pub fn active_combine(session_id: &SessionId) -> Option<ActiveCombine> {
    ACTIVE_COMBINES
        .read()
        .ok()
        .and_then(|map| map.get(session_id).cloned())
}

/// Every session currently locked by `job_id`.
pub(crate) fn sessions_of_job(job_id: &str) -> Vec<SessionId> {
    ACTIVE_COMBINES
        .read()
        .map(|map| {
            map.iter()
                .filter(|(_, info)| info.job_id == job_id)
                .map(|(id, _)| *id)
                .collect()
        })
        .unwrap_or_default()
}

/// Lock all `session_ids` with `info`.
pub fn register_combine_locks(session_ids: &[SessionId], info: ActiveCombine) {
    if let Ok(mut map) = ACTIVE_COMBINES.write() {
        for &session_id in session_ids {
            map.insert(session_id, info.clone());
        }
    }
}

/// Update the snapshot stored for all `session_ids` belonging to the job.
pub fn update_combine_locks(session_ids: &[SessionId], info: ActiveCombine) {
    register_combine_locks(session_ids, info);
}

/// Unlock the given `session_ids`.
pub fn release_combine_locks(session_ids: &[SessionId]) {
    if let Ok(mut map) = ACTIVE_COMBINES.write() {
        for session_id in session_ids {
            map.remove(session_id);
        }
    }
}

/// Unlock every session currently locked by `job_id`, returning the unlocked ids.
pub fn release_combine_locks_for_job(job_id: &str) -> Vec<SessionId> {
    let mut unlocked = Vec::new();
    if let Ok(mut map) = ACTIVE_COMBINES.write() {
        map.retain(|sid, info| {
            if info.job_id == job_id {
                unlocked.push(*sid);
                false
            } else {
                true
            }
        });
    }
    unlocked
}

/// Register a fresh cancellation token for `job_id`, cancelling any previous one.
pub fn register_cancel_token(job_id: &str) -> CancelToken {
    let token = CancelToken::new();
    if let Ok(mut map) = COMBINE_CANCELS.write()
        && let Some(prev) = map.insert(job_id.to_string(), token.clone())
    {
        prev.cancel();
    }
    token
}

/// Cancel and remove the running token for `job_id`, if one is registered.
pub fn cancel_and_remove_token(job_id: &str) -> bool {
    if let Ok(mut map) = COMBINE_CANCELS.write()
        && let Some(token) = map.remove(job_id)
    {
        token.cancel();
        return true;
    }
    false
}

/// Remove the cancellation token for `job_id` once its runner task exits.
pub fn clear_cancel_token(job_id: &str, token: &CancelToken) {
    if let Ok(mut map) = COMBINE_CANCELS.write()
        && let Some(current) = map.get(job_id)
        && current.is_cancelled() == token.is_cancelled()
    {
        map.remove(job_id);
    }
}

/// Broadcast a [`SystemEvent::SessionCombineUpdated`] event on the server event bus.
#[allow(clippy::too_many_arguments)]
pub fn emit_combine_updated(
    state: &AppState,
    job_id: &str,
    project_id: &str,
    status: &str,
    completed: usize,
    total: usize,
    session_ids: &[SessionId],
    target_session_id: Option<SessionId>,
    error: Option<String>,
) {
    let _ = state.event_bus.publish(SystemEvent::SessionCombineUpdated {
        job_id: job_id.to_string(),
        project_id: project_id.to_string(),
        status: status.to_string(),
        completed,
        total,
        session_ids: session_ids.to_vec(),
        target_session_id,
        error,
    });
}

/// Broadcast a [`SystemEvent::SessionCombineRemoved`] event on the server event bus.
pub fn emit_combine_removed(state: &AppState, job_id: &str, session_ids: &[SessionId]) {
    let _ = state.event_bus.publish(SystemEvent::SessionCombineRemoved {
        job_id: job_id.to_string(),
        session_ids: session_ids.to_vec(),
    });
}

#[cfg(test)]
#[path = "combine_state_tests.rs"]
mod combine_state_tests;
