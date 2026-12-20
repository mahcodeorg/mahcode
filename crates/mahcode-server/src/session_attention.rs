//! Derived session attention state (pending permission prompt or question).
//!
//! Computed dynamically at API boundaries rather than persisted in SQLite so
//! the reported state always matches the live `PermissionCoordinator` and
//! unanswered `question` tool calls.

use mahcode_core::SessionId;
use serde::{Deserialize, Serialize};

use crate::{AppState, SessionRecord};

/// High-priority attention reason for a session awaiting user input.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SessionAttention {
    Permission,
    Question,
}

/// Pure derivation helper: permission prompts take precedence over questions.
pub fn derive_attention(
    has_pending_permission: bool,
    has_pending_question: bool,
) -> Option<SessionAttention> {
    if has_pending_permission {
        Some(SessionAttention::Permission)
    } else if has_pending_question {
        Some(SessionAttention::Question)
    } else {
        None
    }
}

/// Compute the current [`SessionAttention`] for `session_id` from live state.
pub fn session_attention_for(state: &AppState, session_id: SessionId) -> Option<SessionAttention> {
    let has_pending_permission = !state
        .permission_service
        .pending_for_session(session_id)
        .is_empty();
    let has_pending_question = matches!(state.db.pending_question_call(&session_id), Ok(Some(_)));
    derive_attention(has_pending_permission, has_pending_question)
}

/// Populate `record.attention` using live server state.
pub fn attach_attention(state: &AppState, record: &mut SessionRecord) {
    record.attention = session_attention_for(state, record.id);
}
