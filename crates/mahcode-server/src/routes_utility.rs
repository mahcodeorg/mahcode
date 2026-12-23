//! The setting for how many utility model calls run at once.

use axum::extract::State;
use axum::routing::get;
use axum::{Json, Router};
use serde::{Deserialize, Serialize};

use crate::AppState;
use crate::error::ServerError;
use crate::utility_model::{saved_concurrency, set_concurrency};

#[derive(Debug, Deserialize, Serialize)]
pub(crate) struct UtilityConcurrency {
    pub limit: usize,
}

pub(crate) fn utility_routes() -> Router<AppState> {
    Router::new().route(
        "/api/utility/concurrency",
        get(read_concurrency).put(write_concurrency),
    )
}

async fn read_concurrency(State(state): State<AppState>) -> Json<UtilityConcurrency> {
    Json(UtilityConcurrency {
        limit: saved_concurrency(&state),
    })
}

async fn write_concurrency(
    State(state): State<AppState>,
    Json(payload): Json<UtilityConcurrency>,
) -> Result<Json<UtilityConcurrency>, ServerError> {
    set_concurrency(&state, payload.limit)?;
    Ok(Json(payload))
}
