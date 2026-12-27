//! `/api/models/engines`: whether each CLI engine is signed in, for the model
//! picker. Statuses and login commands only, no account details.

use axum::extract::State;
use axum::routing::{get, post};
use axum::{Json, Router};

use crate::AppState;
use crate::engine_status::{STATUSES, View, is_installed, refresh_if_stale, run_check};

pub(crate) fn engine_status_routes() -> Router<AppState> {
    Router::new()
        .route("/api/models/engines", get(read))
        .route("/api/models/engines/check", post(check))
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
