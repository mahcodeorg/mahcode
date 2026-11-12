//! `/api/v1/relay/*` routes (Phase 12 relay design §6.4).
//!
//! Routes that grant access (connect, disconnect, pairing) answer
//! `403 relay_forbidden` to requests dispatched by the relay client.

use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Extension, Json, Router};
use serde::Deserialize;
use serde_json::json;

use crate::relay_client::{RelayCaller, RelayError};
use crate::routes::AppState;

/// Relay routes, merged into the API router.
pub(crate) fn relay_routes() -> Router<AppState> {
    Router::new()
        .route("/api/v1/relay/status", get(status))
        .route("/api/v1/relay/connect", post(connect))
        .route("/api/v1/relay/disconnect", post(disconnect))
        .route("/api/v1/relay/pairings", post(create_pairing))
        .route(
            "/api/v1/relay/pairings/{id}",
            get(pairing_state).delete(cancel_pairing),
        )
        .route("/api/v1/relay/pairings/{id}/decision", post(decide))
        .route("/api/v1/relay/devices", get(list_devices))
        .route(
            "/api/v1/relay/devices/{id}",
            axum::routing::delete(revoke_device),
        )
}

type Caller = Option<Extension<RelayCaller>>;

fn error_body(status: StatusCode, code: &str, message: String) -> Response {
    (status, Json(json!({ "error": code, "message": message }))).into_response()
}

fn forbidden() -> Response {
    error_body(
        StatusCode::FORBIDDEN,
        "relay_forbidden",
        "this operation is not available over the relay".into(),
    )
}

impl IntoResponse for RelayError {
    fn into_response(self) -> Response {
        let message = self.to_string();
        match self {
            Self::BadRequest(_) => error_body(StatusCode::BAD_REQUEST, "bad_request", message),
            Self::NotConfigured => {
                error_body(StatusCode::CONFLICT, "relay_not_configured", message)
            }
            Self::Offline => error_body(StatusCode::CONFLICT, "relay_offline", message),
            Self::NotFound => error_body(StatusCode::NOT_FOUND, "not_found", message),
            Self::Forbidden => error_body(StatusCode::FORBIDDEN, "forbidden", message),
            Self::SasMismatch(attempts_left) => (
                StatusCode::UNPROCESSABLE_ENTITY,
                Json(json!({ "error": "sas_mismatch", "attempts_left": attempts_left })),
            )
                .into_response(),
            Self::WrongState(state) => (
                StatusCode::CONFLICT,
                Json(json!({ "error": "wrong_state", "state": state })),
            )
                .into_response(),
            Self::Upstream(_) => error_body(StatusCode::BAD_GATEWAY, "relay_upstream", message),
            Self::Internal(_) => {
                tracing::warn!(%message, "relay: internal error");
                error_body(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "internal",
                    "internal error".into(),
                )
            }
        }
    }
}

async fn status(State(state): State<AppState>) -> Response {
    Json(state.relay.status_json()).into_response()
}

#[derive(Deserialize)]
struct ConnectBody {
    relay_url: String,
    enroll_token: String,
    #[serde(default)]
    name: String,
}

async fn connect(
    State(state): State<AppState>,
    caller: Caller,
    Json(body): Json<ConnectBody>,
) -> Response {
    if caller.is_some() {
        return forbidden();
    }
    match state
        .relay
        .connect(&body.relay_url, &body.enroll_token, &body.name)
        .await
    {
        Ok(()) => Json(state.relay.status_json()).into_response(),
        Err(error) => error.into_response(),
    }
}

#[derive(Deserialize, Default)]
struct DisconnectBody {
    #[serde(default)]
    forget: bool,
}

async fn disconnect(
    State(state): State<AppState>,
    caller: Caller,
    body: Option<Json<DisconnectBody>>,
) -> Response {
    if caller.is_some() {
        return forbidden();
    }
    let forget = body.map(|Json(body)| body.forget).unwrap_or_default();
    match state.relay.disconnect(forget).await {
        Ok(()) => Json(state.relay.status_json()).into_response(),
        Err(error) => error.into_response(),
    }
}

async fn create_pairing(State(state): State<AppState>, caller: Caller) -> Response {
    if caller.is_some() {
        return forbidden();
    }
    match state.relay.create_pairing().await {
        Ok(body) => (StatusCode::CREATED, Json(body)).into_response(),
        Err(error) => error.into_response(),
    }
}

#[derive(Deserialize)]
struct WaitQuery {
    #[serde(default)]
    wait: u64,
}

async fn pairing_state(
    State(state): State<AppState>,
    caller: Caller,
    Path(id): Path<String>,
    Query(query): Query<WaitQuery>,
) -> Response {
    if caller.is_some() {
        return forbidden();
    }
    match state.relay.pairing_state(&id, query.wait).await {
        Ok(body) => Json(body).into_response(),
        Err(error) => error.into_response(),
    }
}

#[derive(Deserialize)]
struct DecisionBody {
    approve_key: String,
    approve: bool,
    #[serde(default)]
    sas: Option<String>,
}

async fn decide(
    State(state): State<AppState>,
    caller: Caller,
    Path(id): Path<String>,
    Json(body): Json<DecisionBody>,
) -> Response {
    if caller.is_some() {
        return forbidden();
    }
    let result = state
        .relay
        .decide_pairing(&id, &body.approve_key, body.approve, body.sas.as_deref())
        .await;
    match result {
        Ok(body) => Json(body).into_response(),
        Err(error) => error.into_response(),
    }
}

async fn cancel_pairing(
    State(state): State<AppState>,
    caller: Caller,
    Path(id): Path<String>,
) -> Response {
    if caller.is_some() {
        return forbidden();
    }
    match state.relay.cancel_pairing(&id).await {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(error) => error.into_response(),
    }
}

async fn list_devices(State(state): State<AppState>, caller: Caller) -> Response {
    let current = caller
        .as_ref()
        .map(|Extension(caller)| caller.device_id.as_str());
    match state.relay.list_devices(current) {
        Ok(devices) => Json(devices).into_response(),
        Err(error) => error.into_response(),
    }
}

async fn revoke_device(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    match state.relay.revoke_device(&id).await {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(error) => error.into_response(),
    }
}
