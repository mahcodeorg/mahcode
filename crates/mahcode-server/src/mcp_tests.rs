//! Unit tests for the embedded MCP server.
//!
//! Exercises [`crate::mcp::handle_mcp_request`] directly against an
//! in-memory database, so no HTTP stack or network port is required. One
//! test at the end additionally drives [`crate::routes::build_router`] to
//! confirm the `POST /api/mcp` route is mounted.

use std::collections::HashMap;
use std::str::FromStr;
use std::sync::{Arc, RwLock};

use axum::body::{Body, to_bytes};
use axum::http::{Method, Request, StatusCode, header::CONTENT_TYPE};
use chrono::Utc;
use mahcode_agent::CancellationToken;
use mahcode_core::{Message, MessageId, Role, Session, SessionId, SessionStatus};
use serde_json::Value;
use tempfile::TempDir;
use tower::ServiceExt;

use super::mcp::{JsonRpcRequest, JsonRpcResponse};
use super::routes::{AppState, build_router};
use super::{Database, TranscriptEntry, TranscriptManager, handle_mcp_request};
use crate::ProjectRecord;

const TEST_PROJECT_ID: &str = "proj-mcp-001";
const TEST_SESSION_ID_STR: &str = "11111111-1111-1111-1111-111111111111";

fn test_session_id() -> SessionId {
    SessionId::from_str(TEST_SESSION_ID_STR).expect("test constant is a valid UUID")
}

// ---------------------------------------------------------------------------
// Harness
// ---------------------------------------------------------------------------

struct Harness {
    state: AppState,
    _temp_dir: TempDir, // keeps the transcript base directory alive
}

fn harness() -> Harness {
    let db = Arc::new(Database::open_in_memory().expect("in-memory database opens"));
    let temp_dir = TempDir::new().expect("transcript base directory is created");
    let transcript_mgr = Arc::new(TranscriptManager::new(temp_dir.path()));
    let cancellations: Arc<RwLock<HashMap<SessionId, CancellationToken>>> = Arc::default();

    let session_id = test_session_id();

    db.insert_project(&ProjectRecord {
        id: TEST_PROJECT_ID.to_string(),
        path: "/tmp/mahcode-mcp-test".to_string(),
        name: "mcp test".to_string(),
        created_at: Utc::now(),
    })
    .expect("seed project");

    db.insert_session(&Session {
        id: session_id,
        project_id: TEST_PROJECT_ID.to_string(),
        parent_session_id: None,
        agent: "claude".to_string(),
        title: Some("mcp test session".to_string()),
        status: SessionStatus::Running,
        messages: Vec::new(),
        created_at: Utc::now(),
        updated_at: Utc::now(),
    })
    .expect("seed session");

    Harness {
        state: AppState {
            db: Arc::clone(&db),
            transcript_mgr: Arc::clone(&transcript_mgr),
            active_cancellations: Arc::clone(&cancellations),
            child_controls: Default::default(),
            todo_tools: Arc::default(),
            active_steers: Arc::default(),
        active_migrations: Default::default(),
            permission_service: Arc::new(crate::PermissionCoordinator::new()),
            provider: None,
            wirellm_url: None,
            wirellm_key: None,
            models: Default::default(),
            discovered_models: Arc::default(),
            default_model: None,
            max_provider_retries: 10,
            event_bus: Default::default(),
            relay: Default::default(),
            web_provider: Arc::new(crate::web_provider::WebProvider::unavailable_for_tests()),
        antigravity_quota: crate::antigravity_quota::AntigravityQuotaCache::new(),
        opencode_quota: crate::opencode_quota::OpenCodeQuotaCache::new(),
        processes: crate::process_registry::ProcessRegistry::in_memory_for_tests(),
        terminals: std::sync::Arc::new(crate::terminals::TerminalRegistry::in_memory_for_tests()),
        },
        _temp_dir: temp_dir,
    }
}

// ---------------------------------------------------------------------------
// Request helper
// ---------------------------------------------------------------------------

/// Dispatch a JSON-RPC request through [`handle_mcp_request`] with id `1`.
fn mcp(state: &AppState, method: &str, params: Option<Value>) -> JsonRpcResponse {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(handle_mcp_request(
            state,
            JsonRpcRequest {
                jsonrpc: "2.0".to_string(),
                id: Some(Value::from(1)),
                method: method.to_string(),
                params,
            },
        ))
}

fn result_of(resp: &JsonRpcResponse) -> &Value {
    resp.result.as_ref().expect("response carries a result")
}

fn tool_result_of(resp: &JsonRpcResponse) -> &Value {
    let result = result_of(resp);
    result.get("structuredContent").unwrap_or(result)
}

// ---------------------------------------------------------------------------
// Protocol methods
// ---------------------------------------------------------------------------

#[test]
fn initialize_handshake() {
    let harness = harness();
    let resp = mcp(&harness.state, "initialize", None);

    assert_eq!(resp.jsonrpc, "2.0");
    assert_eq!(resp.id, Some(Value::from(1)));
    assert!(resp.error.is_none());

    let result = result_of(&resp);
    assert_eq!(
        result.get("protocolVersion").and_then(Value::as_str),
        Some("2024-11-05")
    );
    let server_info = result
        .get("serverInfo")
        .and_then(Value::as_object)
        .expect("serverInfo is present");
    assert_eq!(
        server_info.get("name").and_then(Value::as_str),
        Some("mahcode-mcp")
    );
    assert_eq!(
        server_info.get("version").and_then(Value::as_str),
        Some("0.1.0")
    );
    let capabilities = result
        .get("capabilities")
        .and_then(Value::as_object)
        .expect("capabilities is present");
    assert!(capabilities.get("resources").is_some());
    assert!(capabilities.get("tools").is_some());
}

#[test]
fn ping() {
    let resp = mcp(&harness().state, "ping", None);

    assert!(resp.error.is_none());
    assert_eq!(resp.result, Some(serde_json::json!({})));
}

#[test]
fn notifications_initialized_succeeds_unscoped() {
    let harness = harness();
    let resp = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(handle_mcp_request(
            &harness.state,
            JsonRpcRequest {
                jsonrpc: "2.0".to_string(),
                id: None,
                method: "notifications/initialized".to_string(),
                params: None,
            },
        ));

    assert!(
        resp.error.is_none(),
        "notifications/initialized must not error on unscoped path: {:?}",
        resp.error
    );
    assert_eq!(resp.result, Some(serde_json::json!({})));
    assert_eq!(resp.id, None);
}

/// JSON-RPC 2.0 responses carry exactly one of `result` / `error`. A success
/// with `"error": null` is rejected by strict MCP clients (Claude Code).
#[test]
fn wire_format_omits_absent_result_or_error() {
    let ok = serde_json::to_value(mcp(&harness().state, "ping", None)).expect("serialize");
    let ok = ok.as_object().expect("object");
    assert!(ok.contains_key("result"));
    assert!(
        !ok.contains_key("error"),
        "success must not carry an error key: {ok:?}"
    );

    let err =
        serde_json::to_value(mcp(&harness().state, "no/such/method", None)).expect("serialize");
    let err = err.as_object().expect("object");
    assert!(err.contains_key("error"));
    assert!(
        !err.contains_key("result"),
        "error must not carry a result key: {err:?}"
    );

    // Responses without the absent member still deserialize (e.g. from mcp_client).
    let back: JsonRpcResponse =
        serde_json::from_str(r#"{"jsonrpc":"2.0","id":1,"result":{}}"#).expect("deserialize");
    assert!(back.error.is_none() && back.result.is_some());
}

#[test]
fn resources_list() {
    let resp = mcp(&harness().state, "resources/list", None);

    let resources = result_of(&resp)
        .get("resources")
        .and_then(Value::as_array)
        .expect("resources is an array");
    let uris: Vec<&str> = resources
        .iter()
        .filter_map(|r| r.get("uri").and_then(Value::as_str))
        .collect();
    assert!(uris.contains(&"mahcode://sessions"));
    assert!(uris.contains(&"mahcode://transcript/{session_id}"));
    assert!(!uris.contains(&"mahcode://overseer/runs"));
    let mime_types: Vec<&str> = resources
        .iter()
        .filter_map(|r| r.get("mimeType").and_then(Value::as_str))
        .collect();
    assert!(mime_types.contains(&"application/json"));
    assert!(mime_types.contains(&"application/x-jsonlines"));
}

#[test]
fn resources_read_sessions() {
    let harness = harness();
    let resp = mcp(
        &harness.state,
        "resources/read",
        Some(serde_json::json!({ "uri": "mahcode://sessions" })),
    );

    let sessions = result_of(&resp)
        .as_array()
        .expect("sessions response is a JSON array");
    assert_eq!(sessions.len(), 1);
    assert_eq!(
        sessions[0].get("id").and_then(Value::as_str),
        Some(TEST_SESSION_ID_STR)
    );
    assert_eq!(
        sessions[0].get("agent").and_then(Value::as_str),
        Some("claude")
    );
}

#[test]
fn resources_read_transcript() {
    let harness = harness();
    let session_id = test_session_id();
    harness
        .state
        .transcript_mgr
        .append_step(
            &session_id,
            &TranscriptEntry {
                step_index: 0,
                timestamp: Utc::now(),
                role: Role::User,
                content: "injected transcript step".to_string(),
                thinking: None,
                tool_calls: Vec::new(),
                token_usage: None,
                duration_ms: None,
            },
        )
        .expect("append step");

    let resp = mcp(
        &harness.state,
        "resources/read",
        Some(serde_json::json!({ "uri": format!("mahcode://transcript/{TEST_SESSION_ID_STR}") })),
    );

    let body = result_of(&resp)
        .as_str()
        .expect("transcript is a JSONL string");
    assert!(!body.is_empty());
    let line = body.lines().next().expect("at least one transcript line");
    let entry: TranscriptEntry =
        serde_json::from_str(line).expect("line parses as transcript entry");
    assert_eq!(entry.content, "injected transcript step");
    assert_eq!(entry.role, Role::User);
}

// ---------------------------------------------------------------------------
// Debugging tools: list
// ---------------------------------------------------------------------------

#[test]
fn tools_list() {
    let resp = mcp(&harness().state, "tools/list", None);

    let tools = result_of(&resp)
        .get("tools")
        .and_then(Value::as_array)
        .expect("tools is an array");
    #[cfg(all(unix, feature = "browser"))]
    let expected_tool_count = 38;
    #[cfg(not(all(unix, feature = "browser")))]
    let expected_tool_count = 36;
    assert_eq!(tools.len(), expected_tool_count);
    let names: Vec<&str> = tools
        .iter()
        .filter_map(|t| t.get("name").and_then(Value::as_str))
        .collect();
    assert!(names.contains(&"permission_prompt"), "permission_prompt");
    assert!(names.contains(&"list_bots"), "list_bots");
    for memory_tool in ["memory_search", "memory_remember"] {
        assert!(names.contains(&memory_tool), "{memory_tool}");
    }
    #[cfg(all(unix, feature = "browser"))]
    for browser_tool in ["list_browsers", "pin_browser"] {
        assert!(names.contains(&browser_tool), "{browser_tool}");
    }
    for relay_tool in ["relay_status", "relay_list_devices", "relay_revoke_device"] {
        assert!(names.contains(&relay_tool), "{relay_tool}");
    }
    assert!(
        !names.iter().any(|name| name.starts_with("relay_")
            && ["connect", "pair", "approve", "disconnect"].iter().any(|word| name.contains(word))),
        "no MCP tool may grant relay access"
    );
    for expected in [
        "debug_inspect_session",
        "debug_inject_message",
        "debug_cancel_subagent",
        "search_sessions",
        "get_session_logs",
        "create_session",
        "set_session_ttl",
        "send_message",
        "get_session_status",
        "wait_for_session",
        "wait_idle",
        "get_models",
        "register_model",
    ] {
        assert!(names.contains(&expected), "missing tool {expected}");
    }
    for tool in tools {
        let schema = tool
            .get("inputSchema")
            .and_then(Value::as_object)
            .expect("tool declares an inputSchema object");
        assert!(
            schema
                .get("properties")
                .and_then(Value::as_object)
                .is_some()
        );
        assert!(schema.get("required").and_then(Value::as_array).is_some());
    }
}

// ---------------------------------------------------------------------------
// Debugging tools: call
// ---------------------------------------------------------------------------

#[test]
fn tools_call_debug_inspect_session() {
    let harness = harness();
    let resp = mcp(
        &harness.state,
        "tools/call",
        Some(serde_json::json!({
            "name": "debug_inspect_session",
            "arguments": { "session_id": TEST_SESSION_ID_STR },
        })),
    );

    let result = tool_result_of(&resp);
    let session = result
        .get("session")
        .expect("inspect returns session metadata");
    assert_eq!(
        session.get("id").and_then(Value::as_str),
        Some(TEST_SESSION_ID_STR)
    );
    assert_eq!(session.get("agent").and_then(Value::as_str), Some("claude"));
    let messages = result
        .get("messages")
        .and_then(Value::as_array)
        .expect("inspect returns message list");
    assert!(messages.is_empty());
}

#[test]
fn tools_call_debug_inspect_session_limits_messages() {
    let harness = harness();
    let session_id = test_session_id();
    harness
        .state
        .db
        .insert_message(&Message {
            id: MessageId::new(),
            session_id,
            role: Role::User,
            content: "one".to_string(),
            tool_calls: Vec::new(),
            tool_results: Vec::new(),
            thinking: None,
            token_usage: None,
            created_at: Utc::now(),
        })
        .expect("insert message one");
    harness
        .state
        .db
        .insert_message(&Message {
            id: MessageId::new(),
            session_id,
            role: Role::Assistant,
            content: "two".to_string(),
            tool_calls: Vec::new(),
            tool_results: Vec::new(),
            thinking: None,
            token_usage: None,
            created_at: Utc::now(),
        })
        .expect("insert message two");

    let resp = mcp(
        &harness.state,
        "tools/call",
        Some(serde_json::json!({
            "name": "debug_inspect_session",
            "arguments": { "session_id": TEST_SESSION_ID_STR, "limit": 1 },
        })),
    );

    let messages = tool_result_of(&resp)
        .get("messages")
        .and_then(Value::as_array)
        .expect("inspect returns message list");
    assert_eq!(messages.len(), 1);
    assert_eq!(
        messages[0].get("content").and_then(Value::as_str),
        Some("two")
    );
}

#[test]
fn tools_call_debug_inject_message_persists() {
    let harness = harness();
    let session_id = test_session_id();
    let resp = mcp(
        &harness.state,
        "tools/call",
        Some(serde_json::json!({
            "name": "debug_inject_message",
            "arguments": {
                "session_id": TEST_SESSION_ID_STR,
                "content": "injected user message",
                "role": "user",
            },
        })),
    );

    let result = tool_result_of(&resp);
    assert_eq!(
        result.get("content").and_then(Value::as_str),
        Some("injected user message")
    );
    assert_eq!(result.get("role").and_then(Value::as_str), Some("user"));
    assert!(result.get("id").and_then(Value::as_str).is_some());

    // persisted to the messages table.
    let messages = harness
        .state
        .db
        .list_messages(&session_id)
        .expect("list messages");
    assert_eq!(messages.len(), 1);
    assert_eq!(messages[0].content, "injected user message");
    assert_eq!(messages[0].role, Role::User);

    // appended to the JSONL transcript.
    let steps = harness
        .state
        .transcript_mgr
        .read_steps(&session_id, None)
        .expect("read transcript");
    assert_eq!(steps.len(), 1);
    assert_eq!(steps[0].content, "injected user message");
    assert_eq!(steps[0].role, Role::User);
}

#[test]
fn tools_call_debug_inject_message_defaults_role_to_user() {
    let harness = harness();
    let session_id = test_session_id();
    let resp = mcp(
        &harness.state,
        "tools/call",
        Some(serde_json::json!({
            "name": "debug_inject_message",
            "arguments": { "session_id": TEST_SESSION_ID_STR, "content": "plain user message" },
        })),
    );

    assert_eq!(
        tool_result_of(&resp).get("role").and_then(Value::as_str),
        Some("user")
    );
    let messages = harness
        .state
        .db
        .list_messages(&session_id)
        .expect("list messages");
    assert_eq!(messages[0].role, Role::User);
}

#[test]
fn tools_call_debug_cancel_subagent() {
    let harness = harness();
    let session_id = test_session_id();
    let token = CancellationToken::new();
    harness
        .state
        .active_cancellations
        .write()
        .expect("cancellation map lock poisoned")
        .insert(session_id, token.clone());

    // cancelling an active token reports success and flips the shared flag.
    let resp = mcp(
        &harness.state,
        "tools/call",
        Some(serde_json::json!({
            "name": "debug_cancel_subagent",
            "arguments": { "session_id": TEST_SESSION_ID_STR },
        })),
    );
    let result = tool_result_of(&resp);
    assert_eq!(result.get("cancelled").and_then(Value::as_bool), Some(true));
    assert!(
        token.is_cancelled(),
        "the shared CancellationToken observes cancellation"
    );
    let sessions = result
        .get("sessions")
        .and_then(Value::as_array)
        .expect("cancel reports the stopped session tree");
    assert_eq!(sessions.len(), 1);
    assert_eq!(
        harness.state.db.stop_latch_source(&session_id).unwrap(),
        Some(crate::db::SessionStopSource::ManualUser),
        "an MCP cancel latches the session like the HTTP and websocket stops"
    );

    // an unknown session reports not cancelled without erroring.
    let unknown = SessionId::new();
    let resp = mcp(
        &harness.state,
        "tools/call",
        Some(serde_json::json!({
            "name": "debug_cancel_subagent",
            "arguments": { "session_id": unknown.to_string() },
        })),
    );
    assert_eq!(
        tool_result_of(&resp).get("cancelled").and_then(Value::as_bool),
        Some(false)
    );
}

// ---------------------------------------------------------------------------
// Error handling
// ---------------------------------------------------------------------------

#[test]
fn unknown_method_returns_method_not_found() {
    let resp = mcp(&harness().state, "no_such_method", None);

    assert!(resp.result.is_none());
    let error = resp.error.expect("error response");
    assert_eq!(error.code, -32601);
    assert!(error.message.contains("no_such_method"));
    assert_eq!(resp.id, Some(Value::from(1)));
}

#[test]
fn invalid_arguments_return_invalid_params() {
    let harness = harness();

    // resources/read without a uri (protocol error).
    let resp = mcp(
        &harness.state,
        "resources/read",
        Some(serde_json::json!({})),
    );
    assert_eq!(resp.error.as_ref().map(|e| e.code), Some(-32602));

    // tools/call without a name (protocol error).
    let resp = mcp(&harness.state, "tools/call", Some(serde_json::json!({})));
    assert_eq!(resp.error.as_ref().map(|e| e.code), Some(-32602));

    // unknown tool (protocol error).
    let resp = mcp(
        &harness.state,
        "tools/call",
        Some(serde_json::json!({
            "name": "debug_does_not_exist",
            "arguments": {},
        })),
    );
    assert_eq!(resp.error.as_ref().map(|e| e.code), Some(-32602));

    // debug_inject_message without content reports tool-level error (isError: true).
    let resp = mcp(
        &harness.state,
        "tools/call",
        Some(serde_json::json!({
            "name": "debug_inject_message",
            "arguments": { "session_id": TEST_SESSION_ID_STR },
        })),
    );
    assert!(resp.error.is_none());
    let res = result_of(&resp);
    assert_eq!(res.get("isError").and_then(Value::as_bool), Some(true));
    assert!(
        res.pointer("/content/0/text")
            .and_then(Value::as_str)
            .unwrap()
            .contains("content")
    );

    // invalid session id reports tool-level error (isError: true).
    let resp = mcp(
        &harness.state,
        "tools/call",
        Some(serde_json::json!({
            "name": "debug_inspect_session",
            "arguments": { "session_id": "not-a-uuid" },
        })),
    );
    assert!(resp.error.is_none());
    let res = result_of(&resp);
    assert_eq!(res.get("isError").and_then(Value::as_bool), Some(true));
    assert!(
        res.pointer("/content/0/text")
            .and_then(Value::as_str)
            .unwrap()
            .contains("invalid session_id")
    );
}

#[test]
fn tools_call_debug_inject_message_rejects_invalid_role() {
    let resp = mcp(
        &harness().state,
        "tools/call",
        Some(serde_json::json!({
            "name": "debug_inject_message",
            "arguments": { "session_id": TEST_SESSION_ID_STR, "content": "hi", "role": "alien" },
        })),
    );
    assert!(resp.error.is_none());
    let res = result_of(&resp);
    assert_eq!(res.get("isError").and_then(Value::as_bool), Some(true));
    assert!(
        res.pointer("/content/0/text")
            .and_then(Value::as_str)
            .unwrap()
            .contains("invalid role")
    );
}

#[test]
fn tools_call_conforms_to_call_tool_result_spec() {
    let harness = harness();
    let resp = mcp(
        &harness.state,
        "tools/call",
        Some(serde_json::json!({
            "name": "debug_inspect_session",
            "arguments": { "session_id": TEST_SESSION_ID_STR },
        })),
    );

    assert!(resp.error.is_none());
    let result = result_of(&resp);
    assert_eq!(result.get("isError").and_then(Value::as_bool), Some(false));
    let content = result
        .get("content")
        .and_then(Value::as_array)
        .expect("content is array");
    assert_eq!(content.len(), 1);
    assert_eq!(
        content[0].get("type").and_then(Value::as_str),
        Some("text")
    );
    let text = content[0]
        .get("text")
        .and_then(Value::as_str)
        .expect("text is string");
    assert!(text.contains(TEST_SESSION_ID_STR));
    let structured = result
        .get("structuredContent")
        .and_then(Value::as_object)
        .expect("structuredContent is object");
    assert!(structured.contains_key("session"));
    assert!(structured.contains_key("messages"));
}

#[test]
fn tools_call_tool_level_error_returns_is_error_true() {
    let harness = harness();
    let unknown_id = SessionId::new();
    let resp = mcp(
        &harness.state,
        "tools/call",
        Some(serde_json::json!({
            "name": "debug_inspect_session",
            "arguments": { "session_id": unknown_id.to_string() },
        })),
    );

    assert!(resp.error.is_none());
    let result = result_of(&resp);
    assert_eq!(result.get("isError").and_then(Value::as_bool), Some(true));
    let content = result
        .get("content")
        .and_then(Value::as_array)
        .expect("content is array");
    assert_eq!(content.len(), 1);
    assert_eq!(
        content[0].get("type").and_then(Value::as_str),
        Some("text")
    );
    let text = content[0]
        .get("text")
        .and_then(Value::as_str)
        .expect("text is string");
    assert!(text.contains("session not found"));
}

// ---------------------------------------------------------------------------
// HTTP route: POST /api/mcp
// ---------------------------------------------------------------------------

#[tokio::test]
async fn post_api_mcp_route_serves_json_rpc() {
    let harness = harness();
    let router = build_router(harness.state);

    let body = serde_json::to_string(&JsonRpcRequest {
        jsonrpc: "2.0".to_string(),
        id: Some(Value::from(7)),
        method: "ping".to_string(),
        params: None,
    })
    .expect("request serializes");
    let response = router
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/mcp")
                .header(CONTENT_TYPE, "application/json")
                .body(Body::from(body))
                .expect("valid request"),
        )
        .await
        .expect("router is live");

    assert_eq!(response.status(), StatusCode::OK);
    let bytes = to_bytes(response.into_body(), 16 * 1024 * 1024)
        .await
        .expect("response body is readable");
    let resp: JsonRpcResponse = serde_json::from_slice(&bytes).expect("response is JSON-RPC");
    assert_eq!(resp.jsonrpc, "2.0");
    assert_eq!(resp.id, Some(Value::from(7)));
    assert_eq!(resp.result, Some(serde_json::json!({})));
    assert!(resp.error.is_none());
}

#[test]
fn tool_wait_for_session_on_idle_returns_immediately() {
    let harness = harness();
    let session_id = SessionId::new();
    harness
        .state
        .db
        .insert_session(&Session {
            id: session_id,
            project_id: TEST_PROJECT_ID.to_string(),
            parent_session_id: None,
            agent: "Code".to_string(),
            title: Some("idle session".to_string()),
            status: SessionStatus::Idle,
            messages: Vec::new(),
            created_at: Utc::now(),
            updated_at: Utc::now(),
        })
        .expect("seed session");

    let resp = mcp(
        &harness.state,
        "tools/call",
        Some(serde_json::json!({
            "name": "wait_for_session",
            "arguments": {
                "session_id": session_id.to_string(),
                "timeout_seconds": 2
            }
        })),
    );

    let res = tool_result_of(&resp);
    assert_eq!(
        res.get("session_id").and_then(Value::as_str),
        Some(session_id.to_string().as_str())
    );
    assert_eq!(res.get("status").and_then(Value::as_str), Some("idle"));
    assert_eq!(res.get("processing").and_then(Value::as_bool), Some(false));
    assert_eq!(res.get("timed_out").and_then(Value::as_bool), Some(false));
}

#[tokio::test]
async fn post_mcp_ndjson_streams_notifications_then_final_response_and_plain_json_without_accept() {
    let harness = harness();
    let session_id = SessionId::new();
    harness
        .state
        .db
        .insert_session(&Session {
            id: session_id,
            project_id: TEST_PROJECT_ID.to_string(),
            parent_session_id: None,
            agent: "Code".to_string(),
            title: Some("ndjson session".to_string()),
            status: SessionStatus::Idle,
            messages: Vec::new(),
            created_at: Utc::now(),
            updated_at: Utc::now(),
        })
        .expect("seed session");

    let router = build_router(harness.state.clone());
    let req_body = serde_json::to_vec(&serde_json::json!({
        "jsonrpc": "2.0",
        "id": 77,
        "method": "tools/call",
        "params": {
            "name": "send_message",
            "arguments": {
                "session_id": session_id.to_string(),
                "content": "hi",
                "wait": true,
                "stream": true
            }
        }
    }))
    .expect("request serializes");

    let ndjson_resp = router
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/mcp")
                .header(CONTENT_TYPE, "application/json")
                .header(axum::http::header::ACCEPT, "application/json, application/x-ndjson")
                .body(Body::from(req_body.clone()))
                .expect("valid request"),
        )
        .await
        .expect("router is live");

    assert_eq!(ndjson_resp.status(), StatusCode::OK);
    assert_eq!(
        ndjson_resp.headers().get(CONTENT_TYPE).and_then(|v| v.to_str().ok()),
        Some("application/x-ndjson")
    );
    let ndjson_bytes = to_bytes(ndjson_resp.into_body(), 16 * 1024 * 1024)
        .await
        .expect("ndjson body readable");
    let text = String::from_utf8(ndjson_bytes.to_vec()).expect("utf8");
    let lines: Vec<Value> = text
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| serde_json::from_str(l).expect("valid json line"))
        .collect();
    assert!(lines.len() >= 2, "expected at least turn_done + final response, got {lines:?}");
    for note in &lines[..lines.len() - 1] {
        assert_eq!(note["method"], "notifications/session_stream");
    }
    assert_eq!(lines[lines.len() - 2]["params"]["type"], "turn_done");
    let final_resp: JsonRpcResponse =
        serde_json::from_value(lines.last().unwrap().clone()).expect("final line is JsonRpcResponse");
    assert_eq!(final_resp.id, Some(Value::from(77)));
    assert!(final_resp.result.is_some());

    // Without Accept: application/x-ndjson, response is plain application/json.
    let json_resp = router
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/mcp")
                .header(CONTENT_TYPE, "application/json")
                .body(Body::from(req_body))
                .expect("valid request"),
        )
        .await
        .expect("router is live");
    assert_eq!(json_resp.status(), StatusCode::OK);
    assert_eq!(
        json_resp.headers().get(CONTENT_TYPE).and_then(|v| v.to_str().ok()),
        Some("application/json")
    );
    let json_bytes = to_bytes(json_resp.into_body(), 16 * 1024 * 1024)
        .await
        .expect("json body readable");
    let plain: JsonRpcResponse = serde_json::from_slice(&json_bytes).expect("plain JSON-RPC");
    assert_eq!(plain.id, Some(Value::from(77)));
}

// ---------------------------------------------------------------------------
// (no further sections)
// ---------------------------------------------------------------------------
