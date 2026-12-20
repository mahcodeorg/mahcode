//! `/api/antigravity/quota-warmup` HTTP routes.

use axum::Router;
use axum::body::Bytes;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Json, Response};
use axum::routing::get;
use serde_json::json;

use crate::AppState;
use crate::antigravity_quota_warmup::{QuotaWarmupSettings, wake_quota_warmup_scheduler};
use crate::error::ServerError;

enum QuotaWarmupError {
    InvalidInput(String),
    Internal(String),
}

impl From<ServerError> for QuotaWarmupError {
    fn from(err: ServerError) -> Self {
        match err {
            ServerError::BadRequest(msg) => Self::InvalidInput(msg),
            other => Self::Internal(other.to_string()),
        }
    }
}

impl IntoResponse for QuotaWarmupError {
    fn into_response(self) -> Response {
        let (status, code, message) = match self {
            Self::InvalidInput(msg) => (StatusCode::BAD_REQUEST, "invalid_input", msg),
            Self::Internal(msg) => (StatusCode::INTERNAL_SERVER_ERROR, "internal", msg),
        };
        (status, Json(json!({ "error": code, "message": message }))).into_response()
    }
}

type ApiResult<T> = Result<T, QuotaWarmupError>;

fn parse_settings(body: &Bytes) -> ApiResult<QuotaWarmupSettings> {
    serde_json::from_slice::<QuotaWarmupSettings>(body)
        .map_err(|err| QuotaWarmupError::InvalidInput(format!("invalid JSON body: {err}")))
}

async fn get_settings(State(state): State<AppState>) -> Json<QuotaWarmupSettings> {
    Json(QuotaWarmupSettings::load(&state.db))
}

async fn put_settings(
    State(state): State<AppState>,
    body: Bytes,
) -> ApiResult<Json<QuotaWarmupSettings>> {
    let settings = parse_settings(&body)?;
    let saved = settings.save(&state.db)?;
    wake_quota_warmup_scheduler();
    Ok(Json(saved))
}

/// Routes for `/api/antigravity/quota-warmup`.
pub(crate) fn quota_warmup_routes() -> Router<AppState> {
    Router::new().route(
        "/api/antigravity/quota-warmup",
        get(get_settings).put(put_settings),
    )
}

#[cfg(test)]
#[path = "routes_quota_warmup_tests.rs"]
mod tests;
