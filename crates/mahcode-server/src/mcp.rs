//! Embedded Model Context Protocol (MCP) debugger server.
//!
//! Exposes standard MCP resources (`mahcode://sessions`,
//! `mahcode://transcript/{session_id}`) and debugging tools
//! (`debug_inspect_session`,
//! `debug_inject_message`, `debug_cancel_subagent`) over JSON-RPC 2.0 at
//! `POST /api/mcp`.
//!
//! All persistence access is synchronous (mutex-guarded SQLite), so
//! [`handle_mcp_request`] takes `&AppState` and returns a response
//! directly. [`mcp_handler`] is the thin Axum adapter for the HTTP route.

use std::str::FromStr;

use axum::{
    body::{Body, Bytes},
    extract::{Json as JsonExtractor, State},
    http::{HeaderMap, StatusCode, header::CONTENT_TYPE},
    response::{IntoResponse, Json, Response},
};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::TranscriptEntry;
use crate::error::ServerError;
use crate::routes::AppState;
use crate::scoped_tokens::ScopedMcpCaller;
use mahcode_core::stored_output::strip_image_data_urls;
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

pub const ERR_INTERNAL_ERROR: i64 = -32603;
pub const ERR_INVALID_PARAMS: i64 = -32602;
pub const ERR_FORBIDDEN: i64 = -32003;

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
    // JSON-RPC 2.0: a response carries exactly one of `result` / `error`.
    // Emitting `"error": null` makes strict MCP clients (e.g. Claude Code) reject it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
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
pub type MethodError = (i64, String, Option<Value>);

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
/// This is the protocol core: it has no Axum dependencies, so it can be
/// unit-tested directly without an HTTP stack.
pub async fn handle_mcp_request(state: &AppState, request: JsonRpcRequest) -> JsonRpcResponse {
    handle_mcp_request_streaming(state, request, None).await
}

/// Handle a JSON-RPC 2.0 request with an optional notification sink for
/// streaming `send_message` progress updates.
pub async fn handle_mcp_request_streaming(
    state: &AppState,
    request: JsonRpcRequest,
    sink_tx: Option<tokio::sync::mpsc::UnboundedSender<Value>>,
) -> JsonRpcResponse {
    handle_mcp_request_streaming_with_session(state, request, sink_tx, None, None).await
}

#[cfg(test)]
pub(crate) async fn handle_mcp_request_scoped(
    state: &AppState,
    request: JsonRpcRequest,
    session_id: Option<SessionId>,
    scoped: Option<&ScopedMcpCaller>,
) -> JsonRpcResponse {
    handle_mcp_request_streaming_with_session(state, request, None, session_id, scoped).await
}

async fn handle_mcp_request_streaming_with_session(
    state: &AppState,
    request: JsonRpcRequest,
    sink_tx: Option<tokio::sync::mpsc::UnboundedSender<Value>>,
    session_id: Option<SessionId>,
    scoped: Option<&ScopedMcpCaller>,
) -> JsonRpcResponse {
    let id = request.id;
    let effective_session_id = match scoped {
        Some(caller) => {
            if let Some(header_sid) = session_id
                && header_sid != caller.session_id
            {
                return error_response(
                    id,
                    ERR_FORBIDDEN,
                    "session id header does not match scoped token",
                    None,
                );
            }
            Some(caller.session_id)
        }
        None => session_id,
    };
    let stream_sink = sink_tx.map(|tx| {
        let req_id = id.clone().unwrap_or(Value::Null);
        crate::mcp_stream::StreamSink::new(tx, req_id)
    });
    let result = if let Some(caller) = scoped {
        match request.method.as_str() {
            "initialize" => Ok(handle_initialize()),
            "ping" => Ok(handle_ping()),
            method if method.starts_with("notifications/") => Ok(serde_json::json!({})),
            "resources/list" => Ok(serde_json::json!({ "resources": [] })),
            "resources/templates/list" => Ok(serde_json::json!({ "resourceTemplates": [] })),
            "prompts/list" => Ok(serde_json::json!({ "prompts": [] })),
            "tools/list" => {
                let mut list = crate::bot_catalog::tools_list_for(state, effective_session_id);
                if let Some(tools) = list["tools"].as_array_mut() {
                    tools.extend(crate::personal::lock::mcp::schemas(state, effective_session_id));
                }
                Ok(filter_tools_list(list, &caller.allowed_tools))
            }
            "tools/call" => match request.params.as_ref() {
                Some(params) => {
                    let tool_name = params.get("name").and_then(Value::as_str);
                    if let Some(name) = tool_name
                        && !caller.allowed_tools.iter().any(|t| t == name)
                    {
                        Err((
                            ERR_FORBIDDEN,
                            format!("tool `{name}` is not permitted for this scoped token"),
                            None,
                        ))
                    } else if let Some(result) = crate::personal::lock::mcp::call(
                        state,
                        effective_session_id,
                        tool_name.unwrap_or_default(),
                        params.get("arguments").cloned().unwrap_or_else(|| serde_json::json!({})),
                    )
                    .await
                    {
                        Ok(result)
                    } else {
                        handle_tools_call(state, params, stream_sink, effective_session_id).await
                    }
                }
                None => {
                    return error_response(
                        id,
                        ERR_INVALID_PARAMS,
                        "tools/call requires `name` and `arguments` parameters",
                        None,
                    );
                }
            },
            method if method.starts_with("resources/") || method.starts_with("prompts/") => Err((
                ERR_FORBIDDEN,
                format!("method `{method}` is not permitted for this scoped token"),
                None,
            )),
            method => Err((
                ERR_METHOD_NOT_FOUND,
                format!("method not found: {method}"),
                None,
            )),
        }
    } else {
        match request.method.as_str() {
            "initialize" => Ok(handle_initialize()),
            "ping" => Ok(handle_ping()),
            method if method.starts_with("notifications/") => Ok(serde_json::json!({})),
            "resources/list" => Ok(handle_resources_list()),
            "resources/templates/list" => Ok(serde_json::json!({ "resourceTemplates": [] })),
            "prompts/list" => Ok(serde_json::json!({ "prompts": [] })),
            "resources/read"
                if effective_session_id
                    .and_then(|id| crate::personal::policy_for(&state.db, id))
                    .is_some_and(|p| !p.allows(crate::personal::permissions::Permission::Mahcode)) =>
            {
                Err((ERR_FORBIDDEN, "not available to this bot".to_string(), None))
            }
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
            "tools/list" => Ok(crate::bot_catalog::tools_list_for(state, effective_session_id)),
            "tools/call" => match request.params.as_ref() {
                Some(params) => {
                    handle_tools_call(state, params, stream_sink, effective_session_id).await
                }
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
        }
    };
    match result {
        Ok(value) => ok_response(id, value),
        Err((code, message, data)) => error_response(id, code, message, data),
    }
}

fn filter_tools_list(list: Value, allowed_tools: &[String]) -> Value {
    let tools = list
        .get("tools")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter(|tool| {
                    tool.get("name")
                        .and_then(Value::as_str)
                        .is_some_and(|name| allowed_tools.iter().any(|t| t == name))
                })
                .cloned()
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    serde_json::json!({ "tools": tools })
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

/// Run one catalog tool for an in-process caller, returning the MCP
/// `tools/call` result object ([`crate::native_mcp`]).
pub(crate) async fn call_tool(
    state: &AppState,
    name: &str,
    arguments: serde_json::Map<String, Value>,
    caller: SessionId,
) -> Result<Value, MethodError> {
    let params = serde_json::json!({ "name": name, "arguments": arguments });
    handle_tools_call(state, &params, None, Some(caller)).await
}

pub(crate) fn handle_tools_list(state: &AppState) -> Value {
    let mut tools = vec![
        serde_json::json!({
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
        }),
        serde_json::json!({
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
        }),
        serde_json::json!({
            "name": "debug_cancel_subagent",
            "description": "Stops the session and all its subagents, discards queued messages, and blocks the watchdog until a new message arrives.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "session_id": { "type": "string" },
                },
                "required": ["session_id"],
            },
        }),
    ];

    tools.extend(crate::mcp_tools::tools_catalog());
    tools.extend(crate::session_ttl::tools_catalog());
    tools.extend(crate::browser_pin::tools_catalog());
    tools.extend(crate::mcp_relay_tools::tools_catalog());
    tools.extend(crate::mcp_automation_tools::tools_catalog());
    tools.extend(crate::mcp_bot_tools::tools_catalog());
    tools.extend(crate::telegram::tool::tools_catalog());
    tools.extend(crate::mcp_memory_tools::tools_catalog(state));
    tools.extend(crate::mcp_permission_prompt::tools_catalog());

    serde_json::json!({ "tools": tools })
}

/// `tools/call` — invoke one of the embedded debugging tools.
async fn handle_tools_call(
    state: &AppState,
    params: &Value,
    stream_sink: Option<crate::mcp_stream::StreamSink>,
    session_id: Option<SessionId>,
) -> Result<Value, MethodError> {
    let name = params.get("name").and_then(Value::as_str).ok_or_else(|| {
        (
            ERR_INVALID_PARAMS,
            "tools/call requires a `name` string parameter".to_string(),
            None,
        )
    })?;
    let mut arguments = params
        .get("arguments")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    // It asks for itself who may use it, and its answer is the caller's own.
    if name == crate::personal::skills::tool::NAME {
        return Ok(crate::personal::skills::tool::call_mcp(state, session_id, &arguments).await);
    }
    // A private bot stays listed and reachable for other bots: only its chat is
    // hidden. These two name bots and return nothing from a chat.
    let between_bots = matches!(
        name,
        crate::personal::messages::tool::MESSAGE | crate::personal::messages::tool::TELL
    );
    if let Err(message) = crate::personal::guard::check(state, session_id, name, &mut arguments)
        .and_then(|()| match between_bots {
            true => Ok(()),
            false => crate::privacy::tools::check(state, session_id, &arguments),
        })
    {
        return Ok(to_call_tool_error(message));
    }

    let tool_result = match name {
        "debug_inspect_session" => handle_tool_inspect_session(state, &arguments),
        "debug_inject_message" => handle_tool_inject_message(state, &arguments),
        "debug_cancel_subagent" => handle_tool_cancel_subagent(state, &arguments).await,
        "search_sessions" => crate::mcp_tools::handle_search_sessions(state, &arguments),
        "get_session_logs" => crate::mcp_tools::handle_get_session_logs(state, &arguments),
        "create_session" => {
            crate::mcp_send_message::create_session_with_prompt(state, &arguments, session_id)
                .await
        }
        "set_session_ttl" => crate::session_ttl::handle_set_session_ttl(state, &arguments),
        "send_message" => {
            crate::mcp_send_message::handle_send_message(state, &arguments, stream_sink, session_id)
                .await
        }
        "wait_for_session" | "wait_idle" => {
            crate::bot_wait::handle_wait(state, &arguments, session_id).await
        }
        "get_session_status" => crate::bot_wait::handle_status(state, &arguments, session_id),
        "get_models" => crate::mcp_tools::handle_get_models(state, &arguments),
        crate::telegram::tool::NAME => crate::telegram::tool::call(state, &arguments, session_id)
            .await
            .map_err(|message| (ERR_INVALID_PARAMS, message, None)),
        crate::personal::messages::tool::MESSAGE | crate::personal::messages::tool::TELL => {
            crate::personal::messages::tool::call(state, name, &arguments, session_id)
                .await
                .map_err(|message| (ERR_INVALID_PARAMS, message, None))
        }
        "register_model" => crate::mcp_tools::handle_register_model(state, &arguments),
        "permission_prompt" => {
            crate::mcp_permission_prompt::handle_permission_prompt(state, session_id, &arguments)
                .await
        }
        other => match crate::browser_pin::call(state, other, &arguments).await {
            Some(result) => result,
            None => match crate::mcp_relay_tools::call(state, other, &arguments).await {
                Some(result) => result,
                None => match crate::mcp_automation_tools::call(state, other, &arguments) {
                    Some(result) => result,
                    None => match crate::mcp_bot_tools::call(state, other, &arguments, session_id).await {
                        Some(result) => result,
                        None => match crate::mcp_memory_tools::call(state, other, &arguments) {
                            Some(result) => result,
                            None => return Err((ERR_INVALID_PARAMS, format!("unknown tool: {other}"), None)),
                        },
                    },
                },
            },
        },
    };

    if name == "create_automation"
        && let Ok(created) = &tool_result
        && let Some(caller) = session_id
    {
        crate::personal::messages::tool::limit_new_schedule(state, caller, created);
    }

    Ok(match tool_result {
        Ok(mut value) => {
            if name == "memory_remember"
                && value["deduped"] == false
                && let Some(id) = value["memory"]["id"].as_str()
            {
                crate::privacy::tools::note_memory(state, session_id, id);
            }
            if !between_bots {
                crate::privacy::tools::scrub(state, session_id, &mut value);
            }
            to_call_tool_result(value)
        }
        Err((_code, message, _data)) => to_call_tool_error(message),
    })
}

pub(crate) fn to_call_tool_result(value: Value) -> Value {
    let text = serde_json::to_string_pretty(&value).unwrap_or_else(|_| value.to_string());
    let mut out = serde_json::json!({
        "content": [ { "type": "text", "text": text } ],
        "isError": false,
    });
    if value.is_object() {
        out["structuredContent"] = value; // newer clients use this; older ones ignore it
    }
    out
}

pub(crate) fn to_call_tool_error(message: impl Into<String>) -> Value {
    serde_json::json!({
        "content": [ { "type": "text", "text": message.into() } ],
        "isError": true,
    })
}

/// Extract a required string argument, or an invalid-params error.
pub fn require_str<'a>(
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
    let mut messages: Vec<_> = match limit {
        Some(n) => messages.into_iter().skip(total.saturating_sub(n)).collect(),
        None => messages,
    };
    // The reader is a model: stored image data would only fill its context.
    for message in &mut messages {
        message.content = strip_image_data_urls(&message.content).into_owned();
        for result in message.tool_calls.iter_mut().filter_map(|c| c.result.as_mut()) {
            *result = strip_image_data_urls(result).into_owned();
        }
    }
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
    if role == Role::User {
        crate::message_origin::publish_user_message_added(state, &message);
    }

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

async fn handle_tool_cancel_subagent(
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

    // Unknown sessions keep the historical `cancelled: false` answer.
    let outcome = match crate::session_stop::stop_session(state, session_id).await {
        Ok(outcome) => outcome,
        Err(crate::ServerError::NotFoundSession(_)) => Default::default(),
        Err(error) => return Err(sqlite_error(error)),
    };

    Ok(serde_json::json!({
        "cancelled": outcome.cancelled(),
        "session_id": session_id,
        "sessions": outcome.sessions,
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

struct AbortOnDrop(tokio::task::JoinHandle<()>);

impl Drop for AbortOnDrop {
    fn drop(&mut self) {
        self.0.abort();
    }
}

struct NdjsonStream {
    rx: tokio::sync::mpsc::UnboundedReceiver<Value>,
    _guard: AbortOnDrop,
}

impl futures_util::Stream for NdjsonStream {
    type Item = Result<Bytes, std::convert::Infallible>;

    fn poll_next(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Option<Self::Item>> {
        match self.rx.poll_recv(cx) {
            std::task::Poll::Ready(Some(val)) => {
                let mut bytes = serde_json::to_vec(&val).unwrap_or_else(|_| b"{}".to_vec());
                bytes.push(b'\n');
                std::task::Poll::Ready(Some(Ok(Bytes::from(bytes))))
            }
            std::task::Poll::Ready(None) => std::task::Poll::Ready(None),
            std::task::Poll::Pending => std::task::Poll::Pending,
        }
    }
}

fn should_stream_ndjson(headers: &HeaderMap, request: &JsonRpcRequest) -> bool {
    let accepts_ndjson = headers
        .get_all(axum::http::header::ACCEPT)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .any(|s| s.contains("application/x-ndjson"));
    if !accepts_ndjson || request.method != "tools/call" {
        return false;
    }
    request.params.as_ref().is_some_and(|p| {
        p.get("name").and_then(Value::as_str) == Some("send_message")
            && p.get("arguments").is_some_and(|args| {
                args.get("stream").and_then(Value::as_bool) == Some(true)
                    && args.get("wait").and_then(Value::as_bool) == Some(true)
            })
    })
}

/// Axum handler for `POST /api/mcp`.
///
/// Extracts the JSON-RPC 2.0 request body, delegates to
/// [`handle_mcp_request`], and returns the JSON-RPC response. When `Accept`
/// includes `application/x-ndjson` and the request is a streaming `send_message`
/// call (`stream: true`, `wait: true`), responds with a chunked
/// `application/x-ndjson` stream of `notifications/session_stream` lines
/// followed by the final JSON-RPC response line.
pub async fn mcp_handler(
    State(state): State<AppState>,
    headers: HeaderMap,
    scoped: Option<axum::Extension<ScopedMcpCaller>>,
    JsonExtractor(request): JsonExtractor<JsonRpcRequest>,
) -> Response {
    let scoped = scoped.map(|axum::Extension(caller)| caller);
    let raw_header = headers.get(crate::external_permissions::MCP_SESSION_HEADER);
    let session_id = raw_header
        .and_then(|v| v.to_str().ok())
        .and_then(|s| SessionId::from_str(s.trim()).ok());
    if scoped.is_some() && raw_header.is_some() && session_id.is_none() {
        return Json(error_response(
            request.id,
            ERR_FORBIDDEN,
            "invalid session id header for scoped token",
            None,
        ))
        .into_response();
    }
    // A notification gets no body; strict clients (Codex) drop one that does.
    if request.id.is_none() && request.method.starts_with("notifications/") {
        return StatusCode::ACCEPTED.into_response();
    }
    if !should_stream_ndjson(&headers, &request) {
        return Json(
            handle_mcp_request_streaming_with_session(
                &state,
                request,
                None,
                session_id,
                scoped.as_ref(),
            )
            .await,
        )
        .into_response();
    }

    let (tx, rx) = tokio::sync::mpsc::unbounded_channel::<Value>();
    let task_tx = tx.clone();
    let handle = tokio::spawn(async move {
        let response = handle_mcp_request_streaming_with_session(
            &state,
            request,
            Some(task_tx),
            session_id,
            scoped.as_ref(),
        )
        .await;
        if let Ok(val) = serde_json::to_value(&response) {
            let _ = tx.send(val);
        }
    });

    Response::builder()
        .status(StatusCode::OK)
        .header(CONTENT_TYPE, "application/x-ndjson")
        .body(Body::from_stream(NdjsonStream {
            rx,
            _guard: AbortOnDrop(handle),
        }))
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}

// ---------------------------------------------------------------------------
// (no further sections)
// ---------------------------------------------------------------------------
