//! Batch, timeout, cancellation, and warm-call loopback latency tests for the
//! direct browser API.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axum::http::{Method, StatusCode, header::AUTHORIZATION};
use mahcode_browser::bridge::BrowserBridge;
use mahcode_browser::protocol::{MAX_FROM_EXTENSION, read_frame, write_frame};
use serde_json::{Value, json};

use crate::browser_direct_tests::with_browser::{create_session_v1, spawn_browser};
use crate::browser_direct_tests::{post_authed, send_raw, test_harness};
use crate::browser_pin::with_test_bridge;

#[tokio::test]
async fn batch_runs_in_order_and_stops_at_first_error() {
    let (router, _state, dir) = test_harness();
    let sock_dir = dir.path().join("browser");
    std::fs::create_dir(&sock_dir).unwrap();
    let bot_profile = dir.path().join("bot-batch");
    std::fs::create_dir(&bot_profile).unwrap();

    let (mut bot_out, mut bot_in, _bot_host) = spawn_browser(
        &sock_dir,
        44001,
        54001,
        Some(&bot_profile.to_string_lossy()),
        "Chromium",
    )
    .await;
    let bridge = Arc::new(BrowserBridge::new(sock_dir));

    let order: Arc<Mutex<Vec<String>>> = Arc::default();
    let order_clone = Arc::clone(&order);
    let responder = tokio::spawn(async move {
        while let Ok(Some(frame)) = read_frame(&mut bot_in, MAX_FROM_EXTENSION).await {
            let req: Value = serde_json::from_slice(&frame).unwrap();
            let tool = req["tool"].as_str().unwrap().to_owned();
            order_clone.lock().unwrap().push(tool.clone());
            let reply = if req["args"].get("tabId") == Some(&json!(404)) {
                json!({
                    "id": req["id"],
                    "result": {
                        "content": [{"type": "text", "text": "Tab 404 is not in this session's tab group."}],
                        "isError": true
                    }
                })
            } else {
                json!({
                    "id": req["id"],
                    "result": {"content": [{"type": "text", "text": format!("ok:{tool}")}]}
                })
            };
            if write_frame(&mut bot_out, reply.to_string().as_bytes()).await.is_err() {
                break;
            }
        }
    });

    with_test_bridge(Arc::clone(&bridge), || async {
        let sid = create_session_v1(
            &router,
            dir.path(),
            None,
            Some(json!({ "user_data_dir": bot_profile.to_string_lossy() })),
        )
        .await;
        let batch_uri = format!("/api/v1/sessions/{sid}/browser/batch");

        // 1. All 3 steps succeed in exact order.
        let (status, body) = post_authed(
            &router,
            &batch_uri,
            json!({
                "calls": [
                    {"tool": "browser_tabs_context", "args": {}},
                    {"tool": "browser_navigate", "args": {"url": "https://jobs.example"}},
                    {"tool": "browser_read_page", "args": {"filter": "interactive"}}
                ]
            }),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert!(body["stopped_at"].is_null());
        assert!(body["error"].is_null());
        let results = body["results"].as_array().unwrap();
        assert_eq!(results.len(), 3);
        assert_eq!(results[0]["index"], 0);
        assert_eq!(results[0]["output"], "ok:tabs_context_mcp");
        assert_eq!(results[1]["index"], 1);
        assert_eq!(results[1]["output"], "ok:navigate");
        assert_eq!(results[2]["index"], 2);
        assert_eq!(results[2]["output"], "ok:read_page");
        assert_eq!(
            *order.lock().unwrap(),
            vec!["tabs_context_mcp", "navigate", "read_page"]
        );

        // 2. Step 1 returns tool error -> stops at index 1, step 2 never runs.
        order.lock().unwrap().clear();
        let (status, body) = post_authed(
            &router,
            &batch_uri,
            json!({
                "calls": [
                    {"tool": "browser_tabs_context", "args": {}},
                    {"tool": "browser_read_page", "args": {"tabId": 404}},
                    {"tool": "browser_get_page_text", "args": {}}
                ]
            }),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["stopped_at"], 1);
        assert_eq!(body["error"]["code"], "tool_error");
        let results = body["results"].as_array().unwrap();
        assert_eq!(results.len(), 2);
        assert_eq!(results[0]["is_error"], false);
        assert_eq!(results[1]["is_error"], true);
        assert_eq!(*order.lock().unwrap(), vec!["tabs_context_mcp", "read_page"]);

        // 3. Preflight rejects unknown tool in step 1 before running step 0.
        order.lock().unwrap().clear();
        let (status, body) = post_authed(
            &router,
            &batch_uri,
            json!({
                "calls": [
                    {"tool": "browser_tabs_context", "args": {}},
                    {"tool": "browser_bogus", "args": {}}
                ]
            }),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
        assert_eq!(body["code"], "unknown_tool");
        assert_eq!(body["step_index"], 1);
        assert!(order.lock().unwrap().is_empty());
    })
    .await;

    responder.abort();
}

#[tokio::test]
async fn per_call_timeout_returns_504_without_hanging() {
    let (router, _state, dir) = test_harness();
    let sock_dir = dir.path().join("browser");
    std::fs::create_dir(&sock_dir).unwrap();
    let bot_profile = dir.path().join("bot-timeout");
    std::fs::create_dir(&bot_profile).unwrap();

    let (mut bot_out, mut bot_in, _bot_host) = spawn_browser(
        &sock_dir,
        45001,
        55001,
        Some(&bot_profile.to_string_lossy()),
        "Chromium",
    )
    .await;
    let bridge = Arc::new(BrowserBridge::new(sock_dir));

    let seen: Arc<Mutex<Vec<String>>> = Arc::default();
    let seen_clone = Arc::clone(&seen);
    // Answers `tabs_context_mcp` immediately, intentionally hangs on `read_page`.
    let responder = tokio::spawn(async move {
        while let Ok(Some(frame)) = read_frame(&mut bot_in, MAX_FROM_EXTENSION).await {
            let req: Value = serde_json::from_slice(&frame).unwrap();
            let tool = req["tool"].as_str().unwrap().to_owned();
            seen_clone.lock().unwrap().push(tool.clone());
            if tool == "tabs_context_mcp" {
                let reply = json!({
                    "id": req["id"],
                    "result": {"content": [{"type": "text", "text": "ok"}]}
                });
                let _ = write_frame(&mut bot_out, reply.to_string().as_bytes()).await;
            }
        }
    });

    with_test_bridge(Arc::clone(&bridge), || async {
        let sid = create_session_v1(
            &router,
            dir.path(),
            None,
            Some(json!({ "user_data_dir": bot_profile.to_string_lossy() })),
        )
        .await;

        // Single call timeout -> 504 timeout.
        let start = Instant::now();
        let (status, body) = post_authed(
            &router,
            &format!("/api/v1/sessions/{sid}/browser/call"),
            json!({"tool": "browser_read_page", "args": {}, "timeout_ms": 80}),
        )
        .await;
        assert_eq!(status, StatusCode::GATEWAY_TIMEOUT, "{body}");
        assert_eq!(body["code"], "timeout");
        assert!(
            start.elapsed() < Duration::from_secs(2),
            "timeout call took too long: {:?}",
            start.elapsed()
        );

        // Batch timeout on step 1 -> 504 timeout with partial results, step 2 never runs.
        seen.lock().unwrap().clear();
        let (status, body) = post_authed(
            &router,
            &format!("/api/v1/sessions/{sid}/browser/batch"),
            json!({
                "calls": [
                    {"tool": "browser_tabs_context", "args": {}},
                    {"tool": "browser_read_page", "args": {}, "timeout_ms": 80},
                    {"tool": "browser_get_page_text", "args": {}}
                ]
            }),
        )
        .await;
        assert_eq!(status, StatusCode::GATEWAY_TIMEOUT, "{body}");
        assert_eq!(body["code"], "timeout");
        assert_eq!(body["stopped_at"], 1);
        let results = body["results"].as_array().unwrap();
        assert_eq!(results.len(), 2);
        assert_eq!(results[0]["is_error"], false);
        assert_eq!(results[1]["is_error"], true);
        assert_eq!(results[1]["error"]["code"], "timeout");
        assert_eq!(*seen.lock().unwrap(), vec!["tabs_context_mcp", "read_page"]);
    })
    .await;

    responder.abort();
}

#[tokio::test]
async fn session_cancel_interrupts_in_flight_direct_call() {
    let (router, _state, dir) = test_harness();
    let sock_dir = dir.path().join("browser");
    std::fs::create_dir(&sock_dir).unwrap();
    let bot_profile = dir.path().join("bot-cancel");
    std::fs::create_dir(&bot_profile).unwrap();

    let (_bot_out, mut bot_in, _bot_host) = spawn_browser(
        &sock_dir,
        45501,
        55501,
        Some(&bot_profile.to_string_lossy()),
        "Chromium",
    )
    .await;
    let bridge = Arc::new(BrowserBridge::new(sock_dir));

    // Hold the incoming frame without replying until cancel fires.
    let (arrived_tx, arrived_rx) = tokio::sync::oneshot::channel::<()>();
    let responder = tokio::spawn(async move {
        let _ = read_frame(&mut bot_in, MAX_FROM_EXTENSION).await;
        let _ = arrived_tx.send(());
        tokio::time::sleep(Duration::from_secs(30)).await;
    });

    with_test_bridge(Arc::clone(&bridge), || async {
        let sid = create_session_v1(
            &router,
            dir.path(),
            None,
            Some(json!({ "user_data_dir": bot_profile.to_string_lossy() })),
        )
        .await;

        let call_router = router.clone();
        let cancel_router = router.clone();
        let call_uri = format!("/api/v1/sessions/{sid}/browser/call");
        let cancel_uri = format!("/api/sessions/{sid}/cancel");

        let call_fut = post_authed(
            &call_router,
            &call_uri,
            json!({"tool": "browser_read_page", "args": {}, "timeout_ms": 10000}),
        );
        let cancel_fut = async move {
            let _ = arrived_rx.await;
            let (status, _) = send_raw(
                &cancel_router,
                Method::POST,
                &cancel_uri,
                Some("Bearer secret-tok"),
                String::new(),
            )
            .await;
            assert_eq!(status, StatusCode::OK);
        };

        let ((status, body), ()) = tokio::join!(call_fut, cancel_fut);
        assert_eq!(status, StatusCode::CONFLICT, "{body}");
        assert_eq!(body["code"], "cancelled");
    })
    .await;

    responder.abort();
}

#[tokio::test]
async fn loopback_warm_call_latency_under_100ms() {
    let (router, _state, dir) = test_harness();
    let sock_dir = dir.path().join("browser");
    std::fs::create_dir(&sock_dir).unwrap();
    let bot_profile = dir.path().join("bot-bench");
    std::fs::create_dir(&bot_profile).unwrap();

    let (mut bot_out, mut bot_in, _bot_host) = spawn_browser(
        &sock_dir,
        46001,
        56001,
        Some(&bot_profile.to_string_lossy()),
        "Chromium",
    )
    .await;
    let bridge = Arc::new(BrowserBridge::new(sock_dir));

    let responder = tokio::spawn(async move {
        while let Ok(Some(frame)) = read_frame(&mut bot_in, MAX_FROM_EXTENSION).await {
            let req: Value = serde_json::from_slice(&frame).unwrap();
            let reply = json!({
                "id": req["id"],
                "result": {"content": [{"type": "text", "text": "input#email value=ok"}]}
            });
            if write_frame(&mut bot_out, reply.to_string().as_bytes()).await.is_err() {
                break;
            }
        }
    });

    let server_bridge = Arc::clone(&bridge);
    let router = router.layer(axum::middleware::from_fn(
        move |req: axum::extract::Request, next: axum::middleware::Next| {
            let bridge = Arc::clone(&server_bridge);
            async move { with_test_bridge(bridge, || next.run(req)).await }
        },
    ));

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server_task = tokio::spawn(async move {
        axum::serve(listener, router).await.unwrap();
    });

    let client = reqwest::Client::new();
    let create_resp: Value = client
        .post(format!("http://{addr}/api/v1/sessions"))
        .header(AUTHORIZATION, "Bearer secret-tok")
        .json(&json!({
            "directory": dir.path().to_string_lossy(),
            "browser": { "user_data_dir": bot_profile.to_string_lossy() }
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let sid = create_resp["session"]["id"].as_str().unwrap();
    let call_url = format!("http://{addr}/api/v1/sessions/{sid}/browser/call");

    // Warm-up calls (HTTP keep-alive pool + host socket ready).
    for _ in 0..5 {
        let resp = client
            .post(&call_url)
            .header(AUTHORIZATION, "Bearer secret-tok")
            .json(&json!({"tool": "browser_read_page", "args": {"filter": "interactive"}}))
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
    }

    let mut samples_ms = Vec::with_capacity(50);
    for _ in 0..50 {
        let t0 = Instant::now();
        let resp = client
            .post(&call_url)
            .header(AUTHORIZATION, "Bearer secret-tok")
            .json(&json!({"tool": "browser_read_page", "args": {"filter": "interactive"}}))
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let _body: Value = resp.json().await.unwrap();
        samples_ms.push(t0.elapsed().as_secs_f64() * 1000.0);
    }
    samples_ms.sort_by(|a, b| a.total_cmp(b));
    let p50 = samples_ms[samples_ms.len() / 2];
    let p95 = samples_ms[(samples_ms.len() * 95) / 100];
    let p99 = samples_ms[samples_ms.len() - 1];
    eprintln!(
        "direct browser loopback warm-call latency (n=50, mock extension): p50={p50:.2}ms p95={p95:.2}ms p99={p99:.2}ms"
    );
    assert!(p95 < 100.0, "warm-call p95 latency exceeded 100ms: {p95:.2}ms");

    server_task.abort();
    responder.abort();
}

/// Optional live-Chrome warm-call loopback benchmark (read-only: calls
/// `browser_tabs_context` with `createIfEmpty: false` so no tabs or windows
/// are opened). Run explicitly with:
/// `cargo test -p mahcode-server --features browser live_extension_warm_call_latency -- --ignored --nocapture`
#[tokio::test]
#[ignore = "live browser benchmark; requires a connected Chrome extension"]
async fn live_extension_warm_call_latency_benchmark() {
    let (router, _state, dir) = test_harness();
    let browsers = BrowserBridge::global().browsers().await;
    let Some(target) = browsers.first() else {
        eprintln!("no live browser connected; skipping live latency measurement");
        return;
    };

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server_task = tokio::spawn(async move {
        axum::serve(listener, router).await.unwrap();
    });

    let client = reqwest::Client::new();
    let create_resp: Value = client
        .post(format!("http://{addr}/api/v1/sessions"))
        .header(AUTHORIZATION, "Bearer secret-tok")
        .json(&json!({
            "directory": dir.path().to_string_lossy(),
            "browser": { "pid": target.info.pid }
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let sid = create_resp["session"]["id"].as_str().unwrap();
    let call_url = format!("http://{addr}/api/v1/sessions/{sid}/browser/call");

    for _ in 0..3 {
        let resp = client
            .post(&call_url)
            .header(AUTHORIZATION, "Bearer secret-tok")
            .json(&json!({"tool": "browser_tabs_context", "args": {"createIfEmpty": false}}))
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
    }

    let mut samples_ms = Vec::with_capacity(20);
    for _ in 0..20 {
        let t0 = Instant::now();
        let resp = client
            .post(&call_url)
            .header(AUTHORIZATION, "Bearer secret-tok")
            .json(&json!({"tool": "browser_tabs_context", "args": {"createIfEmpty": false}}))
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let _body: Value = resp.json().await.unwrap();
        samples_ms.push(t0.elapsed().as_secs_f64() * 1000.0);
    }
    samples_ms.sort_by(|a, b| a.total_cmp(b));
    let p50 = samples_ms[samples_ms.len() / 2];
    let p95 = samples_ms[(samples_ms.len() * 95) / 100];
    let p99 = samples_ms[samples_ms.len() - 1];
    eprintln!(
        "live Chrome ({} {}, host pid {}) warm-call latency (n=20, tabs_context createIfEmpty=false): p50={p50:.2}ms p95={p95:.2}ms p99={p99:.2}ms",
        target.info.name, target.info.version, target.info.pid
    );
    BrowserBridge::global().clear_session(sid);
    server_task.abort();
}
