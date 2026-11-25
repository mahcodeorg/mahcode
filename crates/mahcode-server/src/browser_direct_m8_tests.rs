//! Mock-extension integration tests for Unit M8: frame-aware input,
//! allowlisted file upload, waits, and direct-only tool isolation.

use std::sync::Arc;

use axum::http::StatusCode;
use mahcode_browser::bridge::BrowserBridge;
use mahcode_browser::policy::BrowserPolicy;
use mahcode_browser::protocol::{MAX_FROM_EXTENSION, read_frame, write_frame};
use mahcode_core::BrowserSettings;
use serde_json::{Value, json};

use crate::browser_direct::with_test_policy;
use crate::browser_direct_tests::with_browser::{create_session_v1, spawn_browser};
use crate::browser_direct_tests::{post_authed, test_harness};
use crate::browser_pin::with_test_bridge;

#[test]
fn m8_direct_tools_are_excluded_from_model_schemas_and_batch_aliases() {
    let direct_names = [
        "browser_list_frames",
        "browser_evaluate_frame",
        "browser_frame_click",
        "browser_frame_type",
        "browser_frame_set_value",
        "browser_frame_upload",
        "browser_wait_navigation",
        "browser_wait_network_idle",
        "browser_wait_selector",
    ];
    for name in direct_names {
        assert!(
            mahcode_browser::tools::remote_name(name).is_none(),
            "{name} must not resolve as a model tool"
        );
        let spec = mahcode_browser::tools::direct_tool_spec(name)
            .unwrap_or_else(|| panic!("{name} must be registered as a direct tool"));
        assert!(spec.remote.starts_with("direct_"));
    }
    let model_tools = mahcode_browser::tools::browser_tools(
        Arc::new(BrowserBridge::new("/nonexistent".into())),
        Arc::new(BrowserPolicy::default()),
    );
    for tool in &model_tools {
        assert!(
            !direct_names.contains(&tool.name()),
            "model registry leaked direct-only tool {}",
            tool.name()
        );
    }
    let settings = BrowserSettings {
        direct_disabled_tools: vec!["browser_frame_upload".into(), "browser_wait_selector".into()],
        ..Default::default()
    };
    let policy = BrowserPolicy::from_settings(&settings);
    assert!(policy.is_direct_disabled("direct_frame_upload"));
    assert!(policy.is_direct_disabled("direct_wait_selector"));
}

#[tokio::test]
async fn frame_input_and_waits_relay_and_map_structured_errors() {
    let (router, _state, dir) = test_harness();
    let sock_dir = dir.path().join("browser");
    std::fs::create_dir(&sock_dir).unwrap();
    let (mut output, mut input, _host) =
        spawn_browser(&sock_dir, 47201, 57201, None, "Chrome").await;
    let bridge = Arc::new(BrowserBridge::new(sock_dir));

    let responder = tokio::spawn(async move {
        let script = [
            ("direct_frame_click", r#"{"ok":true,"frameId":3,"x":120,"y":240}"#, false),
            ("direct_frame_type", r#"{"ok":true,"typed":5,"keys":["Enter"]}"#, false),
            ("direct_frame_set_value", r#"{"ok":true,"tag":"input","type":"text"}"#, false),
            ("direct_frame_click", r#"{"code":"element_not_found","message":"missing button"}"#, true),
            ("direct_wait_navigation", r#"{"ok":true,"tabId":7,"url":"https://jobs.example/done","title":"Done"}"#, false),
            ("direct_wait_network_idle", r#"{"code":"timeout","message":"still 2 requests in flight"}"#, true),
            ("direct_wait_selector", r#"{"code":"timeout","message":"selector not found in time"}"#, true),
        ];
        for (expected_tool, text, is_error) in script {
            let bytes = read_frame(&mut input, MAX_FROM_EXTENSION).await.unwrap().unwrap();
            let req: Value = serde_json::from_slice(&bytes).unwrap();
            assert_eq!(req["tool"], expected_tool);
            let reply = json!({
                "id": req["id"],
                "result": { "content": [{ "type": "text", "text": text }], "isError": is_error }
            });
            write_frame(&mut output, reply.to_string().as_bytes()).await.unwrap();
        }
    });

    with_test_bridge(bridge, || async {
        let sid = create_session_v1(&router, dir.path(), None, Some(json!({"pid": 47201}))).await;
        let uri = format!("/api/v1/sessions/{sid}/browser/call");

        let (status, body) = post_authed(&router, &uri, json!({
            "tool": "browser_frame_click",
            "args": { "tabId": 7, "frameId": 3, "selector": "button.next" }
        })).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert!(body["output"].as_str().unwrap().contains("\"x\":120"));

        let (status, body) = post_authed(&router, &uri, json!({
            "tool": "browser_frame_type",
            "args": { "tabId": 7, "frameId": 3, "selector": "input", "text": "hello", "keys": ["Enter"] }
        })).await;
        assert_eq!(status, StatusCode::OK, "{body}");

        let (status, body) = post_authed(&router, &uri, json!({
            "tool": "browser_frame_set_value",
            "args": { "tabId": 7, "frameId": 3, "selector": "input[name=q]", "value": "Rust" }
        })).await;
        assert_eq!(status, StatusCode::OK, "{body}");

        let (status, body) = post_authed(&router, &uri, json!({
            "tool": "browser_frame_click",
            "args": { "tabId": 7, "frameId": 3, "selector": "#missing" }
        })).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
        assert_eq!(body["code"], "element_not_found");

        let (status, body) = post_authed(&router, &uri, json!({
            "tool": "browser_wait_navigation",
            "args": { "tabId": 7, "urlPattern": "/done", "timeout_ms": 5000 }
        })).await;
        assert_eq!(status, StatusCode::OK, "{body}");

        let (status, body) = post_authed(&router, &uri, json!({
            "tool": "browser_wait_network_idle",
            "args": { "tabId": 7, "idle_ms": 500, "timeout_ms": 2000 }
        })).await;
        assert_eq!(status, StatusCode::GATEWAY_TIMEOUT, "{body}");
        assert_eq!(body["code"], "timeout");

        let (status, body) = post_authed(&router, &uri, json!({
            "tool": "browser_wait_selector",
            "args": { "tabId": 7, "frameId": 3, "selector": ".done", "timeout_ms": 2000 }
        })).await;
        assert_eq!(status, StatusCode::GATEWAY_TIMEOUT, "{body}");
        assert_eq!(body["code"], "timeout");
    })
    .await;
    responder.await.unwrap();
}

#[tokio::test]
async fn frame_upload_enforces_direct_upload_dirs_and_canonicalizes_paths() {
    let (router, _state, dir) = test_harness();
    let sock_dir = dir.path().join("browser");
    let allowed_dir = dir.path().join("uploads");
    let secret_dir = dir.path().join("private");
    std::fs::create_dir(&sock_dir).unwrap();
    std::fs::create_dir(&allowed_dir).unwrap();
    std::fs::create_dir(&secret_dir).unwrap();

    let cv_file = allowed_dir.join("cv.pdf");
    let secret_file = secret_dir.join("secret.txt");
    std::fs::write(&cv_file, b"%PDF-1.4").unwrap();
    std::fs::write(&secret_file, b"top-secret").unwrap();
    let canonical_cv = std::fs::canonicalize(&cv_file).unwrap().to_string_lossy().into_owned();
    let symlink_escape = allowed_dir.join("escape.pdf");
    std::os::unix::fs::symlink(&secret_file, &symlink_escape).unwrap();

    let (mut output, mut input, _host) =
        spawn_browser(&sock_dir, 47202, 57202, None, "Chrome").await;
    let bridge = Arc::new(BrowserBridge::new(sock_dir));

    let expected_path = canonical_cv.clone();
    let responder = tokio::spawn(async move {
        // Only the single allowed upload should reach the extension; denied paths must be blocked in Rust.
        let bytes = read_frame(&mut input, MAX_FROM_EXTENSION).await.unwrap().unwrap();
        let req: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(req["tool"], "direct_frame_upload");
        assert_eq!(req["args"]["paths"], json!([expected_path]));
        let reply = json!({
            "id": req["id"],
            "result": { "content": [{ "type": "text", "text": r#"{"ok":true,"frameId":3,"count":1}"# }] }
        });
        write_frame(&mut output, reply.to_string().as_bytes()).await.unwrap();
        assert!(
            tokio::time::timeout(
                std::time::Duration::from_millis(100),
                read_frame(&mut input, MAX_FROM_EXTENSION)
            )
            .await
            .is_err(),
            "denied upload must never reach the extension"
        );
    });

    let policy = Arc::new(BrowserPolicy::from_settings(&BrowserSettings {
        direct_upload_dirs: vec![allowed_dir.to_string_lossy().into()],
        ..Default::default()
    }));

    with_test_bridge(bridge, || {
        with_test_policy(policy, || async {
            let sid = create_session_v1(&router, dir.path(), None, Some(json!({"pid": 47202}))).await;
            let uri = format!("/api/v1/sessions/{sid}/browser/call");

            // Denied: outside allowlisted dir
            let (status, body) = post_authed(&router, &uri, json!({
                "tool": "browser_frame_upload",
                "args": { "tabId": 7, "frameId": 3, "selector": "input[type=file]", "paths": [secret_file.to_string_lossy()] }
            })).await;
            assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
            assert_eq!(body["code"], "upload_path_denied");

            // Denied: symlink escape from inside allowlisted dir
            let (status, body) = post_authed(&router, &uri, json!({
                "tool": "browser_frame_upload",
                "args": { "tabId": 7, "frameId": 3, "selector": "input[type=file]", "paths": [symlink_escape.to_string_lossy()] }
            })).await;
            assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
            assert_eq!(body["code"], "upload_path_denied");

            // Allowed: inside direct_upload_dirs
            let (status, body) = post_authed(&router, &uri, json!({
                "tool": "browser_frame_upload",
                "args": { "tabId": 7, "frameId": 3, "selector": "input[type=file]", "paths": [cv_file.to_string_lossy()] }
            })).await;
            assert_eq!(status, StatusCode::OK, "{body}");
        })
    })
    .await;
    responder.await.unwrap();
}

#[tokio::test]
async fn frame_click_is_denied_on_blocked_frame_domain() {
    let (router, _state, dir) = test_harness();
    let sock_dir = dir.path().join("browser");
    std::fs::create_dir(&sock_dir).unwrap();
    let (mut output, mut input, _host) =
        spawn_browser(&sock_dir, 47203, 57203, None, "Chrome").await;
    let bridge = Arc::new(BrowserBridge::new(sock_dir));

    let responder = tokio::spawn(async move {
        for expected in ["tab_url", "direct_list_frames"] {
            let bytes = read_frame(&mut input, MAX_FROM_EXTENSION).await.unwrap().unwrap();
            let req: Value = serde_json::from_slice(&bytes).unwrap();
            assert_eq!(req["tool"], expected);
            let text = if expected == "tab_url" {
                r#"{"tabId":7,"url":"https://jobs.example/"}"#
            } else {
                r#"[{"frameId":3,"documentId":"doc3","url":"https://bank.example/pay"}]"#
            };
            let reply = json!({ "id": req["id"], "result": { "content": [{ "type": "text", "text": text }] } });
            write_frame(&mut output, reply.to_string().as_bytes()).await.unwrap();
        }
        assert!(
            tokio::time::timeout(
                std::time::Duration::from_millis(100),
                read_frame(&mut input, MAX_FROM_EXTENSION)
            )
            .await
            .is_err()
        );
    });

    let policy = Arc::new(BrowserPolicy::from_settings(&BrowserSettings {
        deny_domains: vec!["bank.example".into()],
        ..Default::default()
    }));

    with_test_bridge(bridge, || {
        with_test_policy(policy, || async {
            let sid = create_session_v1(&router, dir.path(), None, Some(json!({"pid": 47203}))).await;
            let uri = format!("/api/v1/sessions/{sid}/browser/call");
            let (status, body) = post_authed(&router, &uri, json!({
                "tool": "browser_frame_click",
                "args": { "tabId": 7, "frameId": 3, "selector": "button" }
            })).await;
            assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
            assert_eq!(body["code"], "policy_denied");
        })
    })
    .await;
    responder.await.unwrap();
}
