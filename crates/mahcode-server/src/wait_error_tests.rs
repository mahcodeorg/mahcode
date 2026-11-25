//! Regression tests: `wait_for_session` (MCP) and `GET /api/v1/sessions/{id}/wait`
//! surface the failure text (`ErrorOccurred` message, e.g. HTTP 429 / quota limit)
//! in the `error` field when a turn faults, and clear it once a later turn succeeds.

use std::collections::{BTreeMap, VecDeque};
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode, header::AUTHORIZATION};
use futures_util::stream;
use mahcode_core::SessionId;
use mahcode_provider::{BoxStreamChunk, CompletionRequest, LlmProvider, ProviderError, StreamChunk};
use serde_json::{Value, json};
use tempfile::TempDir;
use tower::ServiceExt;

use crate::dispatch::dispatch_turn;
use crate::mcp::{JsonRpcRequest, handle_mcp_request};
use crate::routes::{AppState, ConfiguredModel, build_router_with_api_security};
use crate::{Database, TranscriptManager};

struct OutcomeProvider {
    outcomes: Mutex<VecDeque<Result<Vec<StreamChunk>, ProviderError>>>,
}

impl OutcomeProvider {
    fn new(outcomes: Vec<Result<Vec<StreamChunk>, ProviderError>>) -> Self {
        Self { outcomes: Mutex::new(outcomes.into()) }
    }
}

#[async_trait]
impl LlmProvider for OutcomeProvider {
    fn provider_name(&self) -> &'static str {
        "outcome-test"
    }

    async fn stream(&self, _req: &CompletionRequest) -> Result<BoxStreamChunk, ProviderError> {
        let next = self
            .outcomes
            .lock()
            .unwrap()
            .pop_front()
            .unwrap_or_else(|| Ok(vec![StreamChunk::Content("ok".into()), StreamChunk::Done(None)]));
        match next {
            Ok(chunks) => Ok(Box::pin(stream::iter(chunks.into_iter().map(Ok)))),
            Err(err) => Err(err),
        }
    }
}

fn harness(provider: Arc<dyn LlmProvider>) -> (axum::Router, AppState, TempDir) {
    let dir = TempDir::new().unwrap();
    let db = Arc::new(Database::open_in_memory().unwrap());
    let state = AppState {
        db,
        transcript_mgr: Arc::new(TranscriptManager::new(dir.path().join("transcripts"))),
        active_cancellations: Arc::default(),
        child_controls: Default::default(),
        todo_tools: Arc::default(),
        active_steers: Arc::default(),
        active_migrations: Default::default(),
        permission_service: Arc::new(crate::PermissionCoordinator::new()),
        provider: Some(provider),
        wirellm_url: None,
        wirellm_key: None,
        models: BTreeMap::from([(
            "openai/test-model".into(),
            ConfiguredModel {
                name: Some("Test model".into()),
                context_window_tokens: None,
                vision: None,
            },
        )]),
        discovered_models: Arc::default(),
        default_model: Some("openai/test-model".into()),
        max_provider_retries: 0,
        event_bus: Default::default(),
        relay: Default::default(),
        web_provider: Arc::new(crate::web_provider::WebProvider::unavailable_for_tests()),
        antigravity_quota: crate::antigravity_quota::AntigravityQuotaCache::new(),
        opencode_quota: crate::opencode_quota::OpenCodeQuotaCache::new(),
        processes: crate::process_registry::ProcessRegistry::in_memory_for_tests(),
        terminals: Arc::new(crate::terminals::TerminalRegistry::in_memory_for_tests()),
    };
    let router = build_router_with_api_security(state.clone(), Some("tok".into()), false);
    (router, state, dir)
}

async fn wait_rest(router: &axum::Router, session_id: SessionId) -> Value {
    let req = Request::builder()
        .uri(format!("/api/v1/sessions/{session_id}/wait?timeout_ms=2000"))
        .header(AUTHORIZATION, "Bearer tok")
        .body(Body::empty())
        .unwrap();
    let resp = router.clone().oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let bytes = to_bytes(resp.into_body(), 1024 * 1024).await.unwrap();
    serde_json::from_slice(&bytes).unwrap()
}

async fn call_mcp(state: &AppState, name: &str, arguments: Value) -> Value {
    let resp = handle_mcp_request(
        state,
        JsonRpcRequest {
            jsonrpc: "2.0".into(),
            id: Some(json!(1)),
            method: "tools/call".into(),
            params: Some(json!({ "name": name, "arguments": arguments })),
        },
    )
    .await;
    let res = resp.result.expect("tools/call succeeds");
    assert_eq!(res["isError"], false, "unexpected tool error: {res}");
    serde_json::from_str(res["content"][0]["text"].as_str().unwrap()).unwrap()
}

#[tokio::test]
async fn wait_endpoints_surface_provider_429_error_and_clear_on_recovery() {
    let quota_msg = "HTTP 429 Too Many Requests: usage limit exceeded, resets in 2h";
    let provider = Arc::new(OutcomeProvider::new(vec![
        Err(ProviderError::RateLimit(quota_msg.into())),
        Ok(vec![
            StreamChunk::Content("Recovered answer".into()),
            StreamChunk::Done(None),
        ]),
    ]));
    let (router, state, dir) = harness(provider);

    let created = call_mcp(
        &state,
        "create_session",
        json!({ "directory": dir.path().to_string_lossy() }),
    )
    .await;
    let session_id: SessionId = serde_json::from_value(created["id"].clone()).unwrap();

    // Turn 1 faults with 429 rate-limit error (no assistant message produced).
    dispatch_turn(state.clone(), session_id, "Fill the application".into(), None).await;

    // 1. MCP wait_for_session includes `error` with the failure text.
    let mcp_wait = call_mcp(
        &state,
        "wait_for_session",
        json!({ "session_id": session_id.to_string(), "timeout_ms": 2000 }),
    )
    .await;
    assert_eq!(mcp_wait["status"], "failed");
    assert_eq!(mcp_wait["processing"], false);
    assert_eq!(mcp_wait["timed_out"], false);
    assert!(mcp_wait["latest_result"].is_null());
    let mcp_err = mcp_wait["error"].as_str().expect("error must be populated");
    assert!(mcp_err.contains(quota_msg), "unexpected error: {mcp_err}");

    // 2. REST GET /api/v1/sessions/{id}/wait includes the same `error` field.
    let rest_wait = wait_rest(&router, session_id).await;
    assert_eq!(rest_wait["status"], "failed");
    assert_eq!(rest_wait["processing"], false);
    assert_eq!(rest_wait["timed_out"], false);
    assert!(rest_wait["result"].is_null());
    let rest_err = rest_wait["error"].as_str().expect("error must be populated");
    assert!(rest_err.contains(quota_msg), "unexpected error: {rest_err}");

    // 3. MCP get_session_status also reports `error`.
    let status_snap = call_mcp(
        &state,
        "get_session_status",
        json!({ "session_id": session_id.to_string() }),
    )
    .await;
    assert!(status_snap["error"].as_str().unwrap().contains(quota_msg));

    // Turn 2 succeeds -> `error` is cleared to null on both wait endpoints.
    dispatch_turn(state.clone(), session_id, "Retry now".into(), None).await;

    let mcp_wait_ok = call_mcp(
        &state,
        "wait_for_session",
        json!({ "session_id": session_id.to_string(), "timeout_ms": 2000 }),
    )
    .await;
    assert_eq!(mcp_wait_ok["status"], "completed");
    assert_eq!(mcp_wait_ok["latest_result"], "Recovered answer");
    assert!(mcp_wait_ok["error"].is_null());

    let rest_wait_ok = wait_rest(&router, session_id).await;
    assert_eq!(rest_wait_ok["status"], "completed");
    assert_eq!(rest_wait_ok["result"], "Recovered answer");
    assert!(rest_wait_ok["error"].is_null());
}
