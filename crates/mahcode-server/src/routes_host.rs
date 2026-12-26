//! HTTP routes for daemon host identity (§3.1) and session read state (§3.4).

use axum::Json;
use axum::Router;
use axum::extract::{ConnectInfo, Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use chrono::{SecondsFormat, Utc};
use serde::Serialize;
use serde_json::json;
use std::net::SocketAddr;
use uuid::Uuid;

use mahcode_core::{SessionId, SystemEvent};

use crate::AppState;

pub const HOST_ID_PREF_KEY: &str = "host_id";

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct HostInfo {
    pub id: String,
    pub hostname: String,
    pub platform: &'static str,
    pub version: &'static str,
    pub is_local_request: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SessionReadResponse {
    pub session_id: String,
    pub last_read_at: Option<String>,
    pub unread: bool,
}

pub(crate) fn current_platform() -> &'static str {
    if cfg!(target_os = "macos") {
        "macos"
    } else if cfg!(target_os = "windows") {
        "windows"
    } else {
        "linux"
    }
}

pub(crate) fn read_hostname() -> String {
    for var in ["HOSTNAME", "COMPUTERNAME"] {
        if let Ok(h) = std::env::var(var)
            && !h.trim().is_empty()
        {
            return h.trim().to_string();
        }
    }
    if let Ok(content) = std::fs::read_to_string("/etc/hostname")
        && !content.trim().is_empty()
    {
        return content.trim().to_string();
    }
    "unknown".to_string()
}

pub(crate) fn ensure_host_id(db: &crate::db::Database) -> Result<String, crate::error::ServerError> {
    if let Some(existing) = db.get_preference(HOST_ID_PREF_KEY)?
        && !existing.trim().is_empty()
    {
        return Ok(existing);
    }
    let id = Uuid::new_v4().to_string();
    db.set_preference(HOST_ID_PREF_KEY, &id)?;
    Ok(id)
}

pub(crate) fn is_loopback_request(peer: Option<SocketAddr>, headers: &HeaderMap) -> bool {
    let has_forwarded = headers.contains_key("x-forwarded-for");
    if let Some(addr) = peer {
        return !has_forwarded && addr.ip().is_loopback();
    }
    if has_forwarded {
        return false;
    }
    headers
        .get("host")
        .and_then(|v| v.to_str().ok())
        .is_some_and(|host| {
            let bare = host.split(':').next().unwrap_or(host);
            bare.eq_ignore_ascii_case("localhost") || bare == "127.0.0.1" || bare == "[::1]"
        })
}

pub async fn get_host(
    State(state): State<AppState>,
    peer: Option<axum::extract::Extension<ConnectInfo<SocketAddr>>>,
    headers: HeaderMap,
) -> Response {
    let id = match ensure_host_id(&state.db) {
        Ok(id) => id,
        Err(err) => {
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "error": "internal_error", "message": err.to_string() })),
            )
                .into_response();
        }
    };
    let info = HostInfo {
        id,
        hostname: read_hostname(),
        platform: current_platform(),
        version: env!("CARGO_PKG_VERSION"),
        is_local_request: is_loopback_request(peer.map(|p| p.0 .0), &headers),
    };
    (StatusCode::OK, Json(info)).into_response()
}

fn invalid_session_response() -> Response {
    (
        StatusCode::BAD_REQUEST,
        Json(json!({ "error": "invalid_session_id" })),
    )
        .into_response()
}

fn parse_session_id(raw: &str) -> Option<SessionId> {
    raw.parse::<SessionId>().ok()
}

/// Broadcast the read state as the database now derives it and return the
/// derived unread flag. `None` (nothing published) if the row cannot be read.
fn publish_read_changed(state: &AppState, session_id: SessionId) -> Option<bool> {
    let record = state.db.get_session(&session_id).ok().flatten()?;
    let _ = state.event_bus.publish(SystemEvent::SessionReadChanged {
        session_id,
        last_read_at: record.last_read_at,
        unread: record.unread,
    });
    Some(record.unread)
}

pub async fn mark_session_read(
    State(state): State<AppState>,
    Path(raw_id): Path<String>,
) -> Response {
    let Some(session_id) = parse_session_id(&raw_id) else {
        return invalid_session_response();
    };
    let now = Utc::now();
    match state.db.set_session_read_at(session_id, Some(now)) {
        Ok(true) => (
            StatusCode::OK,
            Json(SessionReadResponse {
                session_id: session_id.to_string(),
                last_read_at: Some(now.to_rfc3339_opts(SecondsFormat::Millis, true)),
                unread: publish_read_changed(&state, session_id).unwrap_or(false),
            }),
        )
            .into_response(),
        Ok(false) => (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": "session_not_found" })),
        )
            .into_response(),
        Err(err) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": "internal_error", "message": err.to_string() })),
        )
            .into_response(),
    }
}

pub async fn mark_session_unread(
    State(state): State<AppState>,
    Path(raw_id): Path<String>,
) -> Response {
    let Some(session_id) = parse_session_id(&raw_id) else {
        return invalid_session_response();
    };
    match state.db.set_session_read_at(session_id, None) {
        Ok(true) => (
            StatusCode::OK,
            Json(SessionReadResponse {
                session_id: session_id.to_string(),
                last_read_at: None,
                unread: publish_read_changed(&state, session_id).unwrap_or(true),
            }),
        )
            .into_response(),
        Ok(false) => (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": "session_not_found" })),
        )
            .into_response(),
        Err(err) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": "internal_error", "message": err.to_string() })),
        )
            .into_response(),
    }
}

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/host", get(get_host))
        .route(
            "/api/sessions/{id}/read",
            post(mark_session_read).delete(mark_session_unread),
        )
}
