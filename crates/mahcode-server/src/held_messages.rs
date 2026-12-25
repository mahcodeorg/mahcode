//! Messages sent while a session compacts.
//!
//! They wait in `held_messages`, are announced to every client through the
//! waiting list, and run as ordinary turns once the session's turn lock is
//! free, whatever way the compaction ended. Only a full stop keeps them from
//! being answered, and then they are written to the transcript and said so.

use mahcode_core::event::WaitingMessage;
use mahcode_core::{Message, MessageId, SessionId, SystemEvent};

use crate::AppState;
use crate::ws_outbox::WsOutbox;
use crate::db_held_messages::HeldMessage;

/// Whether a message arriving now has to wait: a compaction is running, or
/// earlier messages still wait for one and must stay ahead.
pub(crate) fn should_hold(state: &AppState, session_id: SessionId) -> bool {
    crate::bot_compactor::is_compacting(&session_id) || !list(state, session_id).is_empty()
}

fn list(state: &AppState, session_id: SessionId) -> Vec<HeldMessage> {
    state.db.held_messages(session_id).unwrap_or_else(|error| {
        tracing::warn!(%session_id, %error, "failed to read waiting messages");
        Vec::new()
    })
}

/// Keep `messages` when they have to wait, tell their sender they arrived and
/// every client that they wait. Returns their group; `None` means the normal
/// turn path applies.
pub(crate) fn hold(
    state: &AppState,
    session_id: SessionId,
    messages: &[(String, Option<MessageId>)],
    model: Option<&str>,
    ack_tx: Option<&WsOutbox>,
    batch_id: Option<MessageId>,
) -> Option<MessageId> {
    if !should_hold(state, session_id) {
        return None;
    }
    keep(state, session_id, messages, model, ack_tx, batch_id)
}

/// [`hold`] for work that is about to start: the messages wait from now on.
pub(crate) fn keep(
    state: &AppState,
    session_id: SessionId,
    messages: &[(String, Option<MessageId>)],
    model: Option<&str>,
    ack_tx: Option<&WsOutbox>,
    batch_id: Option<MessageId>,
) -> Option<MessageId> {
    if messages.is_empty() {
        return None;
    }
    // A replay of a message already delivered takes the normal path, which
    // only acknowledges it.
    let known = state.db.list_messages(&session_id).ok()?;
    if messages.iter().any(|(_, id)| id.is_some_and(|id| known.iter().any(|m| m.id == id))) {
        return None;
    }
    let ids: Vec<MessageId> = messages.iter().map(|(_, id)| id.unwrap_or_else(MessageId::new)).collect();
    let group = batch_id.unwrap_or(ids[0]);
    for (id, (content, _)) in ids.iter().zip(messages) {
        let (origin, via) = crate::message_origin::pending(*id);
        let held = HeldMessage {
            id: *id,
            group,
            content: content.clone(),
            model: model.map(str::to_string),
            origin,
            via: via.map(str::to_string),
        };
        if let Err(error) = state.db.hold_message(session_id, &held) {
            tracing::warn!(%session_id, %error, "failed to keep a waiting message");
            return None;
        }
    }
    // A resend of a message that already waits keeps its first group.
    let group = state.db.held_group(ids[0]).ok().flatten()?;
    if let Some(ack_tx) = ack_tx {
        match batch_id {
            Some(batch_id) => crate::ws::send_messages_accepted(ack_tx, batch_id),
            None => ids.iter().for_each(|id| crate::ws::send_message_accepted(ack_tx, *id)),
        }
    }
    publish(state, session_id, Vec::new());
    Some(group)
}

/// Hold a `steer` sent during a compaction; `false` hands it to the running turn.
pub(crate) fn hold_steer(state: &AppState, session_id: SessionId, steer_id: MessageId, content: &str) -> bool {
    if !should_hold(state, session_id) {
        return false;
    }
    let messages = vec![(content.to_string(), Some(steer_id))];
    let mut ticket = crate::turn_queue::QueuedTurn::enter(&state.db, session_id);
    ticket.hold(state, &messages, None, None, None);
    let state = state.clone();
    tokio::spawn(async move {
        crate::turn_queue::dispatch_turn_queued(state, session_id, messages, None, None, None, ticket).await;
    });
    true
}

/// Everything the session has not picked up: the running turn's waiting steers,
/// then the messages held for a compaction.
pub(crate) fn waiting_list(state: &AppState, session_id: SessionId) -> Vec<WaitingMessage> {
    let mut waiting = state
        .active_steers
        .read()
        .ok()
        .and_then(|map| map.get(&session_id).map(|active| active.waiting.list()))
        .unwrap_or_default();
    waiting.extend(entries(state, session_id));
    waiting
}

/// The held messages as waiting-list entries.
pub(crate) fn entries(state: &AppState, session_id: SessionId) -> Vec<WaitingMessage> {
    list(state, session_id)
        .into_iter()
        .map(|held| WaitingMessage {
            id: held.id,
            content: held.content,
            can_force: false,
            forcing: false,
            after_compaction: true,
        })
        .collect()
}

fn publish(state: &AppState, session_id: SessionId, taken: Vec<MessageId>) {
    let messages = waiting_list(state, session_id);
    let _ = state.event_bus.publish(SystemEvent::WaitingMessagesChanged { session_id, messages, taken });
}

/// The turn wrote `ids` to the transcript: they stop waiting.
pub(crate) fn delivered(state: &AppState, session_id: SessionId, ids: &[MessageId]) {
    let taken: Vec<MessageId> = ids
        .iter()
        .copied()
        .filter(|id| state.db.drop_held_message(session_id, *id).unwrap_or(false))
        .collect();
    if !taken.is_empty() {
        publish(state, session_id, taken);
    }
}

/// The user took a waiting message back.
pub(crate) fn remove(state: &AppState, session_id: SessionId, message_id: MessageId) {
    if state.db.drop_held_message(session_id, message_id).unwrap_or(false) {
        publish(state, session_id, Vec::new());
    }
}

/// Run the waiting groups, oldest first, until `group` has run. The caller
/// holds the session's turn lock.
pub(crate) async fn deliver_through(state: AppState, session_id: SessionId, group: MessageId) {
    loop {
        let held = list(&state, session_id);
        if !held.iter().any(|m| m.group == group) {
            return;
        }
        let next = held[0].group;
        let batch: Vec<&HeldMessage> = held.iter().filter(|m| m.group == next).collect();
        for message in &batch {
            reregister(message);
        }
        let messages = batch.iter().map(|m| (m.content.clone(), Some(m.id))).collect();
        let model = batch.last().and_then(|m| m.model.clone());
        Box::pin(crate::dispatch::dispatch_turn_locked(
            state.clone(),
            session_id,
            messages,
            model,
            None,
            None,
        ))
        .await;
        // A turn refused before writing its input must not wait for ever.
        release_unanswered(&state, session_id, Some(next), "the turn could not start");
        if next == group {
            return;
        }
    }
}

/// Write waiting messages (one group, or all) to the transcript without
/// running them, and say so.
pub(crate) fn release_unanswered(state: &AppState, session_id: SessionId, group: Option<MessageId>, reason: &str) {
    let mut released = Vec::new();
    for held in list(state, session_id) {
        if group.is_some_and(|group| group != held.group) {
            continue;
        }
        reregister(&held);
        let mut message = Message::user(session_id, held.content);
        message.id = held.id;
        match state.db.insert_message_once(&message) {
            Ok(_) => {
                crate::message_origin::publish_user_message_added(state, &message);
                let _ = state.db.drop_held_message(session_id, held.id);
                released.push(held.id);
            }
            Err(error) => tracing::warn!(%session_id, %error, "failed to keep an unanswered message"),
        }
    }
    if released.is_empty() {
        return;
    }
    let count = released.len();
    publish(state, session_id, released);
    let _ = state.event_bus.publish(SystemEvent::ErrorOccurred {
        session_id: Some(session_id),
        message: format!("{count} waiting message(s) not answered: {reason}. Send again to get a reply."),
    });
}

fn reregister(held: &HeldMessage) {
    if let Some(origin) = held.origin {
        crate::message_origin::register_pending_origin(held.id, origin);
    }
    let via = [crate::telegram::deliver::VIA, crate::mailbox_check::VIA]
        .into_iter()
        .find(|via| held.via.as_deref() == Some(*via));
    if let Some(via) = via {
        crate::message_origin::register_pending_via(held.id, via);
    }
}

/// Answer what was still waiting when the daemon stopped.
pub(crate) fn resume(state: &AppState) {
    let groups = state.db.all_held_groups().unwrap_or_else(|error| {
        tracing::warn!(%error, "failed to read waiting messages at startup");
        Vec::new()
    });
    for (session_id, group) in groups {
        let ticket = crate::turn_queue::QueuedTurn::resume(&state.db, session_id, group);
        let state = state.clone();
        tokio::spawn(async move {
            crate::turn_queue::dispatch_turn_queued(state, session_id, Vec::new(), None, None, None, ticket).await;
        });
    }
}

#[cfg(test)]
#[path = "held_messages_tests.rs"]
mod tests;
