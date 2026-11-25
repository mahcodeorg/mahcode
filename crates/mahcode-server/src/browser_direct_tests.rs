//! Integration tests for the direct (non-LLM) browser API under
//! `/api/v1/sessions/{id}/browser/call` and `/browser/batch`.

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

use crate::routes::{AppState, ConfiguredModel, build_router_with_api_security};
use crate::{Database, TranscriptManager};

pub(crate) fn test_harness() -> (axum::Router, AppState, TempDir) {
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
    let router = build_router_with_api_security(state.clone(), Some("secret-tok".into()), false);
    (router, state, dir)
}

pub(crate) async fn send_raw(
    router: &axum::Router,
    method: Method,
    uri: &str,
    auth: Option<&str>,
    body: String,
) -> (StatusCode, Value) {
    let mut builder = Request::builder()
        .method(method)
        .uri(uri)
        .header(CONTENT_TYPE, "application/json");
    if let Some(header) = auth {
        builder = builder.header(AUTHORIZATION, header);
    }
    let req = builder.body(Body::from(body)).unwrap();
    let resp = router.clone().oneshot(req).await.unwrap();
    let status = resp.status();
    let bytes = to_bytes(resp.into_body(), 1024 * 1024).await.unwrap();
    (status, serde_json::from_slice(&bytes).unwrap_or(Value::Null))
}

pub(crate) async fn post_authed(router: &axum::Router, uri: &str, body: Value) -> (StatusCode, Value) {
    send_raw(router, Method::POST, uri, Some("Bearer secret-tok"), body.to_string()).await
}

#[tokio::test]
async fn direct_browser_endpoints_require_bearer_token_401() {
    let (router, _state, _dir) = test_harness();
    let sid = mahcode_core::SessionId::new();

    for path in [
        format!("/api/v1/sessions/{sid}/browser/call"),
        format!("/api/v1/sessions/{sid}/browser/batch"),
    ] {
        let (status, body) = send_raw(
            &router,
            Method::POST,
            &path,
            None,
            json!({"tool": "browser_tabs_context", "args": {}}).to_string(),
        )
        .await;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "{path}: {body}");
        assert_eq!(body["error"], "unauthorized");

        let (status, body) = send_raw(
            &router,
            Method::POST,
            &path,
            Some("Bearer wrong-token"),
            json!({"tool": "browser_tabs_context", "args": {}}).to_string(),
        )
        .await;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "{path}: {body}");
    }
}

#[cfg(not(all(unix, feature = "browser")))]
#[tokio::test]
async fn direct_browser_endpoints_return_501_when_browser_feature_disabled() {
    let (router, _state, _dir) = test_harness();
    let sid = mahcode_core::SessionId::new();

    let (status, body) = post_authed(
        &router,
        &format!("/api/v1/sessions/{sid}/browser/call"),
        json!({"tool": "browser_tabs_context", "args": {}}),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_IMPLEMENTED);
    assert_eq!(body["code"], "browser_disabled");

    let (status, body) = post_authed(
        &router,
        &format!("/api/v1/sessions/{sid}/browser/batch"),
        json!({"calls": [{"tool": "browser_tabs_context", "args": {}}]}),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_IMPLEMENTED);
    assert_eq!(body["code"], "browser_disabled");
}

#[cfg(all(unix, feature = "browser"))]
pub(crate) mod with_browser {
    use super::*;
    use std::sync::Mutex;
    use std::time::Duration;

    use async_trait::async_trait;
    use futures_util::stream;
    use mahcode_browser::bridge::BrowserBridge;
    use mahcode_browser::host::{run_host_with_identity, socket_path};
    use mahcode_browser::policy::BrowserPolicy;
    use mahcode_browser::process_info::ParentBrowserInfo;
    use mahcode_browser::protocol::{MAX_FROM_EXTENSION, read_frame, write_frame};
    use mahcode_core::{BrowserSettings, SessionId};
    use mahcode_provider::{
        BoxStreamChunk, CompletionRequest, LlmProvider, ProviderError, StreamChunk,
    };
    use tokio::io::{DuplexStream, duplex};

    use crate::browser_direct::with_test_policy;
    use crate::browser_pin::with_test_bridge;
    use crate::dispatch::dispatch_turn;

    pub(crate) async fn spawn_browser(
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
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        let hello = json!({
            "type": "hello",
            "name": name,
            "version": "158.0",
            "extension_version": "0.2.2"
        });
        write_frame(&mut ext_out, hello.to_string().as_bytes())
            .await
            .unwrap();
        (ext_out, ext_in, task)
    }

    pub(crate) async fn create_session_v1(
        router: &axum::Router,
        dir: &std::path::Path,
        agent: Option<&str>,
        browser: Option<Value>,
    ) -> SessionId {
        let mut payload = json!({ "directory": dir.to_string_lossy() });
        if let Some(a) = agent {
            payload["agent"] = json!(a);
        }
        if let Some(b) = browser {
            payload["browser"] = b;
        }
        let (status, rep) = post_authed(router, "/api/v1/sessions", payload).await;
        assert_eq!(status, StatusCode::CREATED, "create_session failed: {rep}");
        serde_json::from_value(rep["session"]["id"].clone()).unwrap()
    }

    struct InspectingProvider {
        seen_tools: Arc<Mutex<Vec<String>>>,
    }

    #[async_trait]
    impl LlmProvider for InspectingProvider {
        fn provider_name(&self) -> &'static str {
            "inspecting"
        }

        async fn stream(&self, req: &CompletionRequest) -> Result<BoxStreamChunk, ProviderError> {
            *self.seen_tools.lock().unwrap() =
                req.tools.iter().map(|t| t.name.clone()).collect();
            Ok(Box::pin(stream::iter(vec![
                Ok(StreamChunk::Content("plain text only".into())),
                Ok(StreamChunk::Done(None)),
            ])))
        }
    }

    #[tokio::test]
    async fn unpinned_session_and_unknown_or_forbidden_tools_are_refused() {
        let (router, _state, dir) = test_harness();
        let sock_dir = dir.path().join("browser");
        std::fs::create_dir(&sock_dir).unwrap();
        let profile = dir.path().join("bot-profile");
        std::fs::create_dir(&profile).unwrap();

        let (_ext_out, mut ext_in, _host) = spawn_browser(
            &sock_dir,
            41001,
            51001,
            Some(&profile.to_string_lossy()),
            "Chromium",
        )
        .await;
        let bridge = Arc::new(BrowserBridge::new(sock_dir));

        with_test_bridge(Arc::clone(&bridge), || async {
            // Unknown session -> 404 session_not_found.
            let missing_id = SessionId::new();
            let (status, body) = post_authed(
                &router,
                &format!("/api/v1/sessions/{missing_id}/browser/call"),
                json!({"tool": "browser_tabs_context", "args": {}}),
            )
            .await;
            assert_eq!(status, StatusCode::NOT_FOUND);
            assert_eq!(body["code"], "session_not_found");

            // Invalid session UUID -> 400 invalid_session_id.
            let (status, body) = post_authed(
                &router,
                "/api/v1/sessions/not-a-uuid/browser/call",
                json!({"tool": "browser_tabs_context", "args": {}}),
            )
            .await;
            assert_eq!(status, StatusCode::BAD_REQUEST);
            assert_eq!(body["code"], "invalid_session_id");

            // Unpinned session -> 409 unpinned_session (never falls back to newest browser).
            let unpinned = create_session_v1(&router, dir.path(), None, None).await;
            let (status, body) = post_authed(
                &router,
                &format!("/api/v1/sessions/{unpinned}/browser/call"),
                json!({"tool": "browser_tabs_context", "args": {}}),
            )
            .await;
            assert_eq!(status, StatusCode::CONFLICT, "{body}");
            assert_eq!(body["code"], "unpinned_session");

            let (status, body) = post_authed(
                &router,
                &format!("/api/v1/sessions/{unpinned}/browser/batch"),
                json!({"calls": [{"tool": "browser_tabs_context", "args": {}}]}),
            )
            .await;
            assert_eq!(status, StatusCode::CONFLICT, "{body}");
            assert_eq!(body["code"], "unpinned_session");

            // Now pin a session and test unknown / forbidden / malformed tool calls.
            let pinned = create_session_v1(
                &router,
                dir.path(),
                None,
                Some(json!({ "user_data_dir": profile.to_string_lossy() })),
            )
            .await;
            let call_uri = format!("/api/v1/sessions/{pinned}/browser/call");

            for unknown in ["shell", "read", "browser_nonexistent", "tab_url", "tabs_context_mcp"] {
                let (status, body) = post_authed(
                    &router,
                    &call_uri,
                    json!({"tool": unknown, "args": {}}),
                )
                .await;
                assert_eq!(status, StatusCode::BAD_REQUEST, "tool={unknown}: {body}");
                assert_eq!(body["code"], "unknown_tool", "tool={unknown}: {body}");
            }

            for forbidden in ["browser_select", "browser_list", "browser_batch"] {
                let (status, body) = post_authed(
                    &router,
                    &call_uri,
                    json!({"tool": forbidden, "args": {}}),
                )
                .await;
                assert_eq!(status, StatusCode::FORBIDDEN, "tool={forbidden}: {body}");
                assert_eq!(body["code"], "tool_not_allowed", "tool={forbidden}: {body}");
            }

            // Missing required field, invalid tabId, and malformed JSON -> 400 invalid_arguments.
            let (status, body) = post_authed(
                &router,
                &call_uri,
                json!({"tool": "browser_navigate", "args": {}}),
            )
            .await;
            assert_eq!(status, StatusCode::BAD_REQUEST);
            assert_eq!(body["code"], "invalid_arguments");

            let (status, body) = post_authed(
                &router,
                &call_uri,
                json!({"tool": "browser_read_page", "args": {"tabId": -5}}),
            )
            .await;
            assert_eq!(status, StatusCode::BAD_REQUEST);
            assert_eq!(body["code"], "invalid_arguments");

            let (status, body) = send_raw(
                &router,
                Method::POST,
                &call_uri,
                Some("Bearer secret-tok"),
                "{not valid json".into(),
            )
            .await;
            assert_eq!(status, StatusCode::BAD_REQUEST);
            assert_eq!(body["code"], "invalid_arguments");

            // Confirm zero frames ever reached the extension for any rejected call.
            assert!(
                tokio::time::timeout(
                    Duration::from_millis(50),
                    read_frame(&mut ext_in, MAX_FROM_EXTENSION),
                )
                .await
                .is_err(),
                "refused calls must never reach the browser extension"
            );
        })
        .await;
    }

    #[tokio::test]
    async fn direct_call_uses_pinned_browser_and_fails_closed_on_disconnect() {
        let (router, state, dir) = test_harness();
        let sock_dir = dir.path().join("browser");
        std::fs::create_dir(&sock_dir).unwrap();
        let bot_profile = dir.path().join("bot-chrome");
        std::fs::create_dir(&bot_profile).unwrap();

        let (_user_out, mut user_in, _user_host) =
            spawn_browser(&sock_dir, 42001, 52001, None, "Google Chrome").await;
        let (mut bot_out, mut bot_in, bot_host) = spawn_browser(
            &sock_dir,
            42002,
            52002,
            Some(&bot_profile.to_string_lossy()),
            "Chromium",
        )
        .await;
        let bridge = Arc::new(BrowserBridge::new(sock_dir));

        let seen_requests: Arc<Mutex<Vec<Value>>> = Arc::default();
        let seen_clone = Arc::clone(&seen_requests);
        let responder = tokio::spawn(async move {
            for _ in 0..2 {
                let frame = read_frame(&mut bot_in, MAX_FROM_EXTENSION).await.unwrap().unwrap();
                let req: Value = serde_json::from_slice(&frame).unwrap();
                seen_clone.lock().unwrap().push(req.clone());
                let reply = if req["args"].get("tabId") == Some(&json!(999)) {
                    json!({
                        "id": req["id"],
                        "result": {
                            "content": [{"type": "text", "text": "Tab 999 is not in this session's tab group."}],
                            "isError": true
                        }
                    })
                } else {
                    json!({
                        "id": req["id"],
                        "result": {
                            "content": [{"type": "text", "text": "* tabId 7: Apply — https://jobs.example"}]
                        }
                    })
                };
                write_frame(&mut bot_out, reply.to_string().as_bytes())
                    .await
                    .unwrap();
            }
            (bot_out, bot_in)
        });

        with_test_bridge(Arc::clone(&bridge), || async {
            let sid = create_session_v1(
                &router,
                dir.path(),
                None,
                Some(json!({ "user_data_dir": bot_profile.to_string_lossy() })),
            )
            .await;

            // Normal direct call succeeds with session scope and no LLM turn/messages.
            let (status, body) = post_authed(
                &router,
                &format!("/api/v1/sessions/{sid}/browser/call"),
                json!({"tool": "browser_tabs_context", "args": {"createIfEmpty": true}}),
            )
            .await;
            assert_eq!(status, StatusCode::OK, "{body}");
            assert_eq!(body["tool"], "browser_tabs_context");
            assert_eq!(body["is_error"], false);
            assert!(body["output"].as_str().unwrap().contains("jobs.example"));
            assert!(state.db.list_messages(&sid).unwrap().is_empty());

            // Tool call targeting a tab outside the session's group returns tool-level is_error.
            let (status, body) = post_authed(
                &router,
                &format!("/api/v1/sessions/{sid}/browser/call"),
                json!({"tool": "browser_read_page", "args": {"tabId": 999}}),
            )
            .await;
            assert_eq!(status, StatusCode::OK, "{body}");
            assert_eq!(body["is_error"], true);
            assert!(body["output"].as_str().unwrap().contains("not in this session's tab group"));

            let sent = seen_requests.lock().unwrap().clone();
            assert_eq!(sent.len(), 2);
            assert_eq!(sent[0]["session"], sid.to_string());
            assert_eq!(sent[0]["tool"], "tabs_context_mcp");
            assert_eq!(sent[1]["session"], sid.to_string());
            assert_eq!(sent[1]["tool"], "read_page");

            // User Chrome received zero frames.
            assert!(
                tokio::time::timeout(
                    Duration::from_millis(50),
                    read_frame(&mut user_in, MAX_FROM_EXTENSION),
                )
                .await
                .is_err()
            );

            // Disconnect bot browser; direct call MUST fail closed with 503 (never fallback).
            let (bot_out, bot_in) = responder.await.unwrap();
            drop(bot_out);
            bot_host.await.unwrap();
            drop(bot_in);

            let (status, body) = post_authed(
                &router,
                &format!("/api/v1/sessions/{sid}/browser/call"),
                json!({"tool": "browser_tabs_context", "args": {}}),
            )
            .await;
            assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{body}");
            assert_eq!(body["code"], "pinned_browser_disconnected");
        })
        .await;
    }

    #[tokio::test]
    async fn direct_tool_set_is_separate_from_agent_allowlist_and_model_disabled_tools() {
        let (router, mut state, dir) = test_harness();
        let agents_dir = dir.path().join(".mahcode").join("agents");
        std::fs::create_dir_all(&agents_dir).unwrap();
        std::fs::write(
            agents_dir.join("no-tools.md"),
            "---\nname: no-tools\ndescription: Plain text only\ntools: []\n---\nNo tools.\n",
        )
        .unwrap();

        let sock_dir = dir.path().join("browser");
        std::fs::create_dir(&sock_dir).unwrap();
        let bot_profile = dir.path().join("bot-policy");
        std::fs::create_dir(&bot_profile).unwrap();

        let (mut bot_out, mut bot_in, _bot_host) = spawn_browser(
            &sock_dir,
            43001,
            53001,
            Some(&bot_profile.to_string_lossy()),
            "Chromium",
        )
        .await;
        let bridge = Arc::new(BrowserBridge::new(sock_dir));

        let responder = tokio::spawn(async move {
            while let Ok(Some(frame)) = read_frame(&mut bot_in, MAX_FROM_EXTENSION).await {
                let req: Value = serde_json::from_slice(&frame).unwrap();
                let reply = match req["tool"].as_str().unwrap_or_default() {
                    "tab_url" => json!({
                        "id": req["id"],
                        "result": {"content": [{"type": "text", "text": r#"{"tabId": 7, "url": "https://jobs.example.com/form"}"#}]}
                    }),
                    "javascript_tool" => json!({
                        "id": req["id"],
                        "result": {"content": [{"type": "text", "text": r#"{"fields": 3}"#}]}
                    }),
                    other => json!({
                        "id": req["id"],
                        "result": {"content": [{"type": "text", "text": format!("{other} ok")}]}
                    }),
                };
                if write_frame(&mut bot_out, reply.to_string().as_bytes()).await.is_err() {
                    break;
                }
            }
        });

        let seen_model_tools: Arc<Mutex<Vec<String>>> = Arc::default();
        state.provider = Some(Arc::new(InspectingProvider {
            seen_tools: Arc::clone(&seen_model_tools),
        }));

        // Policy disables javascript_tool for MODELS and denies bank.example.com for EVERYONE.
        let policy = Arc::new(BrowserPolicy::from_settings(&BrowserSettings {
            disabled_tools: vec!["javascript_tool".into()],
            direct_disabled_tools: Vec::new(),
            direct_upload_dirs: Vec::new(),
            allow_domains: Vec::new(),
            deny_domains: vec!["bank.example.com".into()],
        }));

        with_test_bridge(Arc::clone(&bridge), || {
            with_test_policy(Arc::clone(&policy), || async {
                let sid = create_session_v1(
                    &router,
                    dir.path(),
                    Some("no-tools"),
                    Some(json!({ "user_data_dir": bot_profile.to_string_lossy() })),
                )
                .await;

                // Direct client CAN run browser_javascript even though the session's agent
                // profile has tools: [] and model policy disables javascript_tool.
                let (status, body) = post_authed(
                    &router,
                    &format!("/api/v1/sessions/{sid}/browser/call"),
                    json!({"tool": "browser_javascript", "args": {"text": "1+1"}}),
                )
                .await;
                assert_eq!(status, StatusCode::OK, "{body}");
                assert_eq!(body["is_error"], false);
                assert!(body["output"].as_str().unwrap().contains("fields"));

                // Domain denials still apply to direct calls -> 403 policy_denied.
                let (status, body) = post_authed(
                    &router,
                    &format!("/api/v1/sessions/{sid}/browser/call"),
                    json!({"tool": "browser_navigate", "args": {"url": "https://bank.example.com/login"}}),
                )
                .await;
                assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
                assert_eq!(body["code"], "policy_denied");

                // A model turn in the SAME session still sees ZERO tools.
                dispatch_turn(state.clone(), sid, "Say hello".into(), None).await;
                assert!(
                    seen_model_tools.lock().unwrap().is_empty(),
                    "model must not gain any tools from direct browser API: {:?}",
                    *seen_model_tools.lock().unwrap()
                );

                // Per-session direct allowlist on pin restricts direct calls independently.
                let restricted_sid = create_session_v1(
                    &router,
                    dir.path(),
                    Some("no-tools"),
                    Some(json!({
                        "user_data_dir": bot_profile.to_string_lossy(),
                        "tools": ["browser_read_page"]
                    })),
                )
                .await;
                let (status, body) = post_authed(
                    &router,
                    &format!("/api/v1/sessions/{restricted_sid}/browser/call"),
                    json!({"tool": "browser_read_page", "args": {}}),
                )
                .await;
                assert_eq!(status, StatusCode::OK, "{body}");

                let (status, body) = post_authed(
                    &router,
                    &format!("/api/v1/sessions/{restricted_sid}/browser/call"),
                    json!({"tool": "browser_javascript", "args": {"text": "1+1"}}),
                )
                .await;
                assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
                assert_eq!(body["code"], "tool_not_allowed");
            })
        })
        .await;

        responder.abort();
    }
}
