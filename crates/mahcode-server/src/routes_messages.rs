//! Message-history route, including pending background-report delivery.

use axum::{
    extract::{Path, State},
    response::Json,
};

use super::{AppState, MessageRecord, ServerError, parse_session_id};
use crate::db::child_links::{annotate_child_status, messages_with_child_links};

/// `GET /api/sessions/:id/messages` — list persisted messages, oldest first.
pub(super) async fn list_messages(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<serde_json::Value>, ServerError> {
    let session_id = parse_session_id(&id)?;
    let Some(session) = state.db.get_session(&session_id)? else {
        if let Some(messages) =
            crate::antigravity_history::read_antigravity_subagent_messages(session_id)
        {
            let body = messages_with_child_links(&messages, &[])?;
            return Ok(Json(body));
        }
        return Err(ServerError::NotFoundSession(id));
    };

    // If this session is linked to an Antigravity engine conversation, sync any missing history
    let conv_id = session
        .opencode_session_id
        .as_deref()
        .and_then(|ext_id| ext_id.strip_prefix("agy:"))
        .or_else(|| {
            session
                .title
                .as_deref()
                .filter(|t| uuid::Uuid::parse_str(t).is_ok())
        });
    // A running top-level external turn persists its own live output; syncing
    // the half-written transcript now would duplicate that assistant message.
    // Engine subagent children are never persisted live, so they always sync.
    let live_parent_turn =
        session.status == mahcode_core::SessionStatus::Running && session.parent_session_id.is_none();
    if let Some(conv_id) = conv_id.filter(|_| !live_parent_turn) {
        let _ = crate::antigravity_history::sync_antigravity_history(
            &state.db,
            &session_id,
            conv_id,
        );
    }

    // Deliver before taking the history snapshot. This makes a completion
    // that arrived while the TUI was viewing another session visible in the
    // very first response when the parent is reopened.
    state.db.deliver_pending_subagent_results(&session_id)?;
    let messages: Vec<MessageRecord> = state.db.list_messages(&session_id)?;
    // Foreground subagent results carry no child id; link them so clients
    // can open the child transcript (`tool_calls[].child_session_id`).
    let children = state.db.list_child_spawns(&session_id)?;
    let mut body = messages_with_child_links(&messages, &children)?;
    annotate_child_status(&state.db, &mut body);
    Ok(Json(body))
}
