//! Queued user turns that a stop can discard.
//!
//! Every user turn takes a [`QueuedTurn`] ticket *before* it waits on the
//! session's turn lock. [`crate::session_stop::stop_session`] bumps the
//! session's turn epoch, so a ticket taken before the stop is stale once its
//! turn finally acquires the lock: the turn is dropped instead of starting a
//! new run (and clearing the stop latch).

use std::sync::Arc;

use mahcode_core::{MessageId, SessionId, SystemEvent};
use tracing::info;

use crate::ws_outbox::WsOutbox;
use crate::{AppState, Database};

/// A turn's place in a session queue, valid until the next stop.
pub(crate) struct QueuedTurn {
    db: Arc<Database>,
    session_id: SessionId,
    epoch: u64,
    /// Set when the turn's messages wait for a compaction or quota (`held_messages`).
    pub(crate) held: Option<MessageId>,
    /// Skip the cached-quota pre-flight check (force-send, quota-release tick,
    /// and scheduled wake-up delivery must never re-hold on a stale cache).
    skip_quota_preflight: bool,
}

impl QueuedTurn {
    /// Record the current epoch. Call before awaiting the turn lock (and,
    /// for spawned turns, before spawning) so a later stop discards it.
    pub(crate) fn enter(db: &Arc<Database>, session_id: SessionId) -> Self {
        Self::enter_with_preflight(db, session_id, false)
    }

    /// [`Self::enter`] bypassing the cached-quota pre-flight check.
    pub(crate) fn enter_skip_quota_preflight(db: &Arc<Database>, session_id: SessionId) -> Self {
        Self::enter_with_preflight(db, session_id, true)
    }

    fn enter_with_preflight(
        db: &Arc<Database>,
        session_id: SessionId,
        skip_quota_preflight: bool,
    ) -> Self {
        // A message behind a compaction: someone is waiting for it now.
        crate::bot_compactor::hurry(&session_id);
        let epoch = db.enter_turn_queue(session_id);
        Self {
            db: Arc::clone(db),
            session_id,
            epoch,
            held: None,
            skip_quota_preflight,
        }
    }

    /// Keep this turn's messages when they have to wait for a compaction or quota.
    /// Call before spawning, so messages wait in the order they arrived.
    pub(crate) fn hold(
        &mut self,
        state: &AppState,
        messages: &[(String, Option<MessageId>)],
        model: Option<&str>,
        ack_tx: Option<&WsOutbox>,
        batch_id: Option<MessageId>,
    ) {
        if self.held.is_none() {
            self.held = crate::held_messages::hold_with_opts(
                state,
                self.session_id,
                messages,
                model,
                ack_tx,
                batch_id,
                self.skip_quota_preflight,
            );
        }
    }

    /// A ticket for messages that were waiting when the daemon stopped.
    pub(crate) fn resume(db: &Arc<Database>, session_id: SessionId, group: MessageId) -> Self {
        let mut ticket = Self::enter(db, session_id);
        ticket.held = Some(group);
        ticket
    }

    /// Whether no stop happened since this ticket was taken.
    pub(crate) fn is_current(&self) -> bool {
        self.db.turn_epoch(self.session_id) == self.epoch
    }
}

impl Drop for QueuedTurn {
    fn drop(&mut self) {
        self.db.leave_turn_queue(self.session_id);
    }
}

/// Wait for the session turn lock, then run the turn unless a stop
/// invalidated `ticket` while it waited.
pub(crate) async fn dispatch_turn_queued(
    state: AppState,
    session_id: SessionId,
    messages: Vec<(String, Option<MessageId>)>,
    model: Option<String>,
    ack_tx: Option<WsOutbox>,
    batch_id: Option<MessageId>,
    mut ticket: QueuedTurn,
) {
    ticket.hold(&state, &messages, model.as_deref(), ack_tx.as_ref(), batch_id);
    if let Some(group) = ticket.held
        && crate::held_messages::group_is_quota_held(&state, session_id, group)
    {
        return;
    }
    let lock = state.db.turn_lock(session_id);
    let _guard = lock.lock().await;
    let current = ticket.is_current();
    let held = ticket.held;
    drop(ticket);
    // Held messages ignore the epoch: a full stop has already released them.
    if let Some(group) = held {
        crate::held_messages::deliver_through(state, session_id, group).await;
        return;
    }
    if !current {
        discard_queued_turn(&state, session_id, &messages, ack_tx.as_ref(), batch_id);
        return;
    }
    crate::dispatch::dispatch_turn_locked(state, session_id, messages, model, ack_tx, batch_id)
        .await;
}

/// Drop a turn that was queued before a stop. The messages are not persisted
/// (a later turn must not act on them), but the client outbox is released and
/// the user is told so nothing vanishes silently.
fn discard_queued_turn(
    state: &AppState,
    session_id: SessionId,
    messages: &[(String, Option<MessageId>)],
    ack_tx: Option<&WsOutbox>,
    batch_id: Option<MessageId>,
) {
    info!(
        %session_id,
        message_count = messages.len(),
        "discarding queued turn: session was stopped while it waited"
    );
    if let Some(ack_tx) = ack_tx {
        match batch_id {
            Some(batch_id) => crate::ws::send_messages_accepted(ack_tx, batch_id),
            None => {
                for message_id in messages.iter().filter_map(|(_, id)| *id) {
                    crate::ws::send_message_accepted(ack_tx, message_id);
                }
            }
        }
    }
    if messages.is_empty() {
        return;
    }
    let _ = state.event_bus.publish(SystemEvent::ErrorOccurred {
        session_id: Some(session_id),
        message: format!(
            "Discarded {} queued message(s): the session was stopped before they ran.",
            messages.len()
        ),
    });
}
