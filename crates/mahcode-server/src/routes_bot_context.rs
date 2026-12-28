//! HTTP routes for Bot Context (`/api/bots/{id}/context…`).

use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, patch, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::json;

use crate::AppState;
use crate::bot_context_edit::{self as edit, EditError, Editor, ItemFields};
use crate::db_bots::BotRecord;

const DEFAULT_CHANGES: usize = 50;
const MAX_CHANGES: usize = 500;

fn err_resp(status: StatusCode, code: &str, message: impl Into<String>) -> Response {
    (
        status,
        Json(json!({ "error": code, "message": message.into() })),
    )
        .into_response()
}

fn internal(error: impl std::fmt::Display) -> Response {
    err_resp(
        StatusCode::INTERNAL_SERVER_ERROR,
        "internal_error",
        error.to_string(),
    )
}

fn edit_error(error: EditError) -> Response {
    match error {
        EditError::Invalid(code, message) => {
            err_resp(StatusCode::UNPROCESSABLE_ENTITY, code, message)
        }
        EditError::NotFound => err_resp(StatusCode::NOT_FOUND, "not_found", "not found"),
        EditError::Conflict(code) => err_resp(StatusCode::CONFLICT, code, code.replace('_', " ")),
        EditError::Internal(error) => internal(error),
    }
}

/// Run `then` with the bot, or answer 404.
fn with_bot(state: &AppState, id: &str, then: impl FnOnce(BotRecord) -> Response) -> Response {
    match state.db.get_bot(id) {
        Ok(Some(bot)) => then(bot),
        Ok(None) => err_resp(StatusCode::NOT_FOUND, "bot_not_found", "bot not found"),
        Err(error) => internal(error),
    }
}

async fn get_context(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    with_bot(&state, &id, |bot| match edit::view(&state, &bot) {
        Ok(view) => Json(view).into_response(),
        Err(error) => internal(error),
    })
}

async fn start_update(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    with_bot(&state, &id, |bot| {
        if !bot.context_enabled {
            return err_resp(
                StatusCode::CONFLICT,
                "context_disabled",
                "Bot Context is off",
            );
        }
        let over_soft_target = state
            .db
            .context_state(&bot.id)
            .is_ok_and(|at| at.built)
            && state
                .db
                .context_items(&bot.id)
                .is_ok_and(|items| {
                    crate::bot_context::render(&items).chars().count()
                        > crate::bot_context_review::SOFT_TARGET_CHARS
                });
        if (crate::bot_context_update::pending_messages(&state, &bot) > 0 || over_soft_target)
            && crate::utility_choice::missing_for(&state, &bot)
        {
            return crate::utility_choice::needed(&state, &[bot.session_id]).into_response();
        }
        if crate::bot_context_update::try_spawn_update(&state, &bot.id, "manual").is_none() {
            return err_resp(StatusCode::CONFLICT, "already_updating", "already updating");
        }
        (StatusCode::ACCEPTED, Json(json!({ "started": true }))).into_response()
    })
}

async fn add_item(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(fields): Json<ItemFields>,
) -> Response {
    with_bot(&state, &id, |bot| {
        let fields = ItemFields {
            status: None,
            ..fields
        };
        match edit::add(&state, &bot, Editor::User, &fields) {
            Ok(item) => Json(item).into_response(),
            Err(error) => edit_error(error),
        }
    })
}

async fn patch_item(
    State(state): State<AppState>,
    Path((id, item_id)): Path<(String, String)>,
    Json(fields): Json<ItemFields>,
) -> Response {
    with_bot(&state, &id, |bot| {
        match edit::patch(&state, &bot, Editor::User, &item_id, &fields) {
            Ok(item) => Json(item).into_response(),
            Err(error) => edit_error(error),
        }
    })
}

async fn delete_item(
    State(state): State<AppState>,
    Path((id, item_id)): Path<(String, String)>,
) -> Response {
    with_bot(&state, &id, |bot| {
        match edit::delete(&state, &bot, &item_id) {
            Ok(()) => StatusCode::NO_CONTENT.into_response(),
            Err(error) => edit_error(error),
        }
    })
}

#[derive(Debug, Default, Deserialize)]
struct ChangesQuery {
    limit: Option<usize>,
    /// `next_cursor` of the previous page.
    before: Option<String>,
}

async fn list_changes(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(query): Query<ChangesQuery>,
) -> Response {
    with_bot(&state, &id, |bot| {
        let limit = query.limit.unwrap_or(DEFAULT_CHANGES).min(MAX_CHANGES);
        match state
            .db
            .context_changes_page(&bot.id, query.before.as_deref(), limit)
        {
            Ok(Some((changes, more))) => {
                let next = changes.last().filter(|_| more).map(|c| c.id.clone());
                Json(json!({ "changes": changes, "next_cursor": next })).into_response()
            }
            Ok(None) => err_resp(StatusCode::BAD_REQUEST, "bad_cursor", "unknown history cursor"),
            Err(error) => internal(error),
        }
    })
}

async fn undo_change(
    State(state): State<AppState>,
    Path((id, change_id)): Path<(String, String)>,
) -> Response {
    with_bot(&state, &id, |bot| {
        match edit::undo(&state, &bot, &change_id) {
            Ok(()) => StatusCode::NO_CONTENT.into_response(),
            Err(error) => edit_error(error),
        }
    })
}

pub(crate) fn router() -> Router<AppState> {
    Router::new()
        .route("/api/bots/{id}/context", get(get_context))
        .route("/api/bots/{id}/context/update", post(start_update))
        .route("/api/bots/{id}/context/items", post(add_item))
        .route(
            "/api/bots/{id}/context/items/{item_id}",
            patch(patch_item).delete(delete_item),
        )
        .route("/api/bots/{id}/context/changes", get(list_changes))
        .route(
            "/api/bots/{id}/context/changes/{change_id}/undo",
            post(undo_change),
        )
}
