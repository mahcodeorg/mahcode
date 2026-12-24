//! `/api/v1/telegram/*` settings routes. Every route answers with the status
//! object; none returns the token.
//!
//! As with the relay routes, operations that grant access (setting or removing
//! the token, creating a linking code, switching the bot on) answer
//! `403 relay_forbidden` to relay clients.

use axum::extract::Path;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post, put};
use axum::{Extension, Json, Router};
use serde_json::{Value, json};

use super::{TelegramError, TelegramHandle};
use crate::relay_client::RelayCaller;
use crate::routes::AppState;

pub(crate) fn telegram_routes() -> Router<AppState> {
    Router::new()
        .route("/api/v1/telegram/status", get(status))
        .route("/api/v1/telegram/connect", post(connect))
        .route("/api/v1/telegram/disconnect", post(disconnect))
        .route("/api/v1/telegram/link-code", post(link_code))
        .route("/api/v1/telegram/links/{user_id}", delete(unlink))
        .route("/api/v1/telegram/test", post(test_message))
        .route("/api/v1/telegram/enabled", put(enabled))
        .merge(super::routes_personal::personal_routes())
}

pub(super) type Handle = Option<Extension<TelegramHandle>>;
pub(super) type Caller = Option<Extension<RelayCaller>>;

pub(super) fn error_body(status: StatusCode, code: &str, message: String) -> Response {
    (status, Json(json!({ "error": code, "message": message }))).into_response()
}

pub(super) fn forbidden() -> Response {
    error_body(
        StatusCode::FORBIDDEN,
        "relay_forbidden",
        "this operation is not available over the relay".into(),
    )
}

impl IntoResponse for TelegramError {
    fn into_response(self) -> Response {
        let (status, code) = match &self {
            Self::Unavailable => (StatusCode::SERVICE_UNAVAILABLE, "telegram_unavailable"),
            Self::MalformedToken | Self::BadToken => (StatusCode::BAD_REQUEST, "bad_token"),
            Self::NotConnected => (StatusCode::CONFLICT, "not_connected"),
            Self::NotLinked => (StatusCode::CONFLICT, "not_linked"),
            Self::AlreadyLinked => (StatusCode::CONFLICT, "already_linked"),
            Self::Disabled => (StatusCode::CONFLICT, "disabled"),
            Self::SameToken(_) => (StatusCode::CONFLICT, "same_token"),
            Self::NoSuchBot => (StatusCode::NOT_FOUND, "no_such_bot"),
            Self::BotPaired => (StatusCode::CONFLICT, "bot_paired"),
            Self::Upstream(_) => (StatusCode::BAD_GATEWAY, "telegram_upstream"),
            Self::Storage(_) => (StatusCode::INTERNAL_SERVER_ERROR, "internal"),
        };
        error_body(status, code, self.to_string())
    }
}

fn reply(handle: &TelegramHandle, caller: &Caller, result: Result<(), TelegramError>) -> Response {
    match result {
        Ok(()) => Json(handle.status_json(caller.is_none())).into_response(),
        Err(error) => error.into_response(),
    }
}

pub(super) fn required(handle: Handle) -> Result<TelegramHandle, TelegramError> {
    handle
        .map(|Extension(handle)| handle)
        .ok_or(TelegramError::Unavailable)
}

async fn status(handle: Handle, caller: Caller) -> Response {
    match required(handle) {
        Ok(handle) => reply(&handle, &caller, Ok(())),
        Err(error) => error.into_response(),
    }
}

// The body is read as a bare value so a type error cannot echo the token.
async fn connect(handle: Handle, caller: Caller, Json(body): Json<Value>) -> Response {
    if caller.is_some() {
        return forbidden();
    }
    match required(handle) {
        Ok(handle) => {
            let token = body
                .get("token")
                .and_then(Value::as_str)
                .unwrap_or_default();
            let result = handle.connect(token).await;
            reply(&handle, &caller, result)
        }
        Err(error) => error.into_response(),
    }
}

async fn disconnect(handle: Handle, caller: Caller) -> Response {
    if caller.is_some() {
        return forbidden();
    }
    match required(handle) {
        Ok(handle) => {
            let result = handle.disconnect().await;
            reply(&handle, &caller, result)
        }
        Err(error) => error.into_response(),
    }
}

async fn link_code(handle: Handle, caller: Caller) -> Response {
    if caller.is_some() {
        return forbidden();
    }
    match required(handle) {
        Ok(handle) => {
            let result = handle.renew_code();
            reply(&handle, &caller, result)
        }
        Err(error) => error.into_response(),
    }
}

// Revoking is allowed over the relay, like revoking a paired device.
async fn unlink(handle: Handle, caller: Caller, Path(user_id): Path<i64>) -> Response {
    match required(handle) {
        Ok(handle) => {
            let result = handle.unlink(user_id);
            reply(&handle, &caller, result)
        }
        Err(error) => error.into_response(),
    }
}

async fn test_message(handle: Handle, caller: Caller) -> Response {
    match required(handle) {
        Ok(handle) => {
            let result = handle.send_test().await;
            reply(&handle, &caller, result)
        }
        Err(error) => error.into_response(),
    }
}

async fn enabled(handle: Handle, caller: Caller, Json(body): Json<Value>) -> Response {
    let Some(enabled) = body.get("enabled").and_then(Value::as_bool) else {
        return error_body(
            StatusCode::BAD_REQUEST,
            "bad_request",
            "`enabled` must be true or false".into(),
        );
    };
    // Switching off is revoking; switching on grants access again.
    if caller.is_some() && enabled {
        return forbidden();
    }
    match required(handle) {
        Ok(handle) => {
            let result = handle.set_enabled(enabled).await;
            reply(&handle, &caller, result)
        }
        Err(error) => error.into_response(),
    }
}
