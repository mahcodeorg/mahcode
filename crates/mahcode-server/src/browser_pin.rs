//! External browser pinning for sessions (REST + MCP).
//!
//! Lets an external orchestrator (for example a Playwright bot running its own
//! Chromium window alongside the user's Chrome) lock a session to a specific
//! connected browser before the first turn, by native-messaging host `pid`,
//! parent Chrome `browser_pid`, and/or `--user-data-dir` profile path.

use std::str::FromStr;

use axum::extract::{Path, State};
use axum::response::Json;
use axum::routing::{get, post};
use axum::Router;
use mahcode_core::SessionId;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::error::ServerError;
use crate::mcp::{ERR_INTERNAL_ERROR, ERR_INVALID_PARAMS, MethodError, require_str};
use crate::routes::{AppState, parse_session_id};

/// Selector identifying a single connected browser instance.
///
/// At least one field must be set; when multiple are set, all must match.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BrowserPinRequest {
    /// Native-messaging host PID (`BrowserInfo.pid`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pid: Option<u32>,
    /// Parent browser process PID (`BrowserInfo.browser_pid`, e.g. Chrome PID).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub browser_pid: Option<u32>,
    /// Chrome `--user-data-dir` profile directory (`BrowserInfo.user_data_dir`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user_data_dir: Option<String>,
    /// Optional per-session allowlist of `browser_*` tools for the direct
    /// (non-LLM) browser API. Kept strictly separate from agent profile `tools`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tools: Option<Vec<String>>,
}

impl BrowserPinRequest {
    pub fn is_empty(&self) -> bool {
        self.pid.is_none()
            && self.browser_pid.is_none()
            && self.user_data_dir.as_deref().map(str::trim).unwrap_or("").is_empty()
    }
}

/// Response returned by `POST /api/sessions/{id}/browser` and `pin_browser`.
#[derive(Clone, Debug, Serialize)]
pub struct PinnedBrowserResponse {
    pub session_id: SessionId,
    pub pin: BrowserPinRequest,
    pub browser: Value,
}

/// Response returned by `GET /api/browsers` and `GET /api/v1/browsers`.
#[derive(Clone, Debug, Serialize)]
pub struct BrowserListResponse {
    pub browsers: Vec<Value>,
}

/// Validated pin ready to be attached to a session id.
#[derive(Clone, Debug)]
pub(crate) struct ValidatedPin {
    pub pin: BrowserPinRequest,
    pub browser: Value,
}

/// Parse an optional `browser` field from MCP arguments (`create_session`).
pub(crate) fn parse_browser_arg(value: &Value) -> Result<BrowserPinRequest, MethodError> {
    let pin: BrowserPinRequest = serde_json::from_value(value.clone()).map_err(|e| {
        (
            ERR_INVALID_PARAMS,
            format!("invalid `browser` selector (expected object with pid, browser_pid, and/or user_data_dir): {e}"),
            None,
        )
    })?;
    if pin.is_empty() {
        return Err((
            ERR_INVALID_PARAMS,
            "browser selector must specify at least one of pid, browser_pid, or user_data_dir".into(),
            None,
        ));
    }
    Ok(pin)
}

/// Parse `pid` / `browser_pid` / `user_data_dir` from top-level MCP tool arguments.
fn parse_pin_arguments(arguments: &Map<String, Value>) -> Result<BrowserPinRequest, MethodError> {
    let parse_u32 = |key: &str| -> Result<Option<u32>, MethodError> {
        match arguments.get(key) {
            None | Some(Value::Null) => Ok(None),
            Some(v) => v
                .as_u64()
                .and_then(|n| u32::try_from(n).ok())
                .map(Some)
                .ok_or_else(|| (ERR_INVALID_PARAMS, format!("`{key}` must be a positive integer"), None)),
        }
    };
    let user_data_dir = match arguments.get("user_data_dir") {
        None | Some(Value::Null) => None,
        Some(v) => Some(
            v.as_str()
                .ok_or_else(|| (ERR_INVALID_PARAMS, "`user_data_dir` must be a string".into(), None))?
                .to_owned(),
        ),
    };
    let tools = match arguments.get("tools") {
        None | Some(Value::Null) => None,
        Some(Value::Array(items)) => {
            let mut out = Vec::with_capacity(items.len());
            for item in items {
                let s = item.as_str().ok_or_else(|| {
                    (ERR_INVALID_PARAMS, "`tools` entries must be strings".into(), None)
                })?;
                out.push(s.to_owned());
            }
            Some(out)
        }
        Some(_) => {
            return Err((
                ERR_INVALID_PARAMS,
                "`tools` must be an array of browser_* tool names".into(),
                None,
            ));
        }
    };
    let pin = BrowserPinRequest {
        pid: parse_u32("pid")?,
        browser_pid: parse_u32("browser_pid")?,
        user_data_dir,
        tools,
    };
    if pin.is_empty() {
        return Err((
            ERR_INVALID_PARAMS,
            "pin_browser requires at least one of `pid`, `browser_pid`, or `user_data_dir`".into(),
            None,
        ));
    }
    Ok(pin)
}

#[cfg(all(unix, feature = "browser"))]
mod imp {
    use std::sync::Arc;
    use mahcode_browser::bridge::{BridgeError, BrowserBridge, BrowserPin};

    use super::{BrowserPinRequest, ValidatedPin};
    use crate::error::ServerError;

    #[cfg(test)]
    tokio::task_local! {
        static TEST_BRIDGE: Arc<BrowserBridge>;
    }

    #[cfg(test)]
    pub(crate) async fn with_test_bridge<F, Fut, T>(bridge: Arc<BrowserBridge>, f: F) -> T
    where
        F: FnOnce() -> Fut,
        Fut: std::future::Future<Output = T>,
    {
        TEST_BRIDGE.scope(bridge, f()).await
    }

    pub(crate) fn current_bridge() -> Arc<BrowserBridge> {
        #[cfg(test)]
        if let Ok(bridge) = TEST_BRIDGE.try_with(Arc::clone) {
            return bridge;
        }
        BrowserBridge::global()
    }

    fn to_browser_pin(req: &BrowserPinRequest) -> BrowserPin {
        BrowserPin {
            pid: req.pid,
            browser_pid: req.browser_pid,
            user_data_dir: req.user_data_dir.clone(),
        }
        .normalized()
    }

    fn from_browser_pin(pin: &BrowserPin, tools: Option<Vec<String>>) -> BrowserPinRequest {
        BrowserPinRequest {
            pid: pin.pid,
            browser_pid: pin.browser_pid,
            user_data_dir: pin.user_data_dir.clone(),
            tools,
        }
    }

    fn map_bridge_error(err: BridgeError) -> ServerError {
        ServerError::BadRequest(err.to_string())
    }

    pub(crate) async fn list_browsers() -> Result<Vec<serde_json::Value>, ServerError> {
        let bridge = current_bridge();
        let browsers = bridge.browsers().await;
        Ok(browsers
            .into_iter()
            .map(|b| serde_json::to_value(b.info).unwrap_or_default())
            .collect())
    }

    pub(crate) async fn validate_pin(req: &BrowserPinRequest) -> Result<ValidatedPin, ServerError> {
        let validated_tools = match req.tools.as_deref() {
            Some(tools) => Some(
                crate::browser_direct::validate_direct_tools_allowlist(tools)
                    .map_err(ServerError::BadRequest)?,
            ),
            None => None,
        };
        let pin = to_browser_pin(req);
        let bridge = current_bridge();
        let matched = bridge.resolve_pin(&pin).await.map_err(map_bridge_error)?;
        Ok(ValidatedPin {
            pin: from_browser_pin(&pin, validated_tools),
            browser: serde_json::to_value(matched.info).unwrap_or_default(),
        })
    }

    pub(crate) fn store_pin(session_id: mahcode_core::SessionId, validated: &ValidatedPin) {
        let bridge = current_bridge();
        bridge.store_pin(&session_id.to_string(), to_browser_pin(&validated.pin));
        crate::browser_direct::set_session_direct_tools(session_id, validated.pin.tools.as_deref());
    }

    pub(crate) fn clear_pin(session_id: mahcode_core::SessionId) {
        current_bridge().clear_session(&session_id.to_string());
        crate::browser_direct::clear_session_direct_state(session_id);
    }
}

#[cfg(not(all(unix, feature = "browser")))]
mod imp {
    use super::{BrowserPinRequest, ValidatedPin};
    use crate::error::ServerError;

    const DISABLED: &str = "browser module is not enabled in this build (compile with `--features browser`)";

    pub(crate) async fn list_browsers() -> Result<Vec<serde_json::Value>, ServerError> {
        Err(ServerError::BadRequest(DISABLED.into()))
    }

    pub(crate) async fn validate_pin(_req: &BrowserPinRequest) -> Result<ValidatedPin, ServerError> {
        Err(ServerError::BadRequest(DISABLED.into()))
    }

    pub(crate) fn store_pin(_session_id: mahcode_core::SessionId, _validated: &ValidatedPin) {}

    pub(crate) fn clear_pin(_session_id: mahcode_core::SessionId) {}
}

#[cfg(all(unix, feature = "browser"))]
pub(crate) use imp::current_bridge;
#[cfg(all(test, unix, feature = "browser"))]
pub(crate) use imp::with_test_bridge;

pub(crate) async fn validate_pin(req: &BrowserPinRequest) -> Result<ValidatedPin, ServerError> {
    imp::validate_pin(req).await
}

pub(crate) fn apply_pin(session_id: SessionId, validated: &ValidatedPin) {
    imp::store_pin(session_id, validated);
}

pub(crate) fn clear_session_browser_pin(session_id: SessionId) {
    imp::clear_pin(session_id);
}

pub(crate) async fn pin_session_browser(
    state: &AppState,
    session_id: SessionId,
    req: BrowserPinRequest,
) -> Result<PinnedBrowserResponse, ServerError> {
    if state.db.get_session(&session_id)?.is_none() {
        return Err(ServerError::NotFoundSession(session_id.to_string()));
    }
    let validated = validate_pin(&req).await?;
    apply_pin(session_id, &validated);
    Ok(PinnedBrowserResponse {
        session_id,
        pin: validated.pin,
        browser: validated.browser,
    })
}

/// REST routes for browser listing, per-session pinning, and direct browser calls.
pub(crate) fn browser_routes() -> Router<AppState> {
    Router::new()
        .route("/api/browsers", get(list_browsers_handler))
        .route("/api/v1/browsers", get(list_browsers_handler))
        .route("/api/sessions/{id}/browser", post(pin_browser_handler))
        .route("/api/v1/sessions/{id}/browser", post(pin_browser_handler))
        .merge(crate::browser_direct::direct_browser_routes())
}

async fn list_browsers_handler() -> Result<Json<BrowserListResponse>, ServerError> {
    Ok(Json(BrowserListResponse {
        browsers: imp::list_browsers().await?,
    }))
}

async fn pin_browser_handler(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(payload): Json<BrowserPinRequest>,
) -> Result<Json<PinnedBrowserResponse>, ServerError> {
    let session_id = parse_session_id(&id)?;
    let response = pin_session_browser(&state, session_id, payload).await?;
    Ok(Json(response))
}

/// JSON schema for the optional `browser` argument on MCP `create_session`.
pub(crate) fn create_session_browser_schema() -> Value {
    json!({
        "type": "object",
        "description": "Optional external browser pin locking this session to one connected browser instance (the model cannot override it via browser_select and calls fail if that browser disconnects). Provide at least one of pid (host PID), browser_pid (Chrome process PID), or user_data_dir (Chrome --user-data-dir path).",
        "properties": {
            "pid": { "type": "integer", "description": "Native-messaging host PID (BrowserInfo.pid)." },
            "browser_pid": { "type": "integer", "description": "Chrome browser process PID (the host's parent PID)." },
            "user_data_dir": { "type": "string", "description": "Chrome --user-data-dir profile directory path." },
            "tools": { "type": "array", "items": { "type": "string" }, "description": "Optional per-session allowlist of browser_* tools for the direct (non-LLM) browser API." }
        }
    })
}

/// Catalog entries for MCP `tools/list`.
pub fn tools_catalog() -> Vec<Value> {
    #[cfg(all(unix, feature = "browser"))]
    {
        vec![
            json!({
                "name": "list_browsers",
                "description": "List Chromium browsers currently connected to the mahcode daemon, including native-messaging host pid, Chrome browser_pid (parent PID), and user_data_dir (--user-data-dir profile path when set).",
                "inputSchema": { "type": "object", "properties": {}, "required": [] }
            }),
            json!({
                "name": "pin_browser",
                "description": "Externally pin a session to one specific connected browser by host pid, Chrome browser_pid, and/or user_data_dir. Once pinned, the model cannot switch browsers via browser_select, and browser tool calls fail instead of falling back if the pinned browser disconnects.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "session_id": { "type": "string", "description": "Session UUID to pin." },
                        "pid": { "type": "integer", "description": "Native-messaging host PID from list_browsers." },
                        "browser_pid": { "type": "integer", "description": "Chrome browser process PID (parent of the native host)." },
                        "user_data_dir": { "type": "string", "description": "Chrome --user-data-dir profile directory path." }
                    },
                    "required": ["session_id"]
                }
            }),
        ]
    }
    #[cfg(not(all(unix, feature = "browser")))]
    {
        Vec::new()
    }
}

fn server_error_to_method(error: ServerError) -> MethodError {
    match error {
        ServerError::BadRequest(msg) | ServerError::NotFoundSession(msg) => {
            (ERR_INVALID_PARAMS, msg, None)
        }
        other => (ERR_INTERNAL_ERROR, other.to_string(), None),
    }
}

/// Dispatch browser management MCP tools; returns `None` when `name` is unrelated.
pub async fn call(
    state: &AppState,
    name: &str,
    arguments: &Map<String, Value>,
) -> Option<Result<Value, MethodError>> {
    match name {
        "list_browsers" => Some(
            imp::list_browsers()
                .await
                .map(|browsers| {
                    let count = browsers.len();
                    json!({ "browsers": browsers, "count": count })
                })
                .map_err(server_error_to_method),
        ),
        "pin_browser" => Some(handle_pin_browser(state, arguments).await),
        _ => None,
    }
}

async fn handle_pin_browser(
    state: &AppState,
    arguments: &Map<String, Value>,
) -> Result<Value, MethodError> {
    let session_id_str = require_str(arguments, "session_id")?;
    let session_id = SessionId::from_str(session_id_str)
        .map_err(|_| (ERR_INVALID_PARAMS, format!("invalid session_id: {session_id_str}"), None))?;
    let req = parse_pin_arguments(arguments)?;
    let response = pin_session_browser(state, session_id, req)
        .await
        .map_err(server_error_to_method)?;
    Ok(serde_json::to_value(response).unwrap_or_default())
}
