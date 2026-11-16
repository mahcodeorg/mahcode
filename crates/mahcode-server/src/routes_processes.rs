//! Background process REST routes (legacy `/api` namespace, same auth rules
//! as `/api/sessions`). Errors are `{"error": "<message>"}`.
//!
//! - `GET  /api/sessions/{id}/processes` → `[BackgroundProcess]`, newest first
//! - `GET  /api/processes/{id}/log?tail_bytes=65536` → `{"text", "truncated"}`
//! - `POST /api/processes/{id}/kill` → `BackgroundProcess` | 404 | 409

use axum::Router;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Json, Response};
use axum::routing::{get, post};
use mahcode_core::{BackgroundProcess, ProcessHost};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::AppState;
use crate::error::ServerError;
use crate::routes::parse_session_id;

/// Default number of log bytes returned by the log endpoint.
pub const DEFAULT_LOG_TAIL_BYTES: usize = 65_536;
/// Upper bound for `tail_bytes`.
pub const MAX_LOG_TAIL_BYTES: usize = 4 * 1024 * 1024;

/// Routes merged into the main router.
pub(crate) fn process_routes() -> Router<AppState> {
    Router::new()
        .route("/api/sessions/{id}/processes", get(list_processes))
        .route("/api/processes/{id}/log", get(process_log))
        .route("/api/processes/{id}/kill", post(kill_process))
}

fn error(status: StatusCode, message: impl Into<String>) -> Response {
    (status, Json(json!({ "error": message.into() }))).into_response()
}

async fn list_processes(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Vec<BackgroundProcess>>, ServerError> {
    let session_id = parse_session_id(&id)?;
    Ok(Json(state.processes.list(session_id)))
}

#[derive(Deserialize, Default)]
struct LogQuery {
    #[serde(default)]
    tail_bytes: Option<usize>,
}

/// Body of `GET /api/processes/{id}/log`.
#[derive(Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct ProcessLogResponse {
    /// Tail of the log as lossy UTF-8.
    pub text: String,
    /// `true` when earlier bytes of the log were omitted.
    pub truncated: bool,
}

async fn process_log(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(query): Query<LogQuery>,
) -> Response {
    let tail_bytes = query
        .tail_bytes
        .unwrap_or(DEFAULT_LOG_TAIL_BYTES)
        .min(MAX_LOG_TAIL_BYTES);
    let registry = state.processes.clone();
    let lookup = tokio::task::spawn_blocking(move || registry.read_log_tail(&id, tail_bytes));
    match lookup.await {
        Ok(Some((text, truncated))) => Json(ProcessLogResponse { text, truncated }).into_response(),
        Ok(None) => error(StatusCode::NOT_FOUND, "background process not found"),
        Err(join_error) => error(StatusCode::INTERNAL_SERVER_ERROR, join_error.to_string()),
    }
}

async fn kill_process(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    if state.processes.get(&id).is_none() {
        return error(StatusCode::NOT_FOUND, "background process not found");
    }
    match state.processes.kill(&id) {
        Ok(process) => Json(process).into_response(),
        Err(message) => error(StatusCode::CONFLICT, message),
    }
}
