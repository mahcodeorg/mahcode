//! Integration tests for external browser pinning (REST + MCP + dispatch).

use std::collections::BTreeMap;
use std::sync::Arc;

use axum::body::{Body, to_bytes};
use axum::http::{
    Method, Request, StatusCode,
    header::{AUTHORIZATION, CONTENT_TYPE},
};
use serde_json::{Value, json};
use tempfile::TempDir;
use tower::ServiceExt;

use crate::mcp::{JsonRpcRequest, handle_mcp_request};
use crate::routes::{AppState, ConfiguredModel, build_router_with_api_security};
use crate::{Database, TranscriptManager};

fn test_harness() -> (axum::Router, AppState, TempDir) {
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
        provider: None,
        wirellm_url: None,
        wirellm_key: None,
        models: BTreeMap::from([(
            "openai/test-model".into(),
            ConfiguredModel {
                name: Some("Test model".into()),
                context_window_tokens: None,
                vision: Some(true),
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

async fn send_json(
    router: &axum::Router,
    method: Method,
    uri: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let req = Request::builder()
        .method(method)
        .uri(uri)
        .header(AUTHORIZATION, "Bearer tok")
        .header(CONTENT_TYPE, "application/json")
        .body(match body {
            Some(v) => Body::from(v.to_string()),
            None => Body::empty(),
        })
        .unwrap();
    let resp = router.clone().oneshot(req).await.unwrap();
    let status = resp.status();
    let bytes = to_bytes(resp.into_body(), 1024 * 1024).await.unwrap();
    (status, serde_json::from_slice(&bytes).unwrap_or(Value::Null))
}

async fn mcp_call(state: &AppState, name: &str, arguments: Value) -> (bool, Value) {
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
    let res = resp.result.expect("tools/call yields result");
    let is_error = res["isError"].as_bool().unwrap_or(false);
    let body = if is_error {
        res["content"][0]["text"].clone()
    } else {
        serde_json::from_str(res["content"][0]["text"].as_str().unwrap()).unwrap()
    };
    (is_error, body)
}

#[cfg(not(all(unix, feature = "browser")))]
#[tokio::test]
async fn browser_pin_endpoints_fail_cleanly_when_feature_disabled() {
    let (router, state, dir) = test_harness();
    let (status, _) = send_json(&router, Method::GET, "/api/browsers", None).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    let (is_err, msg) = mcp_call(
        &state,
        "create_session",
        json!({
            "directory": dir.path().to_string_lossy(),
            "browser": { "user_data_dir": "/tmp/bot" }
        }),
    )
    .await;
    assert!(is_err);
    assert!(msg.as_str().unwrap().contains("browser module is not enabled"));
}

#[cfg(all(unix, feature = "browser"))]
mod with_browser {
    use super::*;
    use std::sync::Mutex;

    use async_trait::async_trait;
    use futures_util::stream;
    use mahcode_browser::bridge::BrowserBridge;
    use mahcode_browser::host::{run_host_with_identity, socket_path};
    use mahcode_browser::process_info::ParentBrowserInfo;
    use mahcode_browser::protocol::{MAX_FROM_EXTENSION, read_frame, write_frame};
    use mahcode_core::SessionId;
    use mahcode_provider::{
        BoxStreamChunk, CompletionRequest, LlmProvider, ProviderError, StreamChunk, ToolCallDelta,
    };
    use tokio::io::{DuplexStream, duplex};

    use crate::browser_pin::with_test_bridge;
    use crate::dispatch::dispatch_turn;

    async fn spawn_browser(
        dir: &std::path::Path,
        host_pid: u32,
        browser_pid: u32,
        user_data_dir: Option<&str>,
        name: &str,
    ) -> (DuplexStream, DuplexStream, tokio::task::JoinHandle<()>) {
        let (mut ext_out, host_in) = duplex(1 << 20);
        let (host_out, ext_in) = duplex(1 << 20);
        let host_dir = dir.to_owned();
        let parent = ParentBrowserInfo {
            browser_pid: Some(browser_pid),
            user_data_dir: user_data_dir.map(str::to_owned),
        };
        let task = tokio::spawn(async move {
            run_host_with_identity(host_in, host_out, &host_dir, host_pid, parent, Arc::new(|_| {}))
                .await
                .unwrap();
        });
        let sock = socket_path(dir, host_pid);
        for _ in 0..100 {
            if sock.exists() {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        let hello = json!({"type": "hello", "name": name, "version": "157.0", "extension_version": "0.2.2"});
        write_frame(&mut ext_out, hello.to_string().as_bytes()).await.unwrap();
        (ext_out, ext_in, task)
    }

    struct ScriptedProvider {
        responses: Mutex<std::collections::VecDeque<Vec<StreamChunk>>>,
    }

    impl ScriptedProvider {
        fn new(responses: Vec<Vec<StreamChunk>>) -> Self {
            Self { responses: Mutex::new(responses.into()) }
        }
    }

    #[async_trait]
    impl LlmProvider for ScriptedProvider {
        fn provider_name(&self) -> &'static str {
            "scripted"
        }

        async fn stream(&self, _req: &CompletionRequest) -> Result<BoxStreamChunk, ProviderError> {
            let chunks = self
                .responses
                .lock()
                .unwrap()
                .pop_front()
                .unwrap_or_else(|| vec![StreamChunk::Content("done".into()), StreamChunk::Done(None)]);
            Ok(Box::pin(stream::iter(chunks.into_iter().map(Ok))))
        }
    }

    #[tokio::test]
    async fn rest_and_mcp_list_and_pin_browsers_and_reject_invalid_pins() {
        let (router, state, dir) = test_harness();
        let sock_dir = dir.path().join("browser");
        std::fs::create_dir(&sock_dir).unwrap();
        let bot_profile = dir.path().join("playwright-profile");
        std::fs::create_dir(&bot_profile).unwrap();

        let (_u_out, _u_in, _u_host) =
            spawn_browser(&sock_dir, 30001, 40001, None, "Google Chrome").await;
        let (_b_out, _b_in, _b_host) = spawn_browser(
            &sock_dir,
            30002,
            40002,
            Some(&bot_profile.to_string_lossy()),
            "Chromium",
        )
        .await;

        let bridge = Arc::new(BrowserBridge::new(sock_dir));
        with_test_bridge(Arc::clone(&bridge), || async {
            // REST GET /api/browsers exposes host pid, browser_pid, and user_data_dir.
            let (status, list) = send_json(&router, Method::GET, "/api/browsers", None).await;
            assert_eq!(status, StatusCode::OK);
            let browsers = list["browsers"].as_array().unwrap();
            assert_eq!(browsers.len(), 2);
            let bot = browsers.iter().find(|b| b["pid"] == 30002).unwrap();
            assert_eq!(bot["browser_pid"], 40002);
            assert!(bot["user_data_dir"].as_str().unwrap().ends_with("playwright-profile"));

            // MCP list_browsers returns the same browsers.
            let (is_err, mcp_list) = mcp_call(&state, "list_browsers", json!({})).await;
            assert!(!is_err);
            assert_eq!(mcp_list["count"], 2);

            // MCP create_session with browser pin locks the session before the first turn.
            let (is_err, created) = mcp_call(
                &state,
                "create_session",
                json!({
                    "directory": dir.path().to_string_lossy(),
                    "browser": { "user_data_dir": bot_profile.to_string_lossy() }
                }),
            )
            .await;
            assert!(!is_err, "unexpected error: {created}");
            assert_eq!(created["browser"]["pid"], 30002);
            assert_eq!(created["browser"]["browser_pid"], 40002);
            let sid = created["id"].as_str().unwrap();
            assert_eq!(bridge.target(sid).await.unwrap().info.pid, 30002);

            // Unknown browser fails without creating a stray session.
            let count_before = state.db.list_sessions(None).unwrap().len();
            let (is_err, err_msg) = mcp_call(
                &state,
                "create_session",
                json!({
                    "directory": dir.path().to_string_lossy(),
                    "browser": { "browser_pid": 99999 }
                }),
            )
            .await;
            assert!(is_err);
            assert!(err_msg.as_str().unwrap().contains("not connected"));
            assert_eq!(state.db.list_sessions(None).unwrap().len(), count_before);

            // REST POST /api/v1/sessions + POST /api/sessions/{id}/browser by browser_pid.
            let (status, rep) = send_json(
                &router,
                Method::POST,
                "/api/v1/sessions",
                Some(json!({ "directory": dir.path().to_string_lossy() })),
            )
            .await;
            assert_eq!(status, StatusCode::CREATED);
            let rest_sid = rep["session"]["id"].as_str().unwrap();

            let (status, pinned) = send_json(
                &router,
                Method::POST,
                &format!("/api/sessions/{rest_sid}/browser"),
                Some(json!({ "browser_pid": 40002 })),
            )
            .await;
            assert_eq!(status, StatusCode::OK);
            assert_eq!(pinned["browser"]["pid"], 30002);
            assert_eq!(bridge.target(rest_sid).await.unwrap().info.pid, 30002);

            // MCP pin_browser works too.
            let (is_err, pin_res) = mcp_call(
                &state,
                "pin_browser",
                json!({ "session_id": rest_sid, "pid": 30002 }),
            )
            .await;
            assert!(!is_err, "unexpected error: {pin_res}");
            assert_eq!(pin_res["browser"]["pid"], 30002);
        })
        .await;
    }

    #[tokio::test]
    async fn pinned_session_blocks_browser_select_and_fails_when_pinned_browser_exits() {
        let (_router, mut state, dir) = test_harness();
        let sock_dir = dir.path().join("browser");
        std::fs::create_dir(&sock_dir).unwrap();
        let bot_profile = dir.path().join("bot-chrome");
        std::fs::create_dir(&bot_profile).unwrap();

        let (_user_out, mut user_in, _user_host) =
            spawn_browser(&sock_dir, 31001, 41001, None, "Google Chrome").await;
        let (mut bot_out, mut bot_in, bot_host) = spawn_browser(
            &sock_dir,
            31002,
            41002,
            Some(&bot_profile.to_string_lossy()),
            "Chromium",
        )
        .await;

        let bridge = Arc::new(BrowserBridge::new(sock_dir));

        // Responder for the bot browser only (if a call ever reached user_in it would hang/fail).
        let bot_responder = tokio::spawn(async move {
            let frame = read_frame(&mut bot_in, MAX_FROM_EXTENSION).await.unwrap().unwrap();
            let req: Value = serde_json::from_slice(&frame).unwrap();
            assert_eq!(req["tool"], "tabs_context_mcp");
            let reply = json!({
                "id": req["id"],
                "result": {"content": [{"type": "text", "text": "* tabId 7: Apply — https://jobs.test"}]}
            });
            write_frame(&mut bot_out, reply.to_string().as_bytes()).await.unwrap();
            (bot_out, bot_in)
        });

        let provider = Arc::new(ScriptedProvider::new(vec![
            // Step 1: model tries to switch to user Chrome (31001) AND read tabs.
            vec![
                StreamChunk::ToolCall(ToolCallDelta {
                    index: 0,
                    id: Some("call-select".into()),
                    name: Some("browser_select".into()),
                    arguments_delta: r#"{"pid":31001}"#.into(),
                }),
                StreamChunk::ToolCall(ToolCallDelta {
                    index: 1,
                    id: Some("call-tabs".into()),
                    name: Some("browser_tabs_context".into()),
                    arguments_delta: r#"{}"#.into(),
                }),
                StreamChunk::Done(None),
            ],
            vec![StreamChunk::Content("All set".into()), StreamChunk::Done(None)],
        ]));
        state.provider = Some(provider);

        with_test_bridge(Arc::clone(&bridge), || async {
            let (is_err, created) = mcp_call(
                &state,
                "create_session",
                json!({
                    "directory": dir.path().to_string_lossy(),
                    "browser": { "user_data_dir": bot_profile.to_string_lossy() }
                }),
            )
            .await;
            assert!(!is_err);
            let session_id: SessionId = serde_json::from_value(created["id"].clone()).unwrap();

            dispatch_turn(state.clone(), session_id, "Inspect the form".into(), None).await;

            let calls = state.db.list_tool_calls(&session_id).unwrap();
            let select_call = calls.iter().find(|c| c.tool_name == "browser_select").unwrap();
            assert!(select_call.is_error, "browser_select must fail on pinned session");
            assert!(
                select_call.result.as_deref().unwrap().contains("pinned"),
                "unexpected result: {:?}",
                select_call.result
            );

            let tabs_call = calls.iter().find(|c| c.tool_name == "browser_tabs_context").unwrap();
            assert!(!tabs_call.is_error);
            assert!(tabs_call.result.as_deref().unwrap().contains("jobs.test"));

            // Ensure the user's Chrome received zero frames.
            assert!(
                tokio::time::timeout(
                    std::time::Duration::from_millis(50),
                    read_frame(&mut user_in, MAX_FROM_EXTENSION),
                )
                .await
                .is_err(),
                "user Chrome must never receive a frame from a bot-pinned session"
            );

            // Now disconnect the bot's browser while user Chrome stays alive.
            let (bot_out, bot_in) = bot_responder.await.unwrap();
            drop(bot_out);
            bot_host.await.unwrap();
            drop(bot_in);

            // Second turn calling browser_tabs_context MUST fail instead of falling back to user Chrome.
            let mut state2 = state.clone();
            state2.provider = Some(Arc::new(ScriptedProvider::new(vec![
                vec![
                    StreamChunk::ToolCall(ToolCallDelta {
                        index: 0,
                        id: Some("call-after-drop".into()),
                        name: Some("browser_tabs_context".into()),
                        arguments_delta: r#"{}"#.into(),
                    }),
                    StreamChunk::Done(None),
                ],
                vec![StreamChunk::Content("Browser gone".into()), StreamChunk::Done(None)],
            ])));
            dispatch_turn(state2, session_id, "Try again".into(), None).await;

            let calls = state.db.list_tool_calls(&session_id).unwrap();
            let after_drop = calls.iter().find(|c| c.id.ends_with(":call-after-drop")).unwrap();
            assert!(after_drop.is_error);
            assert!(
                after_drop.result.as_deref().unwrap().contains("pinned browser"),
                "unexpected result: {:?}",
                after_drop.result
            );
        })
        .await;
    }
}
