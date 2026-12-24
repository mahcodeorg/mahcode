//! Message-history route, including pending background-report delivery.

use std::str::FromStr;

use axum::{
    extract::{Path, Query, State},
    http::{HeaderMap, HeaderValue},
    response::{IntoResponse, Json, Response},
};
use mahcode_core::MessageId;
use serde::Deserialize;

use super::{AppState, MessageRecord, ServerError, parse_session_id};
use crate::db::child_links::{annotate_child_status, messages_with_child_links};

#[derive(Deserialize, Default)]
pub(super) struct MessagesQuery {
    #[serde(default)]
    pub limit: Option<usize>,
    #[serde(default)]
    pub before: Option<String>,
}

/// `GET /api/sessions/:id/messages` — list persisted messages, oldest first.
/// Supports optional `?limit=N&before=<message_id>` cursor pagination.
pub(super) async fn list_messages(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(query): Query<MessagesQuery>,
) -> Result<Response, ServerError> {
    let session_id = parse_session_id(&id)?;
    let Some(session) = state.db.get_session(&session_id)? else {
        if let Some(messages) =
            crate::antigravity_history::read_antigravity_subagent_messages(session_id)
        {
            let body = messages_with_child_links(&messages, &[])?;
            return Ok(Json(body).into_response());
        }
        return Err(ServerError::NotFoundSession(id));
    };

    // If this session is linked to an Antigravity engine conversation, sync any missing history
    let conv_id = session
        .inference_session_id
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
    let before_id = query
        .before
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|raw| {
            MessageId::from_str(raw)
                .map_err(|_| ServerError::BadRequest(format!("invalid before message id: {raw}")))
        })
        .transpose()?;

    let (mut messages, has_more): (Vec<MessageRecord>, bool) = match query.limit {
        Some(limit) => state.db.list_messages_page(
            &session_id,
            limit.clamp(1, 500),
            before_id.as_ref(),
        )?,
        None => (state.db.list_messages(&session_id)?, false),
    };

    crate::bot_context_size::correct_divider_usage(&state, session_id, &mut messages);

    // Foreground subagent results carry no child id; link them so clients
    // can open the child transcript (`tool_calls[].child_session_id`).
    let children = state.db.list_child_spawns(&session_id)?;
    let mut body = messages_with_child_links(&messages, &children)?;
    annotate_child_status(&state.db, &mut body);
    crate::message_origin::annotate_message_origins(&state.db, session_id, &mut body)?;

    let mut headers = HeaderMap::new();
    headers.insert(
        "x-has-more",
        HeaderValue::from_static(if has_more { "true" } else { "false" }),
    );
    Ok((headers, Json(body)).into_response())
}
