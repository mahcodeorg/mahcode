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

pub(crate) const HOLD_COMPACTION: &str = "compaction";
pub(crate) const HOLD_QUOTA_RESET: &str = "quota_reset";

/// Whether a message arriving now has to wait: a compaction is running, the
/// session is quota-blocked (and not switching provider), or earlier messages
/// still wait and must stay ahead.
pub(crate) fn should_hold(state: &AppState, session_id: SessionId) -> bool {
    should_hold_reason(state, session_id, None).is_some()
}

/// Return `(hold_reason, resume_at)` when a message arriving with `model` must wait.
pub(crate) fn should_hold_reason(
    state: &AppState,
    session_id: SessionId,
    model: Option<&str>,
) -> Option<(String, Option<String>)> {
    should_hold_reason_with_opts(state, session_id, model, false)
}

/// [`should_hold_reason`] with optional `skip_quota_preflight` bypass (used by
/// force-send, the quota-release tick, and scheduled wake-up delivery).
pub(crate) fn should_hold_reason_with_opts(
    state: &AppState,
    session_id: SessionId,
    model: Option<&str>,
    skip_quota_preflight: bool,
) -> Option<(String, Option<String>)> {
    if crate::bot_compactor::is_compacting(&session_id) {
        return Some((HOLD_COMPACTION.to_string(), None));
    }
    let now = chrono::Utc::now();
    let mut switched_away_from_quota = false;
    if let Ok(Some(session)) = state.db.get_session(&session_id) {
        if let Some(qb) = session.quota_blocked {
            if crate::quota_block::is_different_quota_lane(
                session.selected_model.as_deref(),
                session.last_engine.as_deref(),
                model,
            ) {
                // Switching to a different provider / quota group: if it's also
                // exhausted, hold for the new lane; otherwise clear the block
                // and drop old quota-held entries so this message runs now.
                if !skip_quota_preflight
                    && let Some(new_info) =
                        crate::quota_block::preflight_exhausted_provider(state, session_id, model, now)
                {
                    return Some((HOLD_QUOTA_RESET.to_string(), new_info.resume_at));
                }
                crate::quota_block::clear_quota_blocked_and_publish(state, session_id);
                let _ = drain_quota_held_for_delivery(state, session_id);
                switched_away_from_quota = true;
            } else if !skip_quota_preflight {
                // Already quota-blocked on this lane: ensure wake-up exists
                // and hold quietly without emitting duplicate cards.
                if let Some(auto_at) = crate::quota_block::ensure_auto_resume_for_existing_block(
                    state,
                    session_id,
                    &qb,
                    now,
                ) && !qb.auto_resume_scheduled
                {
                    let mut updated = qb.clone();
                    updated.auto_resume_scheduled = true;
                    updated.auto_resume_at =
                        Some(crate::quota_block::format_rfc3339_secs(auto_at));
                    let _ = state.db.set_session_quota_blocked(&session_id, Some(&updated));
                }
                return Some((HOLD_QUOTA_RESET.to_string(), qb.resume_at));
            }
        } else if !skip_quota_preflight
            && let Some(info) =
                crate::quota_block::preflight_exhausted_provider(state, session_id, model, now)
        {
            return Some((HOLD_QUOTA_RESET.to_string(), info.resume_at));
        }
    }
    let existing = list(state, session_id);
    if switched_away_from_quota || skip_quota_preflight {
        // Only compaction holds still block when bypassing/switching away from quota.
        if let Some(last) = existing.iter().rev().find(|m| m.hold_reason == HOLD_COMPACTION) {
            return Some((last.hold_reason.clone(), last.resume_at.clone()));
        }
        return None;
    }
    if let Some(last) = existing.last() {
        return Some((last.hold_reason.clone(), last.resume_at.clone()));
    }
    None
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
pub(crate) fn hold_with_opts(
    state: &AppState,
    session_id: SessionId,
    messages: &[(String, Option<MessageId>)],
    model: Option<&str>,
    ack_tx: Option<&WsOutbox>,
    batch_id: Option<MessageId>,
    skip_quota_preflight: bool,
) -> Option<MessageId> {
    let (reason, resume_at) =
        should_hold_reason_with_opts(state, session_id, model, skip_quota_preflight)?;
    keep_with_reason(state, session_id, messages, model, ack_tx, batch_id, &reason, resume_at.as_deref())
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
    keep_with_reason(state, session_id, messages, model, ack_tx, batch_id, HOLD_COMPACTION, None)
}

/// Store `messages` in `held_messages` with an explicit `hold_reason` and optional `resume_at`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn keep_with_reason(
    state: &AppState,
    session_id: SessionId,
    messages: &[(String, Option<MessageId>)],
    model: Option<&str>,
    ack_tx: Option<&WsOutbox>,
    batch_id: Option<MessageId>,
    hold_reason: &str,
    resume_at: Option<&str>,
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
            hold_reason: hold_reason.to_string(),
            resume_at: resume_at.map(str::to_string),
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

/// Hold a `steer` sent during a compaction or while quota-blocked;
/// `false` hands it to the running turn.
pub(crate) fn hold_steer(state: &AppState, session_id: SessionId, steer_id: MessageId, content: &str) -> bool {
    if should_hold_reason(state, session_id, None).is_none() {
        return false;
    }
    let messages = vec![(content.to_string(), Some(steer_id))];
    let mut ticket = crate::turn_queue::QueuedTurn::enter(&state.db, session_id);
    ticket.hold(state, &messages, None, None, None);
    let Some(group) = ticket.held else {
        return false;
    };
    if group_is_quota_held(state, session_id, group) {
        // Stay held without blocking a turn lock until quota resets, force-send,
        // or a provider switch releases it.
        return true;
    }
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
    crate::message_origin::annotate_waiting_messages(state, &mut waiting);
    waiting
}

/// The held messages as waiting-list entries.
pub(crate) fn entries(state: &AppState, session_id: SessionId) -> Vec<WaitingMessage> {
    let mut out: Vec<WaitingMessage> = list(state, session_id)
        .into_iter()
        .map(|held| {
            let is_compaction = held.hold_reason == HOLD_COMPACTION;
            let is_quota = held.hold_reason == HOLD_QUOTA_RESET;
            WaitingMessage {
                id: held.id,
                content: held.content,
                can_force: is_quota,
                forcing: false,
                after_compaction: is_compaction,
                hold_reason: Some(held.hold_reason),
                resume_at: held.resume_at,
                origin_session_id: held.origin,
                origin_title: None,
                via: held.via,
            }
        })
        .collect();
    crate::message_origin::annotate_waiting_messages(state, &mut out);
    out
}

/// Whether `group` currently contains any `quota_reset` held messages.
pub(crate) fn group_is_quota_held(state: &AppState, session_id: SessionId, group: MessageId) -> bool {
    list(state, session_id)
        .iter()
        .any(|m| m.group == group && m.hold_reason == HOLD_QUOTA_RESET)
}

/// Clear `quota_blocked` on `session_id` and immediately dispatch all
/// `quota_reset` held messages when `message_id` belongs to one.
pub(crate) fn force_send_quota(state: &AppState, session_id: SessionId, message_id: MessageId) -> bool {
    let is_quota = list(state, session_id)
        .iter()
        .any(|m| m.id == message_id && m.hold_reason == HOLD_QUOTA_RESET);
    if !is_quota {
        return false;
    }
    crate::quota_block::clear_quota_blocked_and_publish(state, session_id);
    release_quota_held_if_any(state, session_id, None)
}

/// Drain all `quota_reset` held messages for `session_id` and return them
/// ready to pass into a turn batch (re-registering origin/via metadata).
pub(crate) fn drain_quota_held_for_delivery(
    state: &AppState,
    session_id: SessionId,
) -> (Vec<(String, Option<MessageId>)>, Option<String>) {
    let held = match state.db.drain_quota_held_messages(session_id) {
        Ok(rows) => rows,
        Err(error) => {
            tracing::warn!(%session_id, %error, "failed to drain quota-held messages");
            return (Vec::new(), None);
        }
    };
    if held.is_empty() {
        return (Vec::new(), None);
    }
    let taken: Vec<MessageId> = held.iter().map(|m| m.id).collect();
    let model = held.iter().rev().find_map(|m| m.model.clone());
    let messages = held
        .into_iter()
        .map(|m| {
            reregister(&m);
            (m.content, Some(m.id))
        })
        .collect();
    publish(state, session_id, taken);
    (messages, model)
}

/// Drain any `quota_reset` held messages and spawn one batched turn for them.
pub(crate) fn release_quota_held_if_any(
    state: &AppState,
    session_id: SessionId,
    override_model: Option<String>,
) -> bool {
    let (messages, held_model) = drain_quota_held_for_delivery(state, session_id);
    if messages.is_empty() {
        return false;
    }
    let model = override_model.or(held_model);
    let ticket = crate::turn_queue::QueuedTurn::enter_skip_quota_preflight(&state.db, session_id);
    let state = state.clone();
    tokio::spawn(async move {
        crate::turn_queue::dispatch_turn_queued(state, session_id, messages, model, None, None, ticket).await;
    });
    true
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

/// Answer compaction-held messages that were still waiting when the daemon
/// stopped. Quota-held messages stay held until `resume_at` arrives.
pub(crate) fn resume(state: &AppState) {
    let groups = state
        .db
        .all_held_groups_for_reason(HOLD_COMPACTION)
        .unwrap_or_else(|error| {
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
