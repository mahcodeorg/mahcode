//! Live session-handoff state and RAII lifecycle guard.
//!
//! Tracks sessions currently handing their context over to a fresh session so:
//! - WebSocket clients receive [`SystemEvent::SessionHandoffStarted`] and
//!   [`SystemEvent::SessionHandoffFinished`].
//! - Reconnecting clients querying `GET /api/sessions/{id}` observe the live
//!   handoff in `handoff`.
//! - Every exit path (success, failure, cancellation, panic) clears the state
//!   and emits `SessionHandoffFinished` via [`HandoffGuard`]'s `Drop`.
//!
//! The registry is process-wide and keyed by session id: a session id is a
//! UUID, so entries never collide between servers running in one process.

use std::collections::HashMap;
use std::sync::{LazyLock, RwLock};

use mahcode_core::{SessionId, SystemEvent};
use serde::{Deserialize, Serialize};

use crate::AppState;

/// Registry of the handoffs currently in flight.
static ACTIVE_HANDOFFS: LazyLock<RwLock<HashMap<SessionId, ActiveHandoff>>> =
    LazyLock::new(|| RwLock::new(HashMap::new()));

/// Descriptive payload for an in-progress session handoff.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActiveHandoff {
    /// Model that writes the handoff summary.
    pub model: String,
    /// Whether the current session is replaced instead of a new one created.
    pub override_current: bool,
}

/// Read the active handoff snapshot for `session_id`, if one is in flight.
pub fn active_handoff(session_id: &SessionId) -> Option<ActiveHandoff> {
    ACTIVE_HANDOFFS
        .read()
        .ok()
        .and_then(|map| map.get(session_id).cloned())
}

/// RAII guard for a single session's in-flight handoff.
///
/// Dropping the guard without calling [`HandoffGuard::finish`] (e.g. on
/// cancellation, early error return, or task panic) still clears the
/// registry and publishes `SessionHandoffFinished`.
pub(crate) struct HandoffGuard {
    state: AppState,
    session_id: SessionId,
    finished: bool,
}

impl HandoffGuard {
    /// Record `info` in the registry and publish
    /// [`SystemEvent::SessionHandoffStarted`].
    pub(crate) fn start(state: AppState, session_id: SessionId, info: ActiveHandoff) -> Self {
        if let Ok(mut map) = ACTIVE_HANDOFFS.write() {
            map.insert(session_id, info.clone());
        }
        let _ = state.event_bus.publish(SystemEvent::SessionHandoffStarted {
            session_id,
            model: info.model,
            override_current: info.override_current,
        });
        Self {
            state,
            session_id,
            finished: false,
        }
    }

    /// Mark the handoff complete and publish
    /// [`SystemEvent::SessionHandoffFinished`] with the resulting session.
    pub(crate) fn finish(mut self, new_session_id: Option<SessionId>) {
        self.finished = true;
        finish_handoff(&self.state, self.session_id, new_session_id, None);
    }

    /// Mark the handoff failed and publish
    /// [`SystemEvent::SessionHandoffFinished`] with the error message.
    pub(crate) fn fail(mut self, error: String) {
        self.finished = true;
        finish_handoff(&self.state, self.session_id, None, Some(error));
    }
}

impl Drop for HandoffGuard {
    fn drop(&mut self) {
        if !self.finished {
            finish_handoff(&self.state, self.session_id, None, None);
        }
    }
}

fn finish_handoff(
    state: &AppState,
    session_id: SessionId,
    new_session_id: Option<SessionId>,
    error: Option<String>,
) {
    if let Ok(mut map) = ACTIVE_HANDOFFS.write() {
        map.remove(&session_id);
    }
    let _ = state.event_bus.publish(SystemEvent::SessionHandoffFinished {
        session_id,
        new_session_id,
        error,
    });
}

#[cfg(test)]
#[path = "handoff_state_tests.rs"]
mod handoff_state_tests;
