//! HTTP routes for synced UI state and per-workspace layouts (§4.7).

use axum::Json;
use axum::Router;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::AppState;
use crate::db_layouts::validate_layout_json;
use crate::error::ServerError;

#[derive(Debug, Deserialize)]
pub struct PutUiStateRequest {
    pub base_revision: u64,
    pub patch: Value,
}

#[derive(Debug, Deserialize)]
pub struct PutLayoutRequest {
    pub base_revision: u64,
    pub layout: Value,
}

fn error_response(status: StatusCode, code: &str, message: Option<String>) -> Response {
    let body = match message {
        Some(msg) => json!({ "error": code, "message": msg }),
        None => json!({ "error": code }),
    };
    (status, Json(body)).into_response()
}

pub async fn get_ui_state(State(state): State<AppState>) -> Response {
    match state.db.get_ui_state() {
        Ok(doc) => (StatusCode::OK, Json(doc)).into_response(),
        Err(err) => error_response(StatusCode::INTERNAL_SERVER_ERROR, "internal_error", Some(err.to_string())),
    }
}

pub async fn put_ui_state(
    State(state): State<AppState>,
    Json(req): Json<PutUiStateRequest>,
) -> Response {
    match state.db.put_ui_state(req.base_revision, &req.patch) {
        Ok(Ok(updated)) => {
            crate::workspace_events::publish_ui_state_changed(&state, &updated);
            (StatusCode::OK, Json(updated)).into_response()
        }
        Ok(Err(current)) => (
            StatusCode::CONFLICT,
            Json(json!({ "error": "revision_conflict", "current": current })),
        )
            .into_response(),
        Err(ServerError::BadRequest(msg)) => {
            error_response(StatusCode::UNPROCESSABLE_ENTITY, "invalid_ui_state", Some(msg))
        }
        Err(err) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            "internal_error",
            Some(err.to_string()),
        ),
    }
}

pub async fn get_workspace_layout(
    State(state): State<AppState>,
    Path(workspace_id): Path<String>,
) -> Response {
    match state.db.get_workspace(&workspace_id) {
        Ok(Some(_)) => {}
        Ok(None) => return error_response(StatusCode::NOT_FOUND, "workspace_not_found", None),
        Err(err) => {
            return error_response(
                StatusCode::INTERNAL_SERVER_ERROR,
                "internal_error",
                Some(err.to_string()),
            );
        }
    }
    match state.db.get_workspace_layout(&workspace_id) {
        Ok(doc) => (StatusCode::OK, Json(doc)).into_response(),
        Err(err) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            "internal_error",
            Some(err.to_string()),
        ),
    }
}

pub async fn put_workspace_layout(
    State(state): State<AppState>,
    Path(workspace_id): Path<String>,
    Json(req): Json<PutLayoutRequest>,
) -> Response {
    match state.db.get_workspace(&workspace_id) {
        Ok(Some(_)) => {}
        Ok(None) => return error_response(StatusCode::NOT_FOUND, "workspace_not_found", None),
        Err(err) => {
            return error_response(
                StatusCode::INTERNAL_SERVER_ERROR,
                "internal_error",
                Some(err.to_string()),
            );
        }
    }
    let encoded = match validate_layout_json(&req.layout) {
        Ok(encoded) => encoded,
        Err(msg) => {
            return error_response(StatusCode::UNPROCESSABLE_ENTITY, "invalid_layout", Some(msg));
        }
    };
    match state
        .db
        .put_workspace_layout(&workspace_id, req.base_revision, &encoded, &req.layout)
    {
        Ok(Ok(updated)) => {
            crate::workspace_events::publish_layout_changed(&state, &updated);
            (StatusCode::OK, Json(updated)).into_response()
        }
        Ok(Err(current)) => (
            StatusCode::CONFLICT,
            Json(json!({ "error": "revision_conflict", "current": current })),
        )
            .into_response(),
        Err(err) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            "internal_error",
            Some(err.to_string()),
        ),
    }
}

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/ui-state", get(get_ui_state).put(put_ui_state))
        .route(
            "/api/workspaces/{id}/layout",
            get(get_workspace_layout).put(put_workspace_layout),
        )
}
