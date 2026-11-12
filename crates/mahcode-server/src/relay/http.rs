//! Plain HTTP endpoints of the relay: health and machine registration.

use std::net::SocketAddr;
use std::time::Instant;

use axum::Json;
use axum::body::Bytes;
use axum::extract::{ConnectInfo, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use serde::Deserialize;
use serde_json::json;

use super::RelayState;
use super::limits::MAX_NAME;
use crate::relay_proto::ids::{constant_time_eq, new_machine_id, new_secret, sha256_hex};

/// `GET /healthz`.
pub async fn healthz() -> &'static str {
    "ok"
}

/// JSON error response.
pub(crate) fn error(status: StatusCode, code: &str) -> Response {
    (status, Json(json!({ "error": code }))).into_response()
}

/// `429` with `Retry-After`.
pub(crate) fn throttled(secs: u64) -> Response {
    (
        StatusCode::TOO_MANY_REQUESTS,
        [(header::RETRY_AFTER, secs.max(1).to_string())],
        Json(json!({ "error": "too_many_auth_failures" })),
    )
        .into_response()
}

/// Bearer credential of a request.
pub(crate) fn bearer(headers: &HeaderMap) -> Option<&str> {
    let value = headers.get(header::AUTHORIZATION)?.to_str().ok()?;
    let (scheme, token) = value.split_once(' ')?;
    scheme.eq_ignore_ascii_case("bearer").then(|| token.trim())
}

#[derive(Deserialize)]
struct RegisterBody {
    name: String,
}

/// `POST /v1/machines` (enroll token).
pub async fn register_machine(
    State(state): State<RelayState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let key = state.client_key(peer, &headers);
    let now = Instant::now();
    if let Some(remaining) = state.throttle.blocked_for(key, now) {
        return throttled(remaining.as_secs());
    }
    let authorized = bearer(&headers).is_some_and(|token| {
        constant_time_eq(token.as_bytes(), state.config.enroll_token.as_bytes())
    });
    if !authorized {
        if state.throttle.record_failure(key, now).is_some() {
            tracing::warn!(client = %key, "relay: blocking client after failed enrollment");
        }
        return error(StatusCode::UNAUTHORIZED, "unauthorized");
    }
    let Ok(request) = serde_json::from_slice::<RegisterBody>(&body) else {
        return error(StatusCode::BAD_REQUEST, "bad_request");
    };
    let name = crate::relay_proto::pairing::sanitize_device_name(&request.name);
    if request.name.chars().count() > MAX_NAME {
        return error(StatusCode::BAD_REQUEST, "name_too_long");
    }
    match state.db.machine_count() {
        Ok(count) if count >= state.config.max_machines => {
            return error(StatusCode::CONFLICT, "machine_limit");
        }
        Ok(_) => {}
        Err(_) => return error(StatusCode::INTERNAL_SERVER_ERROR, "internal"),
    }
    let machine_id = new_machine_id();
    let secret = new_secret();
    if state
        .db
        .insert_machine(&machine_id, &name, &sha256_hex(&secret))
        .is_err()
    {
        return error(StatusCode::INTERNAL_SERVER_ERROR, "internal");
    }
    tracing::info!(%machine_id, "relay: machine registered");
    (
        StatusCode::CREATED,
        Json(json!({ "machine_id": machine_id, "machine_secret": secret })),
    )
        .into_response()
}
