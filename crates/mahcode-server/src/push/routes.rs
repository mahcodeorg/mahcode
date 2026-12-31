//! `/api/push`: registration of devices.

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, patch, post};
use axum::{Extension, Json, Router};
use mahcode_core::SessionId;
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

use super::db::{DeviceKind, PushDeviceView, PushRegistration};
use super::delivery::{availability, deliver};
use crate::AppState;
use crate::push_types::{
    PushEnvironment, PushKind, PushPlatform, PushStatus, valid_app_id, valid_token,
};
use crate::relay_client::RelayCaller;

pub(crate) fn router() -> Router<AppState> {
    Router::new()
        .route("/api/push", get(overview))
        .route("/api/push/devices", post(register))
        .route("/api/push/devices/{id}", patch(change).delete(remove))
        .route("/api/push/devices/{id}/test", post(test))
}

fn error(status: StatusCode, code: &str, message: &str) -> Response {
    (status, Json(json!({ "error": code, "message": message }))).into_response()
}

fn not_found() -> Response {
    error(StatusCode::NOT_FOUND, "not_found", "push device not found")
}

fn internal(cause: crate::ServerError) -> Response {
    tracing::warn!(error = %cause, "push: database error");
    error(
        StatusCode::INTERNAL_SERVER_ERROR,
        "internal_error",
        "internal error",
    )
}

async fn overview(State(state): State<AppState>) -> Response {
    let devices = match state.db.push_devices() {
        Ok(rows) => rows
            .into_iter()
            .map(PushDeviceView::from)
            .collect::<Vec<_>>(),
        Err(cause) => return internal(cause),
    };
    let availability = availability(&state.relay).await;
    Json(json!({
        "available": availability.reason().is_none(),
        "reason": availability.reason(),
        "devices": devices,
    }))
    .into_response()
}

#[derive(Deserialize)]
struct RegisterBody {
    platform: PushPlatform,
    token: String,
    app_id: String,
    environment: PushEnvironment,
    #[serde(default)]
    device_name: Option<String>,
    #[serde(default)]
    include_title: Option<bool>,
    #[serde(default)]
    kinds: Option<Vec<DeviceKind>>,
}

async fn register(
    State(state): State<AppState>,
    caller: Option<Extension<RelayCaller>>,
    Json(body): Json<RegisterBody>,
) -> Response {
    if !valid_token(body.platform, &body.token) {
        return error(
            StatusCode::BAD_REQUEST,
            "invalid_token",
            "not a token of this platform",
        );
    }
    if !valid_app_id(&body.app_id) {
        return error(StatusCode::BAD_REQUEST, "invalid_app_id", "invalid app_id");
    }
    let name = body
        .device_name
        .as_deref()
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .map(crate::relay_proto::pairing::sanitize_device_name);
    let stored = state.db.register_push_device(PushRegistration {
        platform: body.platform,
        token: &body.token,
        app_id: &body.app_id,
        environment: body.environment,
        device_name: name.as_deref(),
        include_title: body.include_title,
        kinds: body.kinds.as_deref(),
        relay_device_id: caller.as_ref().map(|Extension(c)| c.device_id.as_str()),
    });
    match stored {
        Ok(row) => {
            tracing::info!(device_id = %row.id, platform = row.platform.as_str(), "push: registered a device");
            Json(PushDeviceView::from(row)).into_response()
        }
        Err(cause) => internal(cause),
    }
}

#[derive(Deserialize)]
struct ChangeBody {
    #[serde(default)]
    include_title: Option<bool>,
    #[serde(default)]
    kinds: Option<Vec<DeviceKind>>,
}

async fn change(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(body): Json<ChangeBody>,
) -> Response {
    match state
        .db
        .update_push_device(&id, body.include_title, body.kinds.as_deref())
    {
        Ok(Some(row)) => Json(PushDeviceView::from(row)).into_response(),
        Ok(None) => not_found(),
        Err(cause) => internal(cause),
    }
}

async fn remove(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    match state.db.delete_push_device(&id) {
        Ok(true) => StatusCode::NO_CONTENT.into_response(),
        Ok(false) => not_found(),
        Err(cause) => internal(cause),
    }
}

async fn test(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    let device = match state.db.push_device(&id) {
        Ok(Some(device)) => device,
        Ok(None) => return not_found(),
        Err(cause) => return internal(cause),
    };
    // No such session, so a tap just opens the app.
    let nowhere = SessionId(Uuid::nil());
    let outcome = deliver(&state, PushKind::TurnFinished, nowhere, &[device]).await;
    let (status, reason) = match outcome {
        Ok(results) => match results.into_iter().next() {
            Some(result) => (result.status, result.reason),
            None => (PushStatus::Failed, Some("relay_bad_response".to_string())),
        },
        Err((status, reason)) => (status, Some(reason.to_string())),
    };
    match reason {
        Some(reason) => Json(json!({ "status": status, "reason": reason })),
        None => Json(json!({ "status": status })),
    }
    .into_response()
}
