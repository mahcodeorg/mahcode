//! What a session's state says about an event: whether it still is news for
//! the person, and which.

use chrono::{DateTime, Utc};
use mahcode_core::{SessionId, SessionStatus};

use crate::push_types::PushKind;
use crate::{AppState, SessionRecord};

/// What kind of prompt waits for the person.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Prompt {
    Question,
    Permission,
}

/// A question or a permission prompt, as it was announced.
#[derive(Clone, Copy)]
pub(super) struct Ask {
    /// The session it was asked in.
    pub origin: SessionId,
    pub prompt: Prompt,
    pub observed: DateTime<Utc>,
}

/// The session the person has to open: the top of the subagent chain.
pub(super) fn top_session(state: &AppState, id: SessionId) -> SessionId {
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

/// How the last turn of a session ended, if that is worth telling.
pub(super) fn outcome(record: &SessionRecord) -> Option<PushKind> {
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

/// The push for a turn end that waited. `known` is how the turn ended when it
/// was announced; a compaction since then has overwritten that.
pub(super) fn turn_kind(
    state: &AppState,
    id: SessionId,
    known: Option<PushKind>,
) -> Option<PushKind> {
    let record = state.db.get_session(&id).ok().flatten()?;
    let other_than_chat = record.parent_session_id.is_some()
        || record.owner_session_id.is_some()
        || record.hidden
        || record.archived_at.is_some();
    // `unread` is false while running and once somebody has read it.
    if other_than_chat || !record.unread {
        return None;
    }
    if crate::session_attention::session_attention_for(state, id).is_some() {
        return None;
    }
    let kind = known.or_else(|| outcome(&record))?;
    // A chat that waits for its subagents is not finished: the turn that
    // follows them says so. A failure is told at once.
    let waits = kind == PushKind::TurnFinished
        && state.db.has_running_subagents(&id).unwrap_or_else(|error| {
            tracing::debug!(%error, "push: cannot look for subagents");
            false
        });
    (!waits).then_some(kind)
}

/// The push for a prompt, if it is still open and nobody looked since.
pub(super) fn ask_kind(state: &AppState, target: SessionId, ask: &Ask) -> Option<PushKind> {
    let kind = match ask.prompt {
        Prompt::Permission => (!state
            .permission_service
            .pending_for_session(ask.origin)
            .is_empty())
        .then_some(PushKind::Permission)?,
        Prompt::Question => matches!(state.db.pending_question_call(&ask.origin), Ok(Some(_)))
            .then_some(PushKind::NeedsInput)?,
    };
    let record = state.db.get_session(&target).ok().flatten()?;
    let read_since = record.last_read_at.is_some_and(|read| read >= ask.observed);
    (!read_since).then_some(kind)
}
