//! `/api/v1/telegram/personal/*`: the personal bots' Telegram bot, invitations
//! and pairings. Every route answers with the status object plus `bots`.
//!
//! Over the relay the token and switching on are refused, as for the system
//! bot; inviting, cancelling and unpairing are allowed, so the phone app can.

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post, put};
use axum::{Json, Router};
use serde_json::Value;

use super::routes::{Caller, Handle, error_body, forbidden, required};
use super::{TelegramError, TelegramHandle};
use crate::routes::AppState;

pub(super) fn personal_routes() -> Router<AppState> {
    Router::new()
        .route("/api/v1/telegram/personal/status", get(status))
        .route("/api/v1/telegram/personal/connect", post(connect))
        .route("/api/v1/telegram/personal/disconnect", post(disconnect))
        .route("/api/v1/telegram/personal/enabled", put(enabled))
        .route(
            "/api/v1/telegram/personal/bots/{bot_id}/invite",
            post(invite).delete(cancel),
        )
        .route(
            "/api/v1/telegram/personal/bots/{bot_id}/pairing",
            delete(unpair),
        )
}

fn reply(
    state: &AppState,
    handle: &TelegramHandle,
    caller: &Caller,
    result: Result<(), TelegramError>,
) -> Response {
    if let Err(error) = result {
        return error.into_response();
    }
    let mut body = handle.status_json(caller.is_none());
    body["bots"] = handle.bots_json(&state.db);
    Json(body).into_response()
}

fn personal(handle: Handle) -> Result<TelegramHandle, TelegramError> {
    required(handle).map(|system| system.personal())
}

async fn status(State(state): State<AppState>, handle: Handle, caller: Caller) -> Response {
    match personal(handle) {
        Ok(handle) => reply(&state, &handle, &caller, Ok(())),
        Err(error) => error.into_response(),
    }
}

async fn connect(
    State(state): State<AppState>,
    handle: Handle,
    caller: Caller,
    Json(body): Json<Value>,
) -> Response {
    if caller.is_some() {
        return forbidden();
    }
    match personal(handle) {
        Ok(handle) => {
            let token = body
                .get("token")
                .and_then(Value::as_str)
                .unwrap_or_default();
            let result = handle.connect(token).await;
            reply(&state, &handle, &caller, result)
        }
        Err(error) => error.into_response(),
    }
}

async fn disconnect(State(state): State<AppState>, handle: Handle, caller: Caller) -> Response {
    if caller.is_some() {
        return forbidden();
    }
    match personal(handle) {
        Ok(handle) => {
            let result = handle.disconnect().await;
            reply(&state, &handle, &caller, result)
        }
        Err(error) => error.into_response(),
    }
}

async fn enabled(
    State(state): State<AppState>,
    handle: Handle,
    caller: Caller,
    Json(body): Json<Value>,
) -> Response {
    let Some(enabled) = body.get("enabled").and_then(Value::as_bool) else {
        return error_body(
            StatusCode::BAD_REQUEST,
            "bad_request",
            "`enabled` must be true or false".into(),
        );
    };
    if caller.is_some() && enabled {
        return forbidden();
    }
    match personal(handle) {
        Ok(handle) => {
            let result = handle.set_enabled(enabled).await;
            reply(&state, &handle, &caller, result)
        }
        Err(error) => error.into_response(),
    }
}

async fn invite(
    State(state): State<AppState>,
    handle: Handle,
    caller: Caller,
    Path(bot_id): Path<String>,
) -> Response {
    match personal(handle) {
        Ok(handle) => {
            let result = handle.invite(&state.db, &bot_id);
            reply(&state, &handle, &caller, result)
        }
        Err(error) => error.into_response(),
    }
}

async fn cancel(
    State(state): State<AppState>,
    handle: Handle,
    caller: Caller,
    Path(bot_id): Path<String>,
) -> Response {
    match personal(handle) {
        Ok(handle) => {
            let result = handle.cancel_invite(&bot_id);
            reply(&state, &handle, &caller, result)
        }
        Err(error) => error.into_response(),
    }
}

async fn unpair(
    State(state): State<AppState>,
    handle: Handle,
    caller: Caller,
    Path(bot_id): Path<String>,
) -> Response {
    match personal(handle) {
        Ok(handle) => {
            let result = handle.unpair(&bot_id);
            reply(&state, &handle, &caller, result)
        }
        Err(error) => error.into_response(),
    }
}
