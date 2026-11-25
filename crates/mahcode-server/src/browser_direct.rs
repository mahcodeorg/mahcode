//! Direct (non-LLM) browser tool API under `/api/v1/sessions/{id}/browser/*`.
//!
//! Allows an authenticated external client (e.g. a deterministic form filler)
//! to execute `browser_*` tools directly in a session's externally pinned
//! browser and tab group without starting an LLM turn or mutating the
//! conversation transcript.
//!
//! Safety guarantees:
//! - Mounted only under `/api/v1/...`, so the bearer-token middleware enforces
//!   authentication (`401 Unauthorized` without a valid token).
//! - Requires an active external browser pin on the session; unpinned sessions
//!   are refused fail-closed (`409 unpinned_session`) and disconnected pins
//!   fail closed (`503 pinned_browser_disconnected`) without fallback.
//! - Direct-client tool authorization is strictly separate from model/agent
//!   profile allowlists and `[browser].disabled_tools`, while still enforcing
//!   `[browser].allow_domains`, `[browser].deny_domains`, and optional
//!   `[browser].direct_disabled_tools` through the shared `Guarded` path.
//! - Every call is bounded by a per-call timeout (`504 timeout`) and respects
//!   session cancellation / in-page Stop (`409 cancelled`).

#[cfg(all(unix, feature = "browser"))]
use std::collections::{BTreeSet, HashMap};
#[cfg(all(unix, feature = "browser"))]
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
#[cfg(all(unix, feature = "browser"))]
use std::sync::{Arc, Mutex, OnceLock};

use axum::Router;
use axum::extract::rejection::JsonRejection;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Json, Response};
use axum::routing::post;
use mahcode_core::SessionId;
use mahcode_core::model::ImageAttachment;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::routes::AppState;

/// Default per-call timeout when omitted by the client (30 s).
#[cfg(all(unix, feature = "browser"))]
pub const DEFAULT_CALL_TIMEOUT_MS: u64 = 30_000;
/// Maximum permitted per-call timeout (120 s, matching bridge `CALL_TIMEOUT`).
#[cfg(all(unix, feature = "browser"))]
pub const MAX_CALL_TIMEOUT_MS: u64 = 120_000;
/// Maximum number of steps allowed in a single `/browser/batch` request.
#[cfg(all(unix, feature = "browser"))]
pub const MAX_BATCH_CALLS: usize = 64;
/// Maximum serialized byte size of one call's `args` object (512 KiB).
#[cfg(all(unix, feature = "browser"))]
pub const MAX_ARGS_BYTES: usize = 512 * 1024;

// ---------------------------------------------------------------------------
// Request / response types
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize)]
#[cfg_attr(not(all(unix, feature = "browser")), allow(dead_code))]
pub struct DirectBrowserCallRequest {
    pub tool: String,
    #[serde(default = "default_args")]
    pub args: Value,
    #[serde(default)]
    pub timeout_ms: Option<u64>,
}

#[derive(Debug, Deserialize)]
#[cfg_attr(not(all(unix, feature = "browser")), allow(dead_code))]
pub struct DirectBrowserBatchRequest {
    #[serde(alias = "actions")]
    pub calls: Vec<DirectBrowserCallRequest>,
    #[serde(default)]
    pub timeout_ms: Option<u64>,
}

fn default_args() -> Value {
    json!({})
}

#[derive(Debug, Clone, Serialize)]
pub struct DirectBrowserCallResponse {
    pub call_id: String,
    pub tool: String,
    pub output: String,
    pub is_error: bool,
    pub images: Vec<ImageAttachment>,
}

#[derive(Debug, Clone, Serialize)]
pub struct DirectBrowserStepError {
    pub code: &'static str,
    pub message: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct DirectBrowserStepResult {
    pub index: usize,
    pub call_id: String,
    pub tool: String,
    pub output: String,
    pub is_error: bool,
    pub images: Vec<ImageAttachment>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<DirectBrowserStepError>,
}

#[derive(Debug, Clone, Serialize)]
pub struct DirectBrowserBatchResponse {
    pub results: Vec<DirectBrowserStepResult>,
    pub stopped_at: Option<usize>,
    pub error: Option<DirectBrowserStepError>,
}

#[derive(Debug, Clone, Serialize)]
pub struct DirectBrowserErrorBody {
    pub code: &'static str,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub step_index: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stopped_at: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub results: Option<Vec<DirectBrowserStepResult>>,
}

#[derive(Debug)]
struct DirectError {
    status: StatusCode,
    body: DirectBrowserErrorBody,
}

impl DirectError {
    fn new(status: StatusCode, code: &'static str, message: impl Into<String>) -> Self {
        Self {
            status,
            body: DirectBrowserErrorBody {
                code,
                message: message.into(),
                step_index: None,
                stopped_at: None,
                results: None,
            },
        }
    }

    #[cfg(all(unix, feature = "browser"))]
    fn at_step(mut self, index: usize) -> Self {
        self.body.step_index = Some(index);
        self
    }

    #[cfg(all(unix, feature = "browser"))]
    fn with_batch_progress(
        mut self,
        stopped_at: usize,
        results: Vec<DirectBrowserStepResult>,
    ) -> Self {
        self.body.stopped_at = Some(stopped_at);
        self.body.results = Some(results);
        self
    }
}

impl IntoResponse for DirectError {
    fn into_response(self) -> Response {
        (self.status, Json(self.body)).into_response()
    }
}

// ---------------------------------------------------------------------------
// Per-session direct-client tool allowlists & in-flight cancellation tracking
// ---------------------------------------------------------------------------

#[cfg(all(unix, feature = "browser"))]
type DirectAllowlistMap = HashMap<SessionId, BTreeSet<String>>;

#[cfg(all(unix, feature = "browser"))]
type DirectCancelMap = HashMap<u64, (SessionId, Arc<AtomicBool>)>;

#[cfg(all(unix, feature = "browser"))]
fn direct_allowlists() -> &'static Mutex<DirectAllowlistMap> {
    static MAP: OnceLock<Mutex<DirectAllowlistMap>> = OnceLock::new();
    MAP.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Validate an optional per-session direct-client tool allowlist (supplied on
/// pin/session creation). Kept strictly separate from agent profile allowlists.
#[cfg(all(unix, feature = "browser"))]
pub(crate) fn validate_direct_tools_allowlist(tools: &[String]) -> Result<Vec<String>, String> {
    let mut normalized = Vec::with_capacity(tools.len());
    for raw in tools {
        let name = raw.trim();
        if mahcode_browser::tools::direct_tool_spec(name).is_none() {
            return Err(format!(
                "tool '{name}' is not a valid direct-callable browser_* tool"
            ));
        }
        if !normalized.iter().any(|existing| existing == name) {
            normalized.push(name.to_owned());
        }
    }
    Ok(normalized)
}

/// Store (or clear) the per-session direct-client tool allowlist.
#[cfg(all(unix, feature = "browser"))]
pub(crate) fn set_session_direct_tools(session_id: SessionId, tools: Option<&[String]>) {
    let mut map = direct_allowlists().lock().expect("direct allowlist lock");
    match tools {
        Some(list) => {
            map.insert(session_id, list.iter().cloned().collect());
        }
        None => {
            map.remove(&session_id);
        }
    }
}

/// Remove per-session direct browser state when a session is deleted.
#[cfg(all(unix, feature = "browser"))]
pub(crate) fn clear_session_direct_state(session_id: SessionId) {
    direct_allowlists()
        .lock()
        .expect("direct allowlist lock")
        .remove(&session_id);
    cancel_session_direct_calls(session_id);
}

#[cfg(all(unix, feature = "browser"))]
fn direct_cancellations() -> &'static Mutex<DirectCancelMap> {
    static MAP: OnceLock<Mutex<DirectCancelMap>> = OnceLock::new();
    MAP.get_or_init(|| Mutex::new(HashMap::new()))
}

#[cfg(all(unix, feature = "browser"))]
static NEXT_DIRECT_CANCEL_ID: AtomicU64 = AtomicU64::new(1);

#[cfg(all(unix, feature = "browser"))]
struct CancelRegistration {
    id: u64,
    flag: Arc<AtomicBool>,
}

#[cfg(all(unix, feature = "browser"))]
impl CancelRegistration {
    fn register(session_id: SessionId) -> Self {
        let id = NEXT_DIRECT_CANCEL_ID.fetch_add(1, Ordering::Relaxed);
        let flag = Arc::new(AtomicBool::new(false));
        direct_cancellations()
            .lock()
            .expect("direct cancellation lock")
            .insert(id, (session_id, Arc::clone(&flag)));
        Self { id, flag }
    }
}

#[cfg(all(unix, feature = "browser"))]
impl Drop for CancelRegistration {
    fn drop(&mut self) {
        if let Ok(mut map) = direct_cancellations().lock() {
            map.remove(&self.id);
        }
    }
}

/// Cancel every in-flight direct browser call belonging to `session_id`
/// (invoked by `session_stop::fire_tokens` on Stop / `/api/sessions/{id}/cancel`).
pub(crate) fn cancel_session_direct_calls(session_id: SessionId) {
    #[cfg(all(unix, feature = "browser"))]
    if let Ok(map) = direct_cancellations().lock() {
        for (sid, flag) in map.values() {
            if *sid == session_id {
                flag.store(true, Ordering::Relaxed);
            }
        }
    }
    #[cfg(not(all(unix, feature = "browser")))]
    {
        let _ = session_id;
    }
}

// ---------------------------------------------------------------------------
// Routes
// ---------------------------------------------------------------------------

/// Versioned direct browser execution routes (protected by `/api/v1/` bearer auth).
pub(crate) fn direct_browser_routes() -> Router<AppState> {
    Router::new()
        .route("/api/v1/sessions/{id}/browser/call", post(call_handler))
        .route("/api/v1/sessions/{id}/browser/batch", post(batch_handler))
}

async fn call_handler(
    State(state): State<AppState>,
    Path(id): Path<String>,
    payload: Result<Json<DirectBrowserCallRequest>, JsonRejection>,
) -> Result<Json<DirectBrowserCallResponse>, DirectError> {
    let Json(req) = payload.map_err(|err| {
        DirectError::new(
            StatusCode::BAD_REQUEST,
            "invalid_arguments",
            format!("invalid JSON request body: {}", err.body_text()),
        )
    })?;
    let resp = imp::execute_single(&state, &id, req).await?;
    Ok(Json(resp))
}

async fn batch_handler(
    State(state): State<AppState>,
    Path(id): Path<String>,
    payload: Result<Json<DirectBrowserBatchRequest>, JsonRejection>,
) -> Result<Json<DirectBrowserBatchResponse>, DirectError> {
    let Json(req) = payload.map_err(|err| {
        DirectError::new(
            StatusCode::BAD_REQUEST,
            "invalid_arguments",
            format!("invalid JSON request body: {}", err.body_text()),
        )
    })?;
    let resp = imp::execute_batch(&state, &id, req).await?;
    Ok(Json(resp))
}

#[cfg(all(test, unix, feature = "browser"))]
pub(crate) use imp::with_test_policy;

// ---------------------------------------------------------------------------
// Implementation (browser feature enabled)
// ---------------------------------------------------------------------------

#[cfg(all(unix, feature = "browser"))]
mod imp {
    use std::path::PathBuf;
    use std::sync::Arc;
    use std::sync::atomic::Ordering;
    use std::time::{Duration, Instant};

    use axum::http::StatusCode;
    use mahcode_browser::bridge::BridgeError;
    use mahcode_browser::guard::{GuardError, Guarded};
    use mahcode_browser::policy::BrowserPolicy;
    use mahcode_browser::save::{save_first_image, take_save_to};
    use mahcode_browser::tools::{
        RelaySpec, direct_tool_spec, is_forbidden_direct_tool, to_tool_result,
    };
    use mahcode_core::tool::{ToolContext, ToolError};
    use mahcode_core::{MessageId, SessionId};
    use serde_json::Value;
    use uuid::Uuid;

    use super::{
        CancelRegistration, DEFAULT_CALL_TIMEOUT_MS, DirectBrowserBatchRequest,
        DirectBrowserBatchResponse, DirectBrowserCallRequest, DirectBrowserCallResponse,
        DirectBrowserStepError, DirectBrowserStepResult, DirectError, MAX_ARGS_BYTES,
        MAX_BATCH_CALLS, MAX_CALL_TIMEOUT_MS, direct_allowlists,
    };
    use crate::routes::{AppState, parse_session_id};

    #[cfg(test)]
    tokio::task_local! {
        static TEST_POLICY: Arc<BrowserPolicy>;
    }

    #[cfg(test)]
    pub(crate) async fn with_test_policy<F, Fut, T>(policy: Arc<BrowserPolicy>, f: F) -> T
    where
        F: FnOnce() -> Fut,
        Fut: std::future::Future<Output = T>,
    {
        TEST_POLICY.scope(policy, f()).await
    }

    fn current_direct_policy() -> BrowserPolicy {
        #[cfg(test)]
        if let Ok(policy) = TEST_POLICY.try_with(Arc::clone) {
            return policy.for_direct_client();
        }
        mahcode_browser::policy::policy().for_direct_client()
    }

    struct ResolvedSession {
        session_id: SessionId,
        workspace_dir: PathBuf,
    }

    struct ValidatedCall {
        tool: String,
        spec: &'static RelaySpec,
        args: Value,
        timeout: Duration,
    }

    fn resolve_session_and_pin(
        state: &AppState,
        raw_id: &str,
        bridge: &mahcode_browser::bridge::BrowserBridge,
    ) -> Result<ResolvedSession, DirectError> {
        let session_id = parse_session_id(raw_id).map_err(|err| {
            DirectError::new(
                StatusCode::BAD_REQUEST,
                "invalid_session_id",
                err.to_string(),
            )
        })?;
        let session = state
            .db
            .get_session(&session_id)
            .map_err(|err| {
                DirectError::new(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "internal_error",
                    err.to_string(),
                )
            })?
            .ok_or_else(|| {
                DirectError::new(
                    StatusCode::NOT_FOUND,
                    "session_not_found",
                    format!("session not found: {session_id}"),
                )
            })?;
        if session.parent_session_id.is_some() {
            return Err(DirectError::new(
                StatusCode::CONFLICT,
                "child_session_view_only",
                format!("child session is view-only: {session_id}"),
            ));
        }
        if bridge.pin_for(&session_id.to_string()).is_none() {
            return Err(DirectError::new(
                StatusCode::CONFLICT,
                "unpinned_session",
                format!(
                    "session {session_id} has no pinned browser; pin a browser before using the direct browser API"
                ),
            ));
        }
        let workspace_dir = state
            .db
            .get_project_by_id(&session.project_id)
            .map_err(|err| {
                DirectError::new(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "internal_error",
                    err.to_string(),
                )
            })?
            .map(|p| PathBuf::from(p.path))
            .unwrap_or_else(|| PathBuf::from("."));
        Ok(ResolvedSession {
            session_id,
            workspace_dir,
        })
    }

    fn parse_timeout(ms: Option<u64>) -> Result<Duration, DirectError> {
        let ms = ms.unwrap_or(DEFAULT_CALL_TIMEOUT_MS);
        if ms == 0 || ms > MAX_CALL_TIMEOUT_MS {
            return Err(DirectError::new(
                StatusCode::BAD_REQUEST,
                "invalid_arguments",
                format!("timeout_ms must be between 1 and {MAX_CALL_TIMEOUT_MS}"),
            ));
        }
        Ok(Duration::from_millis(ms))
    }

    fn validate_call(
        session_id: SessionId,
        req: DirectBrowserCallRequest,
        fallback_timeout_ms: Option<u64>,
        direct_policy: &BrowserPolicy,
    ) -> Result<ValidatedCall, DirectError> {
        let tool_name = req.tool.trim().to_owned();
        if tool_name.is_empty() {
            return Err(DirectError::new(
                StatusCode::BAD_REQUEST,
                "invalid_arguments",
                "tool name must not be empty",
            ));
        }
        if is_forbidden_direct_tool(&tool_name) {
            return Err(DirectError::new(
                StatusCode::FORBIDDEN,
                "tool_not_allowed",
                format!("tool '{tool_name}' is not allowed on the direct browser API"),
            ));
        }
        let Some(spec) = direct_tool_spec(&tool_name) else {
            return Err(DirectError::new(
                StatusCode::BAD_REQUEST,
                "unknown_tool",
                format!("unknown direct browser tool: '{tool_name}'"),
            ));
        };
        if direct_policy.is_disabled(spec.remote) {
            return Err(DirectError::new(
                StatusCode::FORBIDDEN,
                "tool_not_allowed",
                format!("tool '{tool_name}' is disabled by browser.direct_disabled_tools"),
            ));
        }
        if let Some(allowed) = direct_allowlists()
            .lock()
            .expect("direct allowlist lock")
            .get(&session_id)
            && !allowed.contains(&tool_name)
        {
            return Err(DirectError::new(
                StatusCode::FORBIDDEN,
                "tool_not_allowed",
                format!("tool '{tool_name}' is not in this session's direct browser allowlist"),
            ));
        }
        validate_args_against_schema(&tool_name, &(spec.schema)(), &req.args)?;
        let timeout = parse_timeout(req.timeout_ms.or(fallback_timeout_ms))?;
        Ok(ValidatedCall {
            tool: tool_name,
            spec,
            args: req.args,
            timeout,
        })
    }

    fn validate_args_against_schema(
        tool: &str,
        schema: &Value,
        args: &Value,
    ) -> Result<(), DirectError> {
        let Some(obj) = args.as_object() else {
            return Err(DirectError::new(
                StatusCode::BAD_REQUEST,
                "invalid_arguments",
                format!("args for '{tool}' must be a JSON object"),
            ));
        };
        let encoded_len = serde_json::to_vec(args)
            .map(|v| v.len())
            .unwrap_or(usize::MAX);
        if encoded_len > MAX_ARGS_BYTES {
            return Err(DirectError::new(
                StatusCode::PAYLOAD_TOO_LARGE,
                "payload_too_large",
                format!("args for '{tool}' exceed the {MAX_ARGS_BYTES} byte limit"),
            ));
        }
        if let Some(required) = schema.get("required").and_then(Value::as_array) {
            for field in required.iter().filter_map(Value::as_str) {
                if obj.get(field).is_none_or(Value::is_null) {
                    return Err(DirectError::new(
                        StatusCode::BAD_REQUEST,
                        "invalid_arguments",
                        format!("missing required argument '{field}' for '{tool}'"),
                    ));
                }
            }
        }
        if let Some(props) = schema.get("properties").and_then(Value::as_object) {
            for (key, val) in obj {
                if val.is_null() {
                    continue;
                }
                let Some(prop_schema) = props.get(key) else {
                    continue;
                };
                validate_property_value(tool, key, val, prop_schema)?;
            }
        }
        Ok(())
    }

    fn validate_property_value(
        tool: &str,
        key: &str,
        val: &Value,
        prop_schema: &Value,
    ) -> Result<(), DirectError> {
        if let Some(expected_type) = prop_schema.get("type").and_then(Value::as_str) {
            let ok = match expected_type {
                "string" => val.is_string(),
                "boolean" => val.is_boolean(),
                "number" => val.is_number(),
                "integer" => val.as_i64().is_some() || val.as_u64().is_some(),
                "array" => val.is_array(),
                "object" => val.is_object(),
                _ => true,
            };
            if !ok {
                return Err(DirectError::new(
                    StatusCode::BAD_REQUEST,
                    "invalid_arguments",
                    format!("argument '{key}' for '{tool}' must be of type {expected_type}"),
                ));
            }
        }
        if key == "tabId" && val.as_i64().is_some_and(|id| id < 0) {
            return Err(DirectError::new(
                StatusCode::BAD_REQUEST,
                "invalid_arguments",
                format!("argument 'tabId' for '{tool}' must be a non-negative integer"),
            ));
        }
        if let Some(allowed_values) = prop_schema.get("enum").and_then(Value::as_array)
            && !allowed_values.contains(val)
        {
            return Err(DirectError::new(
                StatusCode::BAD_REQUEST,
                "invalid_arguments",
                format!("argument '{key}' for '{tool}' has an unsupported value"),
            ));
        }
        Ok(())
    }

    fn map_guard_error(err: GuardError) -> DirectError {
        match err {
            GuardError::ToolDisabled(msg) => {
                DirectError::new(StatusCode::FORBIDDEN, "tool_not_allowed", msg)
            }
            GuardError::PolicyDenied(msg) => {
                DirectError::new(StatusCode::FORBIDDEN, "policy_denied", msg)
            }
            GuardError::Bridge(bridge_err) => match bridge_err {
                BridgeError::PinnedBrowserDisconnected(pin) => DirectError::new(
                    StatusCode::SERVICE_UNAVAILABLE,
                    "pinned_browser_disconnected",
                    format!("pinned browser ({pin}) is not connected"),
                ),
                BridgeError::AmbiguousBrowser(pin) => DirectError::new(
                    StatusCode::CONFLICT,
                    "ambiguous_browser",
                    format!("more than one connected browser matches ({pin}); narrow the selector"),
                ),
                BridgeError::NoBrowser => DirectError::new(
                    StatusCode::SERVICE_UNAVAILABLE,
                    "pinned_browser_disconnected",
                    bridge_err.to_string(),
                ),
                BridgeError::Timeout(secs) => DirectError::new(
                    StatusCode::GATEWAY_TIMEOUT,
                    "timeout",
                    format!("browser did not answer within {secs} seconds"),
                ),
                BridgeError::Cancelled => DirectError::new(
                    StatusCode::CONFLICT,
                    "cancelled",
                    "browser call was cancelled",
                ),
                other => DirectError::new(
                    StatusCode::BAD_GATEWAY,
                    "transport_error",
                    other.to_string(),
                ),
            },
        }
    }

    async fn run_one(
        resolved: &ResolvedSession,
        bridge: &mahcode_browser::bridge::BrowserBridge,
        direct_policy: &BrowserPolicy,
        call: ValidatedCall,
    ) -> Result<DirectBrowserCallResponse, DirectError> {
        let session_str = resolved.session_id.to_string();
        if bridge.pin_for(&session_str).is_none() {
            return Err(DirectError::new(
                StatusCode::CONFLICT,
                "unpinned_session",
                format!("session {} has no pinned browser", resolved.session_id),
            ));
        }
        let call_id = Uuid::new_v4().to_string();
        let started = Instant::now();
        let cancel_guard = CancelRegistration::register(resolved.session_id);
        let cancel_flag = Arc::clone(&cancel_guard.flag);
        let original_args = call.args.clone();
        let mut relay_args = call.args;
        let save_to = if call.spec.remote == "computer" {
            take_save_to(&mut relay_args)
        } else {
            None
        };

        let guarded = Guarded {
            bridge,
            policy: direct_policy,
            session: &session_str,
            cancel: Arc::clone(&cancel_flag),
        };
        let timed = tokio::time::timeout(
            call.timeout,
            guarded.run_direct(call.spec.remote, relay_args),
        )
        .await;
        let elapsed_ms = started.elapsed().as_millis() as u64;

        let browser_result = match timed {
            Ok(Ok(result)) => result,
            Ok(Err(err)) => {
                let mapped = map_guard_error(err);
                tracing::warn!(
                    session_id = %resolved.session_id,
                    call_id = %call_id,
                    tool = %call.tool,
                    code = mapped.body.code,
                    elapsed_ms,
                    "direct browser call failed"
                );
                return Err(mapped);
            }
            Err(_) => {
                cancel_flag.store(true, Ordering::Relaxed);
                tracing::warn!(
                    session_id = %resolved.session_id,
                    call_id = %call_id,
                    tool = %call.tool,
                    code = "timeout",
                    timeout_ms = call.timeout.as_millis() as u64,
                    elapsed_ms,
                    "direct browser call timed out"
                );
                return Err(DirectError::new(
                    StatusCode::GATEWAY_TIMEOUT,
                    "timeout",
                    format!(
                        "browser call '{}' timed out after {}ms",
                        call.tool,
                        call.timeout.as_millis()
                    ),
                ));
            }
        };

        if matches!(
            call.spec.remote,
            "direct_list_frames" | "direct_evaluate_frame"
        ) && browser_result.is_error
        {
            let parsed = browser_result
                .content
                .iter()
                .filter_map(|item| item.get("text")?.as_str())
                .find_map(|text| serde_json::from_str::<Value>(text).ok());
            if let Some(error) = parsed {
                let code = match error.get("code").and_then(Value::as_str) {
                    Some("frame_not_found") => Some("frame_not_found"),
                    Some("frame_detached") => Some("frame_detached"),
                    Some("eval_error") => Some("eval_error"),
                    Some("result_too_large") => Some("result_too_large"),
                    _ => None,
                };
                if let Some(code) = code {
                    let status = match code {
                        "frame_not_found" => StatusCode::NOT_FOUND,
                        "frame_detached" => StatusCode::CONFLICT,
                        "result_too_large" => StatusCode::PAYLOAD_TOO_LARGE,
                        _ => StatusCode::BAD_REQUEST,
                    };
                    return Err(DirectError::new(
                        status,
                        code,
                        error["message"]
                            .as_str()
                            .unwrap_or("Frame operation failed"),
                    ));
                }
            }
        }
        let mut tool_result = to_tool_result(&call_id, browser_result);
        if let Some(path) = save_to {
            // `ToolContext` intentionally carries no interactive permission service:
            // workspace-local writes succeed and out-of-workspace paths fail closed
            // without blocking for a UI prompt.
            let ctx = ToolContext::new(
                resolved.session_id,
                MessageId::new(),
                resolved.workspace_dir.clone(),
            );
            ctx.cancellation_flag
                .store(cancel_flag.load(Ordering::Relaxed), Ordering::Relaxed);
            match save_first_image(
                &ctx,
                &call_id,
                &call.tool,
                original_args,
                &path,
                &mut tool_result,
            )
            .await
            {
                Ok(()) => {}
                Err(ToolError::Cancelled) => {
                    return Err(DirectError::new(
                        StatusCode::CONFLICT,
                        "cancelled",
                        "browser call was cancelled",
                    ));
                }
                Err(err) => {
                    return Err(DirectError::new(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        "internal_error",
                        err.to_string(),
                    ));
                }
            }
        }

        tracing::info!(
            session_id = %resolved.session_id,
            call_id = %call_id,
            tool = %call.tool,
            is_error = tool_result.is_error,
            images = tool_result.images.len(),
            elapsed_ms,
            "direct browser call finished"
        );
        Ok(DirectBrowserCallResponse {
            call_id: tool_result.call_id,
            tool: call.tool,
            output: tool_result.output,
            is_error: tool_result.is_error,
            images: tool_result.images,
        })
    }

    pub(super) async fn execute_single(
        state: &AppState,
        raw_id: &str,
        req: DirectBrowserCallRequest,
    ) -> Result<DirectBrowserCallResponse, DirectError> {
        let bridge = crate::browser_pin::current_bridge();
        let resolved = resolve_session_and_pin(state, raw_id, &bridge)?;
        let direct_policy = current_direct_policy();
        let validated = validate_call(resolved.session_id, req, None, &direct_policy)?;
        run_one(&resolved, &bridge, &direct_policy, validated).await
    }

    pub(super) async fn execute_batch(
        state: &AppState,
        raw_id: &str,
        req: DirectBrowserBatchRequest,
    ) -> Result<DirectBrowserBatchResponse, DirectError> {
        if req.calls.is_empty() {
            return Err(DirectError::new(
                StatusCode::BAD_REQUEST,
                "invalid_arguments",
                "calls must contain at least one browser tool call",
            ));
        }
        if req.calls.len() > MAX_BATCH_CALLS {
            return Err(DirectError::new(
                StatusCode::BAD_REQUEST,
                "invalid_arguments",
                format!("calls exceeds maximum batch size of {MAX_BATCH_CALLS}"),
            ));
        }
        if let Some(ms) = req.timeout_ms {
            let _ = parse_timeout(Some(ms))?;
        }
        let bridge = crate::browser_pin::current_bridge();
        let resolved = resolve_session_and_pin(state, raw_id, &bridge)?;
        let direct_policy = current_direct_policy();

        // Pre-validate every step so malformed batches execute zero side effects.
        let mut validated_calls = Vec::with_capacity(req.calls.len());
        for (index, step) in req.calls.into_iter().enumerate() {
            let validated =
                validate_call(resolved.session_id, step, req.timeout_ms, &direct_policy)
                    .map_err(|err| err.at_step(index))?;
            validated_calls.push(validated);
        }

        let mut results = Vec::with_capacity(validated_calls.len());
        for (index, step) in validated_calls.into_iter().enumerate() {
            let tool_name = step.tool.clone();
            match run_one(&resolved, &bridge, &direct_policy, step).await {
                Ok(resp) => {
                    let failed = resp.is_error;
                    let step_error = failed.then(|| DirectBrowserStepError {
                        code: "tool_error",
                        message: resp.output.clone(),
                    });
                    results.push(DirectBrowserStepResult {
                        index,
                        call_id: resp.call_id,
                        tool: resp.tool,
                        output: resp.output,
                        is_error: failed,
                        images: resp.images,
                        error: step_error.clone(),
                    });
                    if failed {
                        return Ok(DirectBrowserBatchResponse {
                            results,
                            stopped_at: Some(index),
                            error: step_error,
                        });
                    }
                }
                Err(err) => {
                    let step_err = DirectBrowserStepError {
                        code: err.body.code,
                        message: err.body.message.clone(),
                    };
                    results.push(DirectBrowserStepResult {
                        index,
                        call_id: Uuid::new_v4().to_string(),
                        tool: tool_name,
                        output: err.body.message.clone(),
                        is_error: true,
                        images: Vec::new(),
                        error: Some(step_err),
                    });
                    return Err(err.with_batch_progress(index, results));
                }
            }
        }

        Ok(DirectBrowserBatchResponse {
            results,
            stopped_at: None,
            error: None,
        })
    }
}

// ---------------------------------------------------------------------------
// Stub implementation (browser feature disabled)
// ---------------------------------------------------------------------------

#[cfg(not(all(unix, feature = "browser")))]
mod imp {
    use axum::http::StatusCode;

    use super::{
        DirectBrowserBatchRequest, DirectBrowserBatchResponse, DirectBrowserCallRequest,
        DirectBrowserCallResponse, DirectError,
    };
    use crate::routes::AppState;

    const DISABLED: &str =
        "browser module is not enabled in this build (compile with `--features browser`)";

    pub(super) async fn execute_single(
        _state: &AppState,
        _raw_id: &str,
        _req: DirectBrowserCallRequest,
    ) -> Result<DirectBrowserCallResponse, DirectError> {
        Err(DirectError::new(
            StatusCode::NOT_IMPLEMENTED,
            "browser_disabled",
            DISABLED,
        ))
    }

    pub(super) async fn execute_batch(
        _state: &AppState,
        _raw_id: &str,
        _req: DirectBrowserBatchRequest,
    ) -> Result<DirectBrowserBatchResponse, DirectError> {
        Err(DirectError::new(
            StatusCode::NOT_IMPLEMENTED,
            "browser_disabled",
            DISABLED,
        ))
    }
}
