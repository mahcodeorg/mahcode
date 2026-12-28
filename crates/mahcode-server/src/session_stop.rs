//! Shared "stop this session" path used by the MCP cancel tool, the HTTP
//! `POST /api/sessions/:id/cancel` endpoint and the websocket interrupt.
//!
//! A stop covers the whole subtree rooted at the requested session:
//! - the requested session gets a manual stop latch, so the watchdog and
//!   background reactions stay quiet until the next explicit user message;
//! - every session's turn epoch is bumped, so turns already queued on the
//!   turn lock are discarded instead of running after the cancel;
//! - main-runner cancellation tokens and live child-control runners are
//!   cancelled;
//! - rows left `running` with nothing behind them are settled as
//!   `idle`/`cancelled` and announced with `SessionStatusChanged`.

use std::collections::HashSet;
use std::time::Duration;

use mahcode_core::{SessionId, SessionStatus, SystemEvent};
use serde::Serialize;

use crate::db::SessionStopSource;
use crate::routes_session_meta::child_is_active;
use crate::{AppState, ServerError, SessionRecord};

/// Upper bound on waiting for child runners to acknowledge a cancel.
const CHILD_CANCEL_TIMEOUT: Duration = Duration::from_secs(5);

/// What a stop found in one session of the tree.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(crate) struct StoppedSession {
    pub session_id: SessionId,
    /// A main turn or child runner was active when the stop arrived.
    pub was_running: bool,
    /// Queued turns that were waiting on the turn lock and are now dropped.
    pub discarded_turns: usize,
}

/// Result of [`stop_session`], root first.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub(crate) struct StopOutcome {
    pub sessions: Vec<StoppedSession>,
}

impl StopOutcome {
    /// Whether anything was running or queued anywhere in the tree.
    pub(crate) fn cancelled(&self) -> bool {
        self.sessions
            .iter()
            .any(|session| session.was_running || session.discarded_turns > 0)
    }
}

/// Stop `id` and all its descendants; see the module docs.
pub(crate) async fn stop_session(
    state: &AppState,
    id: SessionId,
) -> Result<StopOutcome, ServerError> {
    let pending = begin_stop(state, id)?;
    Ok(finish_stop(state, pending).await)
}

/// The Stop button. During a compaction it cancels the compaction, and the
/// messages waiting for it are still answered; otherwise it is [`begin_stop`].
/// A summary for a model switch is part of sending, so stopping it stops that.
pub(crate) fn begin_user_stop(state: &AppState, id: SessionId) -> Result<PendingStop, ServerError> {
    let switching = crate::migration_state::active_migration(state, &id).is_some();
    let keep = (crate::bot_compactor::is_compacting(&id) && !switching).then_some(id);
    stop_tree(state, id, keep)
}

/// Synchronous half of a stop: latch, epoch bump and main-runner tokens.
/// Callers that must order the stop against later commands on the same
/// connection (the websocket) run this inline and spawn [`finish_stop`].
/// Compaction-held messages are kept so they are still delivered once the
/// compaction stops, never discarded.
pub(crate) fn begin_stop(state: &AppState, id: SessionId) -> Result<PendingStop, ServerError> {
    let switching = crate::migration_state::active_migration(state, &id).is_some();
    let keep = (crate::bot_compactor::is_compacting(&id) && !switching).then_some(id);
    stop_tree(state, id, keep)
}

fn stop_tree(state: &AppState, id: SessionId, keep: Option<SessionId>) -> Result<PendingStop, ServerError> {
    let tree = state.db.list_session_tree(&id)?;
    if tree.is_empty() {
        return Err(ServerError::NotFoundSession(id.to_string()));
    }
    state
        .db
        .set_stop_latch(&id, SessionStopSource::ManualUser)?;
    let mut sessions = Vec::with_capacity(tree.len());
    for session in &tree {
        let discarded_turns = state.db.bump_turn_epoch(session.id);
        if keep != Some(session.id) {
            crate::held_messages::release_unanswered(state, session.id, None, "the session was stopped");
        }
        let dispatching = state.db.turn_lock(session.id).try_lock().is_err()
            || state
                .active_cancellations
                .read()
                .expect("cancellation lock poisoned")
                .contains_key(&session.id);
        sessions.push(StoppedSession {
            session_id: session.id,
            was_running: dispatching || session.status == SessionStatus::Running,
            discarded_turns,
        });
    }
    fire_tokens(state, &tree);
    Ok(PendingStop { id, tree, sessions })
}

/// State carried from [`begin_stop`] to [`finish_stop`].
pub(crate) struct PendingStop {
    id: SessionId,
    tree: Vec<SessionRecord>,
    sessions: Vec<StoppedSession>,
}

/// Asynchronous half of a stop: child runners and orphaned `running` rows.
pub(crate) async fn finish_stop(state: &AppState, pending: PendingStop) -> StopOutcome {
    let PendingStop {
        id,
        tree,
        mut sessions,
    } = pending;
    let stopped_children = cancel_tree(state, id, &tree).await;
    for session in &mut sessions {
        if stopped_children.contains(&session.session_id) {
            session.was_running = true;
        }
    }
    settle_orphaned_rows(state, &tree);
    tracing::info!(
        session_id = %id,
        tree = tree.len(),
        discarded_turns = sessions.iter().map(|s| s.discarded_turns).sum::<usize>(),
        "session stopped"
    );
    StopOutcome { sessions }
}

fn fire_tokens(state: &AppState, tree: &[SessionRecord]) {
    let tokens = {
        let map = state
            .active_cancellations
            .read()
            .expect("cancellation lock poisoned");
        tree.iter()
            .filter_map(|session| map.get(&session.id).cloned())
            .collect::<Vec<_>>()
    };
    for token in tokens {
        token.cancel();
    }
    for session in tree {
        crate::utility_model::stop_session_calls(state, session.id);
        crate::browser_direct::cancel_session_direct_calls(session.id);
    }
}

/// Fire every cancellation handle owned by the subtree rooted at `id`:
/// main-runner tokens and active child-control runners. Returns the child
/// sessions whose runners were active.
pub(crate) async fn cancel_tree(
    state: &AppState,
    id: SessionId,
    tree: &[SessionRecord],
) -> HashSet<SessionId> {
    fire_tokens(state, tree);
    let mut handles = state.child_controls.list_authorized(id).unwrap_or_default();
    // `list_authorized` only returns descendants; a stopped child also needs
    // its own runner, which is authorized through its parent.
    if let Some(parent) = tree
        .iter()
        .find(|session| session.id == id)
        .and_then(|session| session.parent_session_id)
        && let Ok(handle) = state.child_controls.get_authorized(parent, id)
    {
        handles.push(handle);
    }
    let in_tree = tree
        .iter()
        .map(|session| session.id)
        .collect::<HashSet<_>>();
    let mut stopped = HashSet::new();
    let mut pending = Vec::new();
    for handle in handles {
        let child_id = handle.child_session_id();
        if in_tree.contains(&child_id) && child_is_active(handle.state()) {
            stopped.insert(child_id);
            pending.push(tokio::spawn(async move { handle.cancel().await }));
        }
    }
    let _ = tokio::time::timeout(CHILD_CANCEL_TIMEOUT, async {
        for task in pending {
            let _ = task.await;
        }
    })
    .await;
    stopped
}

/// Mark rows still `running` with no live turn, token or runner behind them as
/// `idle`/`cancelled`, so status reports and the UI show the true state.
/// Sessions with an active turn finish their own run and publish it.
fn settle_orphaned_rows(state: &AppState, tree: &[SessionRecord]) {
    for session in tree {
        let Ok(Some(current)) = state.db.get_session(&session.id) else {
            continue;
        };
        if current.status != SessionStatus::Running
            || child_runner_active(state, session)
            || state.db.turn_lock(session.id).try_lock().is_err()
            || state
                .active_cancellations
                .read()
                .expect("cancellation lock poisoned")
                .contains_key(&session.id)
        {
            continue;
        }
        if state
            .db
            .finish_session_run(&session.id, SessionStatus::Idle, "cancelled")
            .is_ok()
        {
            let _ = state.event_bus.publish(SystemEvent::SessionStatusChanged {
                session_id: session.id,
                status: SessionStatus::Idle,
            });
        }
    }
}

fn child_runner_active(state: &AppState, session: &SessionRecord) -> bool {
    session.parent_session_id.is_some_and(|parent| {
        state
            .child_controls
            .get_authorized(parent, session.id)
            .is_ok_and(|handle| child_is_active(handle.state()))
    })
}

#[cfg(test)]
#[path = "session_stop_tests.rs"]
mod tests;
