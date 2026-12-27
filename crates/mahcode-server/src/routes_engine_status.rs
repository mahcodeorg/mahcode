//! `/api/models/engines`: whether each CLI engine is signed in, for the model
//! picker, plus one-click install + sign-in (`/api/models/engines/{id}/connect`).
//! Statuses and login commands only, no account details.

use axum::extract::{Path, State};
use axum::routing::{get, post};
use axum::{Json, Router};

use crate::AppState;
use crate::engine_connect::{self, ConnectView};
use crate::engine_status::{STATUSES, View, is_installed, refresh_if_stale, run_check};
use crate::error::ServerError;

pub(crate) fn engine_status_routes() -> Router<AppState> {
    Router::new()
        .route("/api/models/engines", get(read))
        .route("/api/models/engines/check", post(check))
        .route(
            "/api/models/engines/{id}/connect",
            get(connect_status).post(connect_start),
        )
        .route("/api/models/engines/{id}/connect/code", post(connect_code))
}

/// The last known statuses, at once.
async fn read(State(state): State<AppState>) -> Json<View> {
    refresh_if_stale(&state);
    Json(STATUSES.view(is_installed))
}

/// "Check again": check now and answer with the result.
async fn check(State(state): State<AppState>) -> Json<View> {
    run_check(&state, STATUSES.begin()).await;
    Json(STATUSES.view(is_installed))
}

/// Starts one-click install (if missing) + interactive sign-in for an engine.
async fn connect_start(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<ConnectView>, ServerError> {
    Ok(Json(engine_connect::start(state, &id)?))
}

#[derive(serde::Deserialize)]
struct PastedCode {
    code: String,
}

/// Passes the code from the provider's sign-in page to the waiting CLI.
async fn connect_code(
    Path(id): Path<String>,
    Json(body): Json<PastedCode>,
) -> Result<Json<ConnectView>, ServerError> {
    Ok(Json(engine_connect::submit_code(&id, &body.code)?))
}

/// Current progress of a running one-click connect job for an engine.
async fn connect_status(Path(id): Path<String>) -> Result<Json<ConnectView>, ServerError> {
    Ok(Json(engine_connect::status(&id)?))
}
