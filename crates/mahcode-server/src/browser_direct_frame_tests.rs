use std::sync::Arc;
use axum::http::StatusCode;
use mahcode_browser::bridge::BrowserBridge;
use mahcode_browser::protocol::{read_frame, write_frame, MAX_FROM_EXTENSION};
use serde_json::{json, Value};
use crate::browser_direct_tests::{post_authed, test_harness};
use crate::browser_direct_tests::with_browser::{create_session_v1, spawn_browser};
use crate::browser_pin::with_test_bridge;

#[tokio::test]
async fn frame_calls_and_structured_errors_are_session_scoped() {
    let (router, _state, dir) = test_harness();
    let sock_dir = dir.path().join("browser");
    std::fs::create_dir(&sock_dir).unwrap();
    let (mut output, mut input, _host) = spawn_browser(&sock_dir, 47101, 57101, None, "Chrome").await;
    let bridge = Arc::new(BrowserBridge::new(sock_dir));
    let responder = tokio::spawn(async move {
        for i in 0..6 {
            let bytes = read_frame(&mut input, MAX_FROM_EXTENSION).await.unwrap().unwrap();
            let req: Value = serde_json::from_slice(&bytes).unwrap();
            assert!(req["session"].as_str().is_some());
            let (text, error) = match i {
                0 => (r#"[{"frameId":3,"parentFrameId":0,"url":"https://example.org","origin":"https://example.org","crossOrigin":true}]"#.to_owned(), false),
                1 => (r#"{"value":42}"#.to_owned(), false),
                _ => (json!({"code": (["frame_not_found", "frame_detached", "eval_error", "result_too_large"][i-2]), "message":"test detail"}).to_string(), true),
            };
            let reply = json!({"id":req["id"],"result":{"content":[{"type":"text","text":text}],"isError":error}});
            write_frame(&mut output, reply.to_string().as_bytes()).await.unwrap();
        }
    });
    with_test_bridge(bridge, || async {
        let sid = create_session_v1(&router, dir.path(), None, Some(json!({"pid":47101}))).await;
        let uri = format!("/api/v1/sessions/{sid}/browser/call");
        let (status, body) = post_authed(&router, &uri, json!({"tool":"browser_list_frames","args":{"tabId":7}})).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert!(body["output"].as_str().unwrap().contains("crossOrigin"));
        for (index, expected) in ["ok", "frame_not_found", "frame_detached", "eval_error", "result_too_large"].iter().enumerate() {
            let (status, body) = post_authed(&router, &uri, json!({"tool":"browser_evaluate_frame","args":{"tabId":7,"frameId":3,"expression":"42"}})).await;
            if index == 0 { assert_eq!(status, StatusCode::OK, "{body}"); }
            else { assert_ne!(status, StatusCode::OK); assert_eq!(body["code"], *expected); assert_eq!(body["message"], "test detail"); }
        }
    }).await;
    responder.await.unwrap();
}

#[test]
fn frame_tools_are_not_agent_tools_or_batch_aliases() {
    for name in ["browser_list_frames", "browser_evaluate_frame", "direct_evaluate_frame", "direct_list_frames"] {
        assert!(mahcode_browser::tools::remote_name(name).is_none());
    }
    assert!(mahcode_browser::tools::direct_tool_spec("browser_evaluate_frame").is_some());
    let settings = mahcode_core::BrowserSettings { direct_disabled_tools: vec!["browser_evaluate_frame".into()], ..Default::default() };
    assert!(mahcode_browser::policy::BrowserPolicy::from_settings(&settings).is_direct_disabled("direct_evaluate_frame"));
    assert!(mahcode_browser::tools::RELAY_TOOLS.iter().all(|spec| !spec.remote.starts_with("direct_")));
}

#[tokio::test]
async fn denied_frame_domain_is_not_evaluated() {
    use mahcode_browser::policy::BrowserPolicy;
    use mahcode_core::BrowserSettings;
    use crate::browser_direct::with_test_policy;
    let (router, _state, dir) = test_harness();
    let sock_dir = dir.path().join("browser");
    std::fs::create_dir(&sock_dir).unwrap();
    let (mut output, mut input, _host) = spawn_browser(&sock_dir, 47102, 57102, None, "Chrome").await;
    let bridge = Arc::new(BrowserBridge::new(sock_dir));
    let responder = tokio::spawn(async move {
        for expected in ["tab_url", "direct_list_frames"] {
            let bytes = read_frame(&mut input, MAX_FROM_EXTENSION).await.unwrap().unwrap();
            let req: Value = serde_json::from_slice(&bytes).unwrap();
            assert_eq!(req["tool"], expected);
            let text = if expected == "tab_url" { r#"{"tabId":7,"url":"https://jobs.example/"}"# }
                else { r#"[{"frameId":3,"documentId":"doc","url":"https://bank.example/"}]"# };
            let reply = json!({"id":req["id"],"result":{"content":[{"type":"text","text":text}]}});
            write_frame(&mut output, reply.to_string().as_bytes()).await.unwrap();
        }
        assert!(tokio::time::timeout(std::time::Duration::from_millis(100), read_frame(&mut input, MAX_FROM_EXTENSION)).await.is_err());
    });
    let policy = Arc::new(BrowserPolicy::from_settings(&BrowserSettings { deny_domains: vec!["bank.example".into()], ..Default::default() }));
    with_test_bridge(bridge, || with_test_policy(policy, || async {
        let sid = create_session_v1(&router, dir.path(), None, Some(json!({"pid":47102}))).await;
        let uri = format!("/api/v1/sessions/{sid}/browser/call");
        let (status, body) = post_authed(&router, &uri, json!({"tool":"browser_evaluate_frame","args":{"tabId":7,"frameId":3,"expression":"42"}})).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
        assert_eq!(body["code"], "policy_denied");
    })).await;
    responder.await.unwrap();
}

#[test]
fn screenshot_and_click_errors_are_mapped_for_direct_clients() {
    use crate::browser_direct_errors::map_direct_extension_error;
    use mahcode_browser::protocol::BrowserResult;
    for (remote, code) in [
        ("computer", "blank_capture"),
        ("direct_frame_click", "occluded_by_stop_control"),
        ("direct_frame_click", "input_not_delivered"),
        ("direct_frame_type", "input_not_delivered"),
        ("direct_frame_set_value", "input_not_delivered"),
    ] {
        let result = BrowserResult { content: vec![json!({"type":"text", "text":json!({"code":code,"message":"detail"}).to_string()})], is_error: true };
        assert!(map_direct_extension_error(remote, &result).is_some());
        assert!(map_direct_extension_error("other", &result).is_none());
    }
}
