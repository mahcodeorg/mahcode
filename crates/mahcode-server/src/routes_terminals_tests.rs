//! Tests for [`crate::routes_terminals`].

use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{Method, Request, StatusCode};
use futures_util::{SinkExt, StreamExt};
use mahcode_core::EventBus;
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::net::TcpListener;
use tokio::time::timeout;
use tokio_tungstenite::connect_async;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::protocol::Message as TungsteniteMessage;
use tower::ServiceExt;

use crate::routes::{AppState, build_router};
use crate::terminals::TerminalRegistry;
use crate::{Database, ProjectRecord, TranscriptManager};

struct Fixture {
    router: Router,
    state: AppState,
    project_id: String,
    _dir: TempDir,
}

fn fixture() -> Fixture {
    let db = Arc::new(Database::open_in_memory().expect("database opens"));
    let dir = TempDir::new().expect("temp dir");
    let project = ProjectRecord {
        id: "proj-test-1".to_string(),
        path: dir.path().to_str().unwrap().to_string(),
        name: "demo".to_string(),
        created_at: chrono::Utc::now(),
    };
    db.insert_project(&project).expect("project created");
    let event_bus = EventBus::default();
    let terminals = Arc::new(TerminalRegistry::new(Some(dir.path().join("terminals"))));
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
        models: Default::default(),
        discovered_models: Arc::default(),
        default_model: None,
        max_provider_retries: 10,
        event_bus,
        relay: Default::default(),
        web_provider: Arc::new(crate::web_provider::WebProvider::unavailable_for_tests()),
        antigravity_quota: crate::antigravity_quota::AntigravityQuotaCache::new(),
        opencode_quota: crate::opencode_quota::OpenCodeQuotaCache::new(),
        processes: crate::process_registry::ProcessRegistry::in_memory_for_tests(),
        terminals,
    };
    Fixture {
        router: build_router(state.clone()),
        state,
        project_id: project.id,
        _dir: dir,
    }
}

async fn send_json(
    router: &Router,
    method: Method,
    uri: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let mut builder = Request::builder().method(method).uri(uri);
    let body = if let Some(json_body) = body {
        builder = builder.header("content-type", "application/json");
        Body::from(json_body.to_string())
    } else {
        Body::empty()
    };
    let response = router
        .clone()
        .oneshot(builder.body(body).unwrap())
        .await
        .expect("response");
    let status = response.status();
    let bytes = to_bytes(response.into_body(), 4 * 1024 * 1024)
        .await
        .expect("body");
    (status, serde_json::from_slice(&bytes).unwrap_or(Value::Null))
}

#[tokio::test]
async fn terminal_rest_lifecycle() {
    let fx = fixture();

    let (status, created) = send_json(
        &fx.router,
        Method::POST,
        &format!("/api/projects/{}/terminals", fx.project_id),
        Some(json!({ "title": "Main", "cols": 100, "rows": 30, "save_history": true })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let id = created["id"].as_str().expect("id").to_string();
    assert_eq!(created["title"], "Main");
    assert_eq!(created["cols"], 100);
    assert_eq!(created["rows"], 30);
    assert_eq!(created["save_history"], true);
    assert_eq!(created["status"], "running");

    let (status, list) = send_json(
        &fx.router,
        Method::GET,
        &format!("/api/projects/{}/terminals", fx.project_id),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(list.as_array().unwrap().len(), 1);

    let (status, patched) = send_json(
        &fx.router,
        Method::PATCH,
        &format!("/api/terminals/{id}"),
        Some(json!({ "title": "Renamed", "save_history": false })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(patched["title"], "Renamed");
    assert_eq!(patched["save_history"], false);

    let (status, history) = send_json(
        &fx.router,
        Method::GET,
        &format!("/api/terminals/{id}/history"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(history["text"].is_string());
    assert!(history["bytes"].is_number());

    let (status, _) = send_json(&fx.router, Method::DELETE, &format!("/api/terminals/{id}"), None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    let (status, _) = send_json(&fx.router, Method::DELETE, &format!("/api/terminals/{id}"), None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn terminal_ws_streams_and_handles_control_frames() {
    let fx = fixture();
    let (status, created) = send_json(
        &fx.router,
        Method::POST,
        &format!("/api/projects/{}/terminals", fx.project_id),
        Some(json!({ "title": "WS Test" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let id = created["id"].as_str().unwrap().to_string();

    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("addr");
    let router = fx.router.clone();
    tokio::spawn(async move {
        axum::serve(listener, router).await.expect("serve");
    });

    let mut req = format!("ws://{addr}/api/terminals/{id}/ws")
        .into_client_request()
        .expect("ws request");
    req.headers_mut().insert(
        "Sec-WebSocket-Protocol",
        crate::cors::WS_PROTOCOL.parse().unwrap(),
    );
    let (mut ws, response) = connect_async(req).await.expect("ws connect");
    assert_eq!(
        response
            .headers()
            .get("sec-websocket-protocol")
            .and_then(|v| v.to_str().ok()),
        Some(crate::cors::WS_PROTOCOL)
    );

    ws.send(TungsteniteMessage::Text(r#"{"type":"ping"}"#.into()))
        .await
        .expect("send ping");

    let mut got_pong = false;
    let deadline = tokio::time::Instant::now() + Duration::from_secs(3);
    while tokio::time::Instant::now() < deadline {
        if let Ok(Some(Ok(TungsteniteMessage::Text(txt)))) = timeout(Duration::from_millis(200), ws.next()).await
            && txt.as_str().contains(r#""type":"pong""#)
        {
            got_pong = true;
            break;
        }
    }
    assert!(got_pong, "expected pong control response");

    ws.send(TungsteniteMessage::Text(
        r#"{"type":"resize","cols":120,"rows":40}"#.into(),
    ))
    .await
    .expect("send resize");
    // A Windows terminal takes `\r` for Enter, and PowerShell 5 has no `&&`.
    let command = if cfg!(windows) { "echo WS_PTY_HELLO\rexit 0\r" } else { "echo WS_PTY_HELLO && exit 0\n" };
    ws.send(TungsteniteMessage::Text(command.into()))
        .await
        .expect("send command");

    let mut output = Vec::new();
    let mut got_exit = false;
    let deadline = tokio::time::Instant::now() + Duration::from_secs(if cfg!(windows) { 60 } else { 5 });
    while tokio::time::Instant::now() < deadline {
        match timeout(Duration::from_millis(250), ws.next()).await {
            Ok(Some(Ok(TungsteniteMessage::Binary(bytes)))) => output.extend_from_slice(&bytes),
            Ok(Some(Ok(TungsteniteMessage::Text(txt)))) => {
                let val: Value = serde_json::from_str(txt.as_str()).unwrap_or(Value::Null);
                if val["type"] == "exit" {
                    assert_eq!(val["code"], 0);
                    got_exit = true;
                    break;
                }
            }
            Ok(None) => break,
            _ => {}
        }
    }

    assert!(
        String::from_utf8_lossy(&output).contains("WS_PTY_HELLO"),
        "expected WS_PTY_HELLO in output, got: {}",
        String::from_utf8_lossy(&output)
    );
    assert!(got_exit, "expected exit control frame");
    let rec = fx.state.terminals.get(&id).expect("record");
    assert_eq!(rec.cols, 120);
    assert_eq!(rec.rows, 40);
}
