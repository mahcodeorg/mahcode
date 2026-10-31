//! Message-history route, including pending background-report delivery.

use axum::{
    extract::{Path, State},
    response::Json,
};

use super::{AppState, MessageRecord, ServerError, parse_session_id};

/// `GET /api/sessions/:id/messages` — list persisted messages, oldest first.
pub(super) async fn list_messages(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Vec<MessageRecord>>, ServerError> {
    let session_id = parse_session_id(&id)?;
    if state.db.get_session(&session_id)?.is_none() {
        return Err(ServerError::NotFoundSession(id));
    }
    // Deliver before taking the history snapshot. This makes a completion
    // that arrived while the TUI was viewing another session visible in the
    // very first response when the parent is reopened.
    state.db.deliver_pending_subagent_results(&session_id)?;
    let messages = state.db.list_messages(&session_id)?;
    Ok(Json(messages))
}
