//! Embedded Model Context Protocol (MCP) debugger server.
//!
//! Exposes standard MCP resources (`mahcode://sessions`,
//! `mahcode://transcript/{session_id}`, `mahcode://overseer/runs`) and
//! debugging tools (`debug_inspect_session`, `debug_inspect_overseer`,
//! `debug_inject_message`, `debug_cancel_subagent`) over JSON-RPC 2.0 at
//! `POST /api/mcp`.
//!
//! All persistence access is synchronous (mutex-guarded SQLite), so
//! [`handle_mcp_request`] takes `&AppState` and returns a response
//! directly. [`mcp_handler`] is the thin Axum adapter for the HTTP route.

use std::str::FromStr;

use axum::{
    extract::{Json as JsonExtractor, State},
    response::Json,
};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::TranscriptEntry;
use crate::error::ServerError;
use crate::routes::AppState;
use mahcode_core::{Message, MessageId, Role, SessionId};

// ---------------------------------------------------------------------------
// JSON-RPC 2.0 model
// ---------------------------------------------------------------------------

/// JSON-RPC 2.0 version spoken by the embedded MCP server.
const JSONRPC: &str = "2.0";

/// Protocol version advertised in `initialize` responses.
const PROTOCOL_VERSION: &str = "2024-11-05";

/// Name reported in `initialize` responses.
const SERVER_NAME: &str = "mahcode-mcp";

/// Version reported in `initialize` responses.
const SERVER_VERSION: &str = "0.1.0";

/// JSON-RPC error code: the requested method does not exist.
const ERR_METHOD_NOT_FOUND: i64 = -32601;

/// JSON-RPC error code: invalid or missing parameters.
const ERR_INVALID_PARAMS: i64 = -32602;

/// JSON-RPC error code: an internal handler failure.
const ERR_INTERNAL_ERROR: i64 = -32603;

/// A JSON-RPC 2.0 request.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct JsonRpcRequest {
    pub jsonrpc: String,
    #[serde(default)]
    pub id: Option<Value>,
    pub method: String,
    #[serde(default)]
    pub params: Option<Value>,
}

/// A JSON-RPC 2.0 response.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct JsonRpcResponse {
    pub jsonrpc: String,
    pub id: Option<Value>,
    pub result: Option<Value>,
    pub error: Option<JsonRpcError>,
}

/// A JSON-RPC 2.0 error object.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct JsonRpcError {
    pub code: i64,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<Value>,
}

/// Carrier for a handler failure: error code, message, optional data.
type MethodError = (i64, String, Option<Value>);

/// Build an error response preserving the request id.
fn error_response(
    id: Option<Value>,
    code: i64,
    message: impl Into<String>,
    data: Option<Value>,
) -> JsonRpcResponse {
    JsonRpcResponse {
        jsonrpc: JSONRPC.to_string(),
        id,
        result: None,
        error: Some(JsonRpcError {
            code,
            message: message.into(),
            data,
        }),
    }
}

/// Build a successful response preserving the request id.
fn ok_response(id: Option<Value>, result: Value) -> JsonRpcResponse {
    JsonRpcResponse {
        jsonrpc: JSONRPC.to_string(),
        id,
        result: Some(result),
        error: None,
    }
}

// ---------------------------------------------------------------------------
// Protocol dispatcher
// ---------------------------------------------------------------------------

/// Handle a JSON-RPC 2.0 request against the embedded MCP server.
///
/// This is the protocol core: it is synchronous and has no Axum
/// dependencies, so it can be unit-tested directly without an HTTP stack.
pub fn handle_mcp_request(state: &AppState, request: JsonRpcRequest) -> JsonRpcResponse {
    let id = request.id;
    let result = match request.method.as_str() {
        "initialize" => Ok(handle_initialize()),
        "ping" => Ok(handle_ping()),
        "resources/list" => Ok(handle_resources_list()),
        "resources/read" => match request.params.as_ref() {
            Some(params) => handle_resources_read(state, params),
            None => {
                return error_response(
                    id,
                    ERR_INVALID_PARAMS,
                    "resources/read requires a `uri` string parameter",
                    None,
                );
            }
        },
        "tools/list" => Ok(handle_tools_list()),
        "tools/call" => match request.params.as_ref() {
            Some(params) => handle_tools_call(state, params),
            None => {
                return error_response(
                    id,
                    ERR_INVALID_PARAMS,
                    "tools/call requires `name` and `arguments` parameters",
                    None,
                );
            }
        },
        method => Err((
            ERR_METHOD_NOT_FOUND,
            format!("method not found: {method}"),
            None,
        )),
    };
    match result {
        Ok(value) => ok_response(id, value),
        Err((code, message, data)) => error_response(id, code, message, data),
    }
}

// ---------------------------------------------------------------------------
// Built-in resources
// ---------------------------------------------------------------------------

fn handle_initialize() -> Value {
    serde_json::json!({
        "protocolVersion": PROTOCOL_VERSION,
        "capabilities": {
            "resources": {},
            "tools": {},
        },
        "serverInfo": {
            "name": SERVER_NAME,
            "version": SERVER_VERSION,
        },
    })
}

fn handle_ping() -> Value {
    serde_json::json!({})
}

fn handle_resources_list() -> Value {
    serde_json::json!({
        "resources": [
            {
                "uri": "mahcode://sessions",
                "mimeType": "application/json",
            },
            {
                "uri": "mahcode://transcript/{session_id}",
                "mimeType": "application/x-jsonlines",
            },
            {
                "uri": "mahcode://overseer/runs",
                "mimeType": "application/json",
            },
        ],
    })
}

/// `resources/read` — return the contents of a single resource.
fn handle_resources_read(state: &AppState, params: &Value) -> Result<Value, MethodError> {
    let uri = params.get("uri").and_then(Value::as_str).ok_or_else(|| {
        (
            ERR_INVALID_PARAMS,
            "resources/read requires a `uri` string parameter".to_string(),
            None,
        )
    })?;

    match uri {
        "mahcode://sessions" => {
            let sessions = state.db.list_sessions(None).map_err(sqlite_error)?;
            let values = sessions
                .into_iter()
                .map(|session| serde_json::to_value(&session).map_err(serialization_error))
                .collect::<Result<Vec<_>, _>>()?;
            Ok(Value::Array(values))
        }
        uri if uri.starts_with("mahcode://transcript/") => {
            let session_id_str = &uri["mahcode://transcript/".len()..];
            let session_id = SessionId::from_str(session_id_str).map_err(|_| {
                (
                    ERR_INVALID_PARAMS,
                    format!("invalid session id in uri: {uri}"),
                    None,
                )
            })?;
            let entries = state
                .transcript_mgr
                .read_steps(&session_id, None)
                .map_err(sqlite_error)?;
            let lines: Result<Vec<String>, serde_json::Error> =
                entries.iter().map(serde_json::to_string).collect();
            let lines = lines.map_err(serialization_error)?;
            Ok(Value::String(lines.join("\n")))
        }
        "mahcode://overseer/runs" => {
            let runs = state
                .db
                .list_overseer_runs(None, None)
                .map_err(sqlite_error)?;
            let values = runs
                .into_iter()
                .map(|run| serde_json::to_value(&run).map_err(serialization_error))
                .collect::<Result<Vec<_>, _>>()?;
            Ok(Value::Array(values))
        }
        other => Err((
            ERR_INVALID_PARAMS,
            format!("unknown resource uri: {other}"),
            None,
        )),
    }
}

// ---------------------------------------------------------------------------
// Debugging tools
// ---------------------------------------------------------------------------

fn handle_tools_list() -> Value {
    serde_json::json!({
        "tools": [
            {
                "name": "debug_inspect_session",
                "description": "Inspect a session's metadata and message history.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "session_id": { "type": "string" },
                        "limit": { "type": "number" },
                    },
                    "required": ["session_id"],
                },
            },
            {
                "name": "debug_inspect_overseer",
                "description": "Inspect overseer run history for a session.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "session_id": { "type": "string" },
                        "limit": { "type": "number" },
                    },
                    "required": [],
                },
            },
            {
                "name": "debug_inject_message",
                "description": "Inject a user or system message into a session.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "session_id": { "type": "string" },
                        "content": { "type": "string" },
                        "role": { "type": "string" },
                    },
                    "required": ["session_id", "content"],
                },
            },
            {
                "name": "debug_cancel_subagent",
                "description": "Cancel the active subagent turn for a session.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "session_id": { "type": "string" },
                    },
                    "required": ["session_id"],
                },
            },
        ],
    })
}

/// `tools/call` — invoke one of the embedded debugging tools.
fn handle_tools_call(state: &AppState, params: &Value) -> Result<Value, MethodError> {
    let name = params.get("name").and_then(Value::as_str).ok_or_else(|| {
        (
            ERR_INVALID_PARAMS,
            "tools/call requires a `name` string parameter".to_string(),
            None,
        )
    })?;
    let arguments = params
        .get("arguments")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();

    match name {
        "debug_inspect_session" => handle_tool_inspect_session(state, &arguments),
        "debug_inspect_overseer" => handle_tool_inspect_overseer(state, &arguments),
        "debug_inject_message" => handle_tool_inject_message(state, &arguments),
        "debug_cancel_subagent" => handle_tool_cancel_subagent(state, &arguments),
        other => Err((ERR_INVALID_PARAMS, format!("unknown tool: {other}"), None)),
    }
}

/// Extract a required string argument, or an invalid-params error.
fn require_str<'a>(
    arguments: &'a serde_json::Map<String, Value>,
    key: &str,
) -> Result<&'a str, MethodError> {
    arguments.get(key).and_then(Value::as_str).ok_or_else(|| {
        (
            ERR_INVALID_PARAMS,
            format!("tool arguments require a `{key}` string parameter"),
            None,
        )
    })
}

/// Parse a role string, defaulting to `user`.
fn parse_role(role: &str) -> Result<Role, MethodError> {
    match role {
        "system" => Ok(Role::System),
        "user" => Ok(Role::User),
        "assistant" => Ok(Role::Assistant),
        "tool" => Ok(Role::Tool),
        other => Err((
            ERR_INVALID_PARAMS,
            format!("invalid role: {other} (expected one of system, user, assistant, tool)"),
            None,
        )),
    }
}

fn handle_tool_inspect_session(
    state: &AppState,
    arguments: &serde_json::Map<String, Value>,
) -> Result<Value, MethodError> {
    let session_id_str = require_str(arguments, "session_id")?;
    let session_id = SessionId::from_str(session_id_str).map_err(|_| {
        (
            ERR_INVALID_PARAMS,
            format!("invalid session_id: {session_id_str}"),
            None,
        )
    })?;
    if state
        .db
        .get_session(&session_id)
        .map_err(sqlite_error)?
        .is_none()
    {
        return Err((
            ERR_INVALID_PARAMS,
            format!("session not found: {session_id}"),
            None,
        ));
    }
    let limit = arguments
        .get("limit")
        .and_then(Value::as_u64)
        .map(|n| n as usize);
    let messages = state.db.list_messages(&session_id).map_err(sqlite_error)?;
    let total = messages.len();
    let messages = match limit {
        Some(n) => messages.into_iter().skip(total.saturating_sub(n)).collect(),
        None => messages,
    };
    let session = state
        .db
        .get_session(&session_id)
        .map_err(sqlite_error)?
        .expect("session was just verified to exist");
    Ok(serde_json::json!({
        "session": session,
        "messages": messages,
    }))
}

fn handle_tool_inspect_overseer(
    state: &AppState,
    arguments: &serde_json::Map<String, Value>,
) -> Result<Value, MethodError> {
    let limit = arguments
        .get("limit")
        .and_then(Value::as_u64)
        .map(|n| n as usize);
    let runs = if let Some(session_id_str) = arguments.get("session_id").and_then(Value::as_str) {
        let session_id = SessionId::from_str(session_id_str).map_err(|_| {
            (
                ERR_INVALID_PARAMS,
                format!("invalid session_id: {session_id_str}"),
                None,
            )
        })?;
        if state
            .db
            .get_session(&session_id)
            .map_err(sqlite_error)?
            .is_none()
        {
            return Err((
                ERR_INVALID_PARAMS,
                format!("session not found: {session_id}"),
                None,
            ));
        }
        state
            .db
            .list_overseer_runs(Some(&session_id), limit)
            .map_err(sqlite_error)?
    } else {
        state
            .db
            .list_overseer_runs(None, limit)
            .map_err(sqlite_error)?
    };
    Ok(serde_json::json!({ "runs": runs }))
}

fn handle_tool_inject_message(
    state: &AppState,
    arguments: &serde_json::Map<String, Value>,
) -> Result<Value, MethodError> {
    let session_id_str = require_str(arguments, "session_id")?;
    let session_id = SessionId::from_str(session_id_str).map_err(|_| {
        (
            ERR_INVALID_PARAMS,
            format!("invalid session_id: {session_id_str}"),
            None,
        )
    })?;
    if state
        .db
        .get_session(&session_id)
        .map_err(sqlite_error)?
        .is_none()
    {
        return Err((
            ERR_INVALID_PARAMS,
            format!("session not found: {session_id}"),
            None,
        ));
    }
    let content = require_str(arguments, "content")?;
    let role = parse_role(
        arguments
            .get("role")
            .and_then(Value::as_str)
            .unwrap_or("user"),
    )?;

    let message = Message {
        id: MessageId::new(),
        session_id,
        role,
        content: content.to_string(),
        tool_calls: Vec::new(),
        tool_results: Vec::new(),
        thinking: None,
        token_usage: None,
        created_at: Utc::now(),
    };
    state.db.insert_message(&message).map_err(sqlite_error)?;

    let existing = state
        .transcript_mgr
        .read_steps(&session_id, None)
        .map_err(sqlite_error)?;
    let entry = TranscriptEntry {
        step_index: existing.len(),
        timestamp: message.created_at,
        role,
        content: message.content.clone(),
        thinking: None,
        tool_calls: Vec::new(),
        token_usage: None,
        duration_ms: None,
    };
    state
        .transcript_mgr
        .append_step(&session_id, &entry)
        .map_err(|error| {
            (
                ERR_INTERNAL_ERROR,
                format!("transcript append error: {error}"),
                None,
            )
        })?;

    Ok(serde_json::json!({
        "id": message.id,
        "session_id": message.session_id,
        "role": message.role,
        "content": message.content,
        "created_at": message.created_at,
    }))
}

fn handle_tool_cancel_subagent(
    state: &AppState,
    arguments: &serde_json::Map<String, Value>,
) -> Result<Value, MethodError> {
    let session_id_str = require_str(arguments, "session_id")?;
    let session_id = SessionId::from_str(session_id_str).map_err(|_| {
        (
            ERR_INVALID_PARAMS,
            format!("invalid session_id: {session_id_str}"),
            None,
        )
    })?;

    let cancelled = {
        let map = state
            .active_cancellations
            .read()
            .expect("cancellation map lock poisoned");
        match map.get(&session_id) {
            Some(token) => {
                token.cancel();
                true
            }
            None => false,
        }
    };

    Ok(serde_json::json!({
        "cancelled": cancelled,
        "session_id": session_id,
    }))
}

// ---------------------------------------------------------------------------
// Error conversion
// ---------------------------------------------------------------------------

fn sqlite_error(error: ServerError) -> MethodError {
    (ERR_INTERNAL_ERROR, format!("database error: {error}"), None)
}

fn serialization_error(error: serde_json::Error) -> MethodError {
    (
        ERR_INTERNAL_ERROR,
        format!("serialization error: {error}"),
        None,
    )
}

// ---------------------------------------------------------------------------
// Axum HTTP handler
// ---------------------------------------------------------------------------

/// Axum handler for `POST /api/mcp`.
///
/// Extracts the JSON-RPC 2.0 request body, delegates to
/// [`handle_mcp_request`], and returns the JSON-RPC response. Malformed
/// request bodies are rejected by Axum's `Json` extractor with `400 Bad
/// Request` before this handler runs.
pub async fn mcp_handler(
    State(state): State<AppState>,
    JsonExtractor(request): JsonExtractor<JsonRpcRequest>,
) -> Json<JsonRpcResponse> {
    Json(handle_mcp_request(&state, request))
}

// ---------------------------------------------------------------------------
// (no further sections)
// ---------------------------------------------------------------------------
