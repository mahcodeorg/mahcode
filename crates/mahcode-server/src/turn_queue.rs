//! Queued user turns that a stop can discard.
//!
//! Every user turn takes a [`QueuedTurn`] ticket *before* it waits on the
//! session's turn lock. [`crate::session_stop::stop_session`] bumps the
//! session's turn epoch, so a ticket taken before the stop is stale once its
//! turn finally acquires the lock: the turn is dropped instead of starting a
//! new run (and clearing the stop latch). Its messages are still written to the
//! transcript (`held_messages::keep_unanswered`).

use std::sync::Arc;

use mahcode_core::{MessageId, SessionId};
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
/// invalidated `ticket` while it waited. `true` when the messages will not be
/// answered: they were only written to the transcript (or could not be).
pub(crate) async fn dispatch_turn_queued(
    state: AppState,
    session_id: SessionId,
    mut messages: Vec<(String, Option<MessageId>)>,
    model: Option<String>,
    ack_tx: Option<WsOutbox>,
    batch_id: Option<MessageId>,
    mut ticket: QueuedTurn,
) -> bool {
    ticket.hold(&state, &messages, model.as_deref(), ack_tx.as_ref(), batch_id);
    if let Some(group) = ticket.held
        && crate::held_messages::group_is_quota_held(&state, session_id, group)
    {
        return false;
    }
    let lock = state.db.turn_lock(session_id);
    let mut ack_tx = ack_tx;
    if ticket.held.is_none() {
        // A sender that named no id waits for no acknowledgement of one.
        if batch_id.is_none() && messages.iter().all(|(_, id)| id.is_none()) {
            ack_tx = None;
        }
        for (_, id) in &mut messages {
            id.get_or_insert_with(MessageId::new);
        }
        if lock.try_lock().is_err() {
            crate::held_messages::back_up(&state, session_id, &messages);
        }
    }
    let _guard = lock.lock().await;
    let current = ticket.is_current();
    let held = ticket.held;
    drop(ticket);
    // Held messages ignore the epoch: a full stop has already released them.
    if let Some(group) = held {
        crate::held_messages::deliver_through(state, session_id, group).await;
        return false;
    }
    if !current {
        discard_queued_turn(&state, session_id, &messages, ack_tx.as_ref(), batch_id);
        return true;
    }
    let ids: Vec<MessageId> = messages.iter().filter_map(|(_, id)| *id).collect();
    crate::held_messages::restore_origin(&state, session_id, &ids);
    crate::dispatch::dispatch_turn_locked(
        state.clone(),
        session_id,
        messages.clone(),
        model,
        ack_tx.clone(),
        batch_id,
    )
    .await;
    // The turn may have been refused before it wrote its input.
    messages.retain(|(_, id)| !id.is_some_and(|id| state.db.message_exists(id).unwrap_or(false)));
    if messages.is_empty() {
        return false;
    }
    if crate::held_messages::keep_unanswered(&state, session_id, &messages, "the turn could not start") {
        accept(&messages, ack_tx.as_ref(), batch_id);
    }
    true
}

/// Release the sender's outbox.
fn accept(messages: &[(String, Option<MessageId>)], ack_tx: Option<&WsOutbox>, batch_id: Option<MessageId>) {
    let Some(ack_tx) = ack_tx else { return };
    match batch_id {
        Some(batch_id) => crate::ws::send_messages_accepted(ack_tx, batch_id),
        None => {
            for message_id in messages.iter().filter_map(|(_, id)| *id) {
                crate::ws::send_message_accepted(ack_tx, message_id);
            }
        }
    }
}

/// Drop a turn that was queued before a stop. Its messages are written to the
/// transcript without running, and the user is told.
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
    let reason = "the session was stopped before they ran";
    if crate::held_messages::keep_unanswered(state, session_id, messages, reason) {
        accept(messages, ack_tx, batch_id);
    }
}
