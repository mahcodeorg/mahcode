use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::{Arc, RwLock};

use axum::body::{Body, to_bytes};
use axum::extract::ConnectInfo;
use axum::http::{Method, Request, StatusCode, header::{AUTHORIZATION, CONTENT_TYPE}};
use chrono::Utc;
use mahcode_agent::CancellationToken;
use mahcode_core::tool::PermissionDecision;
use mahcode_core::{Session, SessionId, SessionStatus};
use serde_json::{Value, json};
use tempfile::TempDir;
use tower::ServiceExt;

use crate::external_permissions::MCP_SESSION_HEADER;
use crate::mcp::{ERR_FORBIDDEN, JsonRpcRequest, JsonRpcResponse, handle_mcp_request_scoped};
use crate::routes::{AppState, build_router_with_api_security};
use crate::scoped_tokens::{DEFAULT_SCOPED_TOKEN_TTL, ScopedMcpCaller, issue};
use crate::{Database, PermissionCoordinator, ProjectRecord, TranscriptManager};

struct Harness {
    state: AppState,
    session_id: SessionId,
    _temp_dir: TempDir,
}

fn harness() -> Harness {
    let db = Arc::new(Database::open_in_memory().expect("in-memory db"));
    let temp_dir = TempDir::new().expect("temp dir");
    let transcript_mgr = Arc::new(TranscriptManager::new(temp_dir.path()));
    let cancellations: Arc<RwLock<HashMap<SessionId, CancellationToken>>> = Arc::default();
    let session_id = SessionId::new();

    db.insert_project(&ProjectRecord {
        id: "proj-scoped-mcp".to_string(),
        path: "/tmp/mahcode-scoped-mcp".to_string(),
        name: "scoped mcp test".to_string(),
        created_at: Utc::now(),
    })
    .expect("seed project");

    db.insert_session(&Session {
        id: session_id,
        project_id: "proj-scoped-mcp".to_string(),
        parent_session_id: None,
        agent: "claude".to_string(),
        title: Some("scoped mcp session".to_string()),
        status: SessionStatus::Running,
        messages: Vec::new(),
        created_at: Utc::now(),
        updated_at: Utc::now(),
    })
    .expect("seed session");

    Harness {
        state: AppState {
            db,
            transcript_mgr,
            active_cancellations: cancellations,
            child_controls: Default::default(),
            todo_tools: Arc::default(),
            active_steers: Arc::default(),
            active_migrations: Default::default(),
            permission_service: Arc::new(PermissionCoordinator::new()),
            provider: None,
            wirellm_url: None,
            wirellm_key: None,
            models: Default::default(),
            discovered_models: Arc::default(),
            default_model: None,
            max_provider_retries: 0,
            event_bus: Default::default(),
            relay: Default::default(),
            web_provider: Arc::new(crate::web_provider::WebProvider::unavailable_for_tests()),
            antigravity_quota: crate::antigravity_quota::AntigravityQuotaCache::new(),
            opencode_quota: crate::opencode_quota::OpenCodeQuotaCache::new(),
            processes: crate::process_registry::ProcessRegistry::in_memory_for_tests(),
            terminals: Arc::new(crate::terminals::TerminalRegistry::in_memory_for_tests()),
        },
        session_id,
        _temp_dir: temp_dir,
    }
}

fn rpc(method: &str, params: Option<Value>) -> JsonRpcRequest {
    JsonRpcRequest {
        jsonrpc: "2.0".to_string(),
        id: Some(Value::from(1)),
        method: method.to_string(),
        params,
    }
}

#[tokio::test]
async fn scoped_caller_allows_handshake_and_empty_resources_prompts_and_filters_tools() {
    let h = harness();
    let caller = ScopedMcpCaller {
        session_id: h.session_id,
        allowed_tools: crate::scoped_tokens::owned(&["permission_prompt"]),
    };

    for method in ["initialize", "ping", "notifications/initialized"] {
        let resp = handle_mcp_request_scoped(&h.state, rpc(method, None), None, Some(&caller)).await;
        assert!(resp.error.is_none(), "{method} should succeed: {resp:?}");
    }

    let resources =
        handle_mcp_request_scoped(&h.state, rpc("resources/list", None), None, Some(&caller)).await;
    assert_eq!(resources.result.unwrap()["resources"], json!([]));

    let prompts =
        handle_mcp_request_scoped(&h.state, rpc("prompts/list", None), None, Some(&caller)).await;
    assert_eq!(prompts.result.unwrap()["prompts"], json!([]));

    let read_res = handle_mcp_request_scoped(
        &h.state,
        rpc("resources/read", Some(json!({ "uri": "mahcode://sessions" }))),
        None,
        Some(&caller),
    )
    .await;
    assert_eq!(read_res.error.unwrap().code, ERR_FORBIDDEN);

    let get_prompt = handle_mcp_request_scoped(
        &h.state,
        rpc("prompts/get", Some(json!({ "name": "anything" }))),
        None,
        Some(&caller),
    )
    .await;
    assert_eq!(get_prompt.error.unwrap().code, ERR_FORBIDDEN);

    let tools_resp =
        handle_mcp_request_scoped(&h.state, rpc("tools/list", None), None, Some(&caller)).await;
    let tools = tools_resp.result.unwrap()["tools"].as_array().unwrap().clone();
    assert_eq!(tools.len(), 1);
    assert_eq!(tools[0]["name"], "permission_prompt");
}

#[tokio::test]
async fn scoped_caller_rejects_disallowed_tools_and_header_mismatch() {
    let h = harness();
    let caller = ScopedMcpCaller {
        session_id: h.session_id,
        allowed_tools: crate::scoped_tokens::owned(&["permission_prompt"]),
    };

    let send_msg = handle_mcp_request_scoped(
        &h.state,
        rpc(
            "tools/call",
            Some(json!({
                "name": "send_message",
                "arguments": { "session_id": h.session_id.to_string(), "content": "hi" }
            })),
        ),
        Some(h.session_id),
        Some(&caller),
    )
    .await;
    assert_eq!(send_msg.error.unwrap().code, ERR_FORBIDDEN);

    let other_sid = SessionId::new();
    let mismatch = handle_mcp_request_scoped(
        &h.state,
        rpc("tools/list", None),
        Some(other_sid),
        Some(&caller),
    )
    .await;
    assert_eq!(mismatch.error.unwrap().code, ERR_FORBIDDEN);
}

#[tokio::test]
async fn scoped_caller_allows_permission_prompt_and_binds_scope_session_id() {
    let h = harness();
    let coord = Arc::clone(&h.state.permission_service);
    let mut rx = coord.subscribe();

    let scoped = issue(
        h.session_id,
        &["permission_prompt"],
        DEFAULT_SCOPED_TOKEN_TTL,
    );
    let bearer = format!("Bearer {}", scoped.as_str());
    let expected_sid = h.session_id;

    let resolver = tokio::spawn(async move {
        let prompt = rx.recv().await.expect("permission prompt emitted");
        assert_eq!(prompt.session_id, expected_sid);
        coord.resolve(
            prompt.prompt_session_id,
            &prompt.request_id,
            PermissionDecision::AllowOnce,
        )
        .expect("resolve permission");
    });

    let router = build_router_with_api_security(h.state, Some("remote-tok".into()), true);
    let body = serde_json::to_vec(&json!({
        "jsonrpc": "2.0",
        "id": 9,
        "method": "tools/call",
        "params": {
            "name": "permission_prompt",
            "arguments": {
                "tool_name": "Bash",
                "input": { "command": "echo ok" }
            }
        }
    }))
    .unwrap();

    // Omit MCP_SESSION_HEADER: scope's session_id must still be used.
    let mut req = Request::builder()
        .method(Method::POST)
        .uri("/api/mcp")
        .header("host", "127.0.0.1:4040")
        .header(AUTHORIZATION, &bearer)
        .header(CONTENT_TYPE, "application/json")
        .body(Body::from(body.clone()))
        .unwrap();
    req.extensions_mut()
        .insert(ConnectInfo("127.0.0.1:50001".parse::<SocketAddr>().unwrap()));

    let resp = router.clone().oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let bytes = to_bytes(resp.into_body(), 1024 * 1024).await.unwrap();
    let rpc_resp: JsonRpcResponse = serde_json::from_slice(&bytes).unwrap();
    assert!(rpc_resp.error.is_none(), "unexpected error: {rpc_resp:?}");
    let structured = &rpc_resp.result.unwrap()["structuredContent"];
    assert_eq!(structured["behavior"], "allow");
    resolver.await.unwrap();

    // Mismatched MCP_SESSION_HEADER over HTTP must be rejected.
    let mut bad_hdr_req = Request::builder()
        .method(Method::POST)
        .uri("/api/mcp")
        .header("host", "127.0.0.1:4040")
        .header(AUTHORIZATION, &bearer)
        .header(MCP_SESSION_HEADER, SessionId::new().to_string())
        .header(CONTENT_TYPE, "application/json")
        .body(Body::from(body))
        .unwrap();
    bad_hdr_req
        .extensions_mut()
        .insert(ConnectInfo("127.0.0.1:50001".parse::<SocketAddr>().unwrap()));
    let bad_resp = router.oneshot(bad_hdr_req).await.unwrap();
    let bad_bytes = to_bytes(bad_resp.into_body(), 1024 * 1024).await.unwrap();
    let bad_rpc: JsonRpcResponse = serde_json::from_slice(&bad_bytes).unwrap();
    assert_eq!(bad_rpc.error.unwrap().code, ERR_FORBIDDEN);
}

#[tokio::test]
async fn a_notification_over_http_is_accepted_without_a_body() {
    let h = harness();
    let mut request = rpc("notifications/initialized", None);
    request.id = None;
    let response = crate::mcp::mcp_handler(
        axum::extract::State(h.state),
        axum::http::HeaderMap::new(),
        None,
        axum::Json(request),
    )
    .await;
    assert_eq!(response.status(), StatusCode::ACCEPTED);
    assert!(to_bytes(response.into_body(), 1024).await.unwrap().is_empty());
}
