//! Push gateway of the relay (`/v1/push`). The store keys live here only; a
//! daemon sends tokens, a kind, an opaque session id and a title per device.

use std::collections::HashSet;
use std::net::SocketAddr;
use std::sync::{Arc, OnceLock};
use std::time::Instant;

use axum::Json;
use axum::body::Bytes;
use axum::extract::{ConnectInfo, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use futures_util::future::join_all;
use serde_json::json;

use super::RelayState;
use super::http::{error, throttled};
use super::push_apns::{ApnsClient, ApnsConfig};
use super::push_fcm::{FcmClient, FcmConfig};
use super::tunnel::authenticate_machine;
use crate::push_types::{
    MAX_DEVICES_PER_REQUEST, MAX_TITLE_CHARS, PLAIN_TITLE, PushKind, PushPlatform, PushStatus,
    RelayPushCapabilities, RelayPushDevice, RelayPushRequest, RelayPushResponse, RelayPushResult,
    valid_app_id, valid_device_id, valid_session_id, valid_token,
};
use crate::relay_proto::ids::sha256_hex;

/// Largest `/v1/push` body.
pub const MAX_PUSH_BODY: usize = 96 * 1024;
const DEFAULT_APP_IDS: &str = "dev.mahcode.app,dev.mahcode.native";

/// What all devices of one request share.
pub struct Notice<'a> {
    pub kind: PushKind,
    pub session_id: &'a str,
    /// The authenticated machine, never taken from the request body.
    pub machine_id: &'a str,
}

impl Notice<'_> {
    /// Newer news of the same kind about a session replaces the older one.
    pub(super) fn collapse_id(&self) -> String {
        match self.session_id {
            "" => self.kind.as_str().to_string(),
            session => format!("{session}-{}", self.kind.as_str()),
        }
    }
}

/// The configured push services.
#[derive(Clone)]
pub struct PushGateway {
    apns: Option<Arc<ApnsClient>>,
    fcm: Option<Arc<FcmClient>>,
    app_ids: Arc<HashSet<String>>,
}

#[derive(Clone)]
struct Keys {
    apns: Option<ApnsConfig>,
    fcm: Option<FcmConfig>,
}

static PRELOADED: OnceLock<Keys> = OnceLock::new();

fn read_keys() -> Keys {
    Keys {
        apns: ApnsConfig::from_env(),
        fcm: FcmConfig::from_env(),
    }
}

/// Read the key files now, while still allowed to (see
/// [`super::config::preload_enroll_token`]).
pub fn preload_keys() {
    let _ = PRELOADED.set(read_keys());
}

fn parse_app_ids(raw: &str) -> HashSet<String> {
    raw.split(',')
        .map(str::trim)
        .filter(|id| !id.is_empty())
        .map(str::to_string)
        .collect()
}

impl PushGateway {
    /// Keys from `MAHCODE_APNS_*` / `MAHCODE_FCM_SERVICE_ACCOUNT_FILE`, app
    /// ids from `MAHCODE_PUSH_APP_IDS`. Each service is optional.
    pub fn from_env() -> Self {
        let keys = PRELOADED.get().cloned().unwrap_or_else(read_keys);
        let apns = keys.apns.and_then(|config| match ApnsClient::new(config) {
            Ok(client) => Some(Arc::new(client)),
            Err(error) => {
                tracing::warn!(%error, "relay push: APNs is off");
                None
            }
        });
        let fcm = keys.fcm.and_then(|config| match FcmClient::new(config) {
            Ok(client) => Some(Arc::new(client)),
            Err(error) => {
                tracing::warn!(%error, "relay push: FCM is off");
                None
            }
        });
        let app_ids = std::env::var("MAHCODE_PUSH_APP_IDS")
            .ok()
            .filter(|raw| !raw.trim().is_empty())
            .unwrap_or_else(|| DEFAULT_APP_IDS.to_string());
        Self::new(apns, fcm, &app_ids)
    }

    pub fn new(apns: Option<Arc<ApnsClient>>, fcm: Option<Arc<FcmClient>>, app_ids: &str) -> Self {
        Self {
            apns,
            fcm,
            app_ids: Arc::new(parse_app_ids(app_ids)),
        }
    }

    pub fn capabilities(&self) -> RelayPushCapabilities {
        RelayPushCapabilities {
            apns: self.apns.is_some(),
            fcm: self.fcm.is_some(),
        }
    }

    async fn deliver(&self, device: &RelayPushDevice, notice: &Notice<'_>) -> RelayPushResult {
        let refuse = |reason| result(&device.id, PushStatus::Failed, Some(reason));
        if !valid_token(device.platform, &device.token) {
            return refuse("bad_token_format");
        }
        if !valid_app_id(&device.app_id) || !self.app_ids.contains(&device.app_id) {
            return refuse("app_id_not_allowed");
        }
        match (device.platform, &self.apns, &self.fcm) {
            (PushPlatform::Apns, Some(apns), _) => apns.send(device, notice).await,
            (PushPlatform::Fcm, _, Some(fcm)) => fcm.send(device, notice).await,
            (PushPlatform::Apns, None, _) => result(
                &device.id,
                PushStatus::Unconfigured,
                Some("apns_not_configured"),
            ),
            (PushPlatform::Fcm, _, None) => result(
                &device.id,
                PushStatus::Unconfigured,
                Some("fcm_not_configured"),
            ),
        }
    }
}

pub(super) fn result(id: &str, status: PushStatus, reason: Option<&str>) -> RelayPushResult {
    RelayPushResult {
        id: id.to_string(),
        status,
        reason: reason.map(str::to_string),
        environment: None,
    }
}

/// A push service's error code, safe to log and pass on.
pub(super) fn safe_reason(raw: Option<&str>) -> String {
    let code: String = raw
        .unwrap_or_default()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_')
        .take(64)
        .collect();
    if code.is_empty() {
        "unknown".to_string()
    } else {
        code
    }
}

/// A daemon's title without control characters.
fn clean_title(raw: &str) -> String {
    let clean: String = raw.chars().filter(|c| !c.is_control()).collect();
    if clean.trim().is_empty() {
        PLAIN_TITLE.to_string()
    } else {
        clean
    }
}

fn admit_machine(
    state: &RelayState,
    peer: SocketAddr,
    headers: &HeaderMap,
) -> Result<String, Box<Response>> {
    let key = state.client_key(peer, headers);
    let now = Instant::now();
    if let Some(remaining) = state.throttle.blocked_for(key, now) {
        return Err(Box::new(throttled(remaining.as_secs())));
    }
    authenticate_machine(state, headers).ok_or_else(|| {
        if state.throttle.record_failure(key, now).is_some() {
            tracing::warn!(client = %key, "relay: blocking client after failed push auth");
        }
        Box::new(error(StatusCode::UNAUTHORIZED, "unauthorized"))
    })
}

/// `GET /v1/push` (machine credential): which services can be used.
pub async fn capabilities_handler(
    State(state): State<RelayState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
) -> Response {
    match admit_machine(&state, peer, &headers) {
        Ok(_) => Json(state.push.capabilities()).into_response(),
        Err(response) => *response,
    }
}

/// `POST /v1/push` (machine credential).
pub async fn push_handler(
    State(state): State<RelayState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let machine_id = match admit_machine(&state, peer, &headers) {
        Ok(machine_id) => machine_id,
        Err(response) => return *response,
    };
    let capabilities = state.push.capabilities();
    if !capabilities.apns && !capabilities.fcm {
        return error(StatusCode::SERVICE_UNAVAILABLE, "push_not_configured");
    }
    let Ok(request) = serde_json::from_slice::<RelayPushRequest>(&body) else {
        return error(StatusCode::BAD_REQUEST, "bad_request");
    };
    let count = request.devices.len();
    if count == 0 || count > MAX_DEVICES_PER_REQUEST {
        return error(StatusCode::BAD_REQUEST, "invalid_device_count");
    }
    // Only a test is about no session.
    let session_ok = match request.session_id.as_str() {
        "" => request.kind == PushKind::Test,
        id => valid_session_id(id),
    };
    let well_formed = session_ok
        && request.devices.iter().all(|device| {
            valid_device_id(&device.id) && device.title.chars().count() <= MAX_TITLE_CHARS
        });
    if !well_formed {
        return error(StatusCode::BAD_REQUEST, "invalid_field");
    }
    let devices: Vec<RelayPushDevice> = request
        .devices
        .iter()
        .map(|device| RelayPushDevice {
            title: clean_title(&device.title),
            ..device.clone()
        })
        .collect();
    let tokens: Vec<String> = request
        .devices
        .iter()
        .map(|device| sha256_hex(&device.token))
        .collect();
    if let Err(retry_after) = state
        .push_limiter
        .admit(&machine_id, &tokens, Instant::now())
    {
        return (
            StatusCode::TOO_MANY_REQUESTS,
            [(header::RETRY_AFTER, retry_after.to_string())],
            Json(json!({ "error": "rate_limited" })),
        )
            .into_response();
    }
    let notice = Notice {
        kind: request.kind,
        session_id: &request.session_id,
        machine_id: &machine_id,
    };
    let results = join_all(
        devices
            .iter()
            .map(|device| state.push.deliver(device, &notice)),
    )
    .await;
    Json(RelayPushResponse { results }).into_response()
}

#[cfg(test)]
#[path = "push_tests.rs"]
mod push_tests;
