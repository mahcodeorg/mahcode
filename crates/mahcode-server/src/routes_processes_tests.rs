//! Tests for the background process REST routes.

use std::sync::Arc;

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{Method, Request, StatusCode};
use chrono::{TimeZone, Utc};
use mahcode_core::{BackgroundProcess, EventBus, ProcessEngine, ProcessHost, SessionId};
use serde_json::{Value, json};
use tempfile::TempDir;
use tower::ServiceExt;

use crate::process_registry::{ProcessRegistry, ProcessRegistryConfig};
use crate::routes::{AppState, build_router};
use crate::routes_processes::ProcessLogResponse;
use crate::{Database, TranscriptManager};

struct Fixture {
    router: Router,
    registry: ProcessRegistry,
    _dir: TempDir,
}

fn fixture() -> Fixture {
    let db = Arc::new(Database::open_in_memory().expect("database opens"));
    let dir = TempDir::new().expect("temp dir");
    let event_bus = EventBus::default();
    let registry = ProcessRegistry::with_config(
        Some(Arc::clone(&db)),
        event_bus.clone(),
        dir.path().join("processes"),
        ProcessRegistryConfig::default(),
    );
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
        processes: registry.clone(),
        terminals: std::sync::Arc::new(crate::terminals::TerminalRegistry::in_memory_for_tests()),
    };
    Fixture {
        router: build_router(state),
        registry,
        _dir: dir,
    }
}

async fn send(router: &Router, method: Method, uri: &str) -> (StatusCode, Value) {
    let request = Request::builder()
        .method(method)
        .uri(uri)
        .body(Body::empty())
        .unwrap();
    let response = router.clone().oneshot(request).await.expect("response");
    let status = response.status();
    let body = to_bytes(response.into_body(), 16 * 1024 * 1024)
        .await
        .expect("body");
    (status, serde_json::from_slice(&body).unwrap_or(Value::Null))
}

#[tokio::test]
async fn list_returns_session_processes_newest_first() {
    let fx = fixture();
    let session = SessionId::new();
    let mut old = BackgroundProcess::native(session, "old");
    old.started_at = Utc.timestamp_opt(10, 0).unwrap();
    let old = fx.registry.register(old).unwrap();
    let new = fx
        .registry
        .register(BackgroundProcess::native(session, "new"))
        .unwrap();
    fx.registry
        .register(BackgroundProcess::native(SessionId::new(), "other"))
        .unwrap();

    let (status, body) = send(
        &fx.router,
        Method::GET,
        &format!("/api/sessions/{}/processes", session.0),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let ids: Vec<_> = body
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["id"].clone())
        .collect();
    assert_eq!(ids, vec![json!(new.id), json!(old.id)]);
    assert_eq!(body[0]["engine"], json!("native"));
    assert_eq!(body[0]["status"], json!("running"));

    let (status, _) = send(
        &fx.router,
        Method::GET,
        "/api/sessions/not-a-uuid/processes",
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn log_returns_tail_and_truncation_flag() {
    let fx = fixture();
    let process = fx
        .registry
        .register(BackgroundProcess::native(SessionId::new(), "x"))
        .unwrap();
    fx.registry.append_output(&process.id, b"0123456789");

    let (status, body) = send(
        &fx.router,
        Method::GET,
        &format!("/api/processes/{}/log", process.id),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let log: ProcessLogResponse = serde_json::from_value(body).unwrap();
    assert_eq!(
        log,
        ProcessLogResponse {
            text: "0123456789".into(),
            truncated: false
        }
    );

    let uri = format!("/api/processes/{}/log?tail_bytes=4", process.id);
    let (status, body) = send(&fx.router, Method::GET, &uri).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, json!({ "text": "6789", "truncated": true }));

    let (status, body) = send(&fx.router, Method::GET, "/api/processes/bp_nope/log").await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert!(body["error"].is_string());
}

#[tokio::test]
async fn kill_returns_404_and_409_for_unkillable_or_finished() {
    let fx = fixture();
    let session = SessionId::new();
    let (status, _) = send(&fx.router, Method::POST, "/api/processes/bp_nope/kill").await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    fx.registry
        .register(BackgroundProcess::new(
            "task-1",
            session,
            ProcessEngine::Antigravity,
            "ag",
        ))
        .unwrap();
    let (status, body) = send(&fx.router, Method::POST, "/api/processes/task-1/kill").await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert!(body["error"].as_str().unwrap().contains("not killable"));

    let native = fx
        .registry
        .register(BackgroundProcess::native(session, "done"))
        .unwrap();
    fx.registry
        .finish(&native.id, mahcode_core::ProcessStatus::Exited, Some(0));
    let (status, body) = send(
        &fx.router,
        Method::POST,
        &format!("/api/processes/{}/kill", native.id),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert!(body["error"].as_str().unwrap().contains("not running"));
}

#[cfg(unix)]
#[tokio::test]
async fn kill_terminates_running_native_process() {
    use std::os::unix::process::CommandExt;
    let fx = fixture();
    let mut child = std::process::Command::new("sleep")
        .arg("30")
        .process_group(0)
        .spawn()
        .unwrap();
    let mut process = BackgroundProcess::native(SessionId::new(), "sleep 30");
    process.pid = Some(child.id());
    let process = fx.registry.register(process).unwrap();

    let (status, body) = send(
        &fx.router,
        Method::POST,
        &format!("/api/processes/{}/kill", process.id),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["id"], json!(process.id));
    assert_eq!(body["status"], json!("killed"));
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while child.try_wait().unwrap().is_none() {
        assert!(std::time::Instant::now() < deadline, "sleep survived kill");
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    let (_, list) = send(
        &fx.router,
        Method::GET,
        &format!("/api/sessions/{}/processes", process.session_id.0),
    )
    .await;
    assert_eq!(list[0]["status"], json!("killed"));
}
