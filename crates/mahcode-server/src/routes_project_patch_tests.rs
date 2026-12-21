//! Tests for [`crate::routes_project_patch`].

use std::sync::Arc;

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{Method, Request, StatusCode};
use mahcode_core::EventBus;
use serde_json::{Value, json};
use tempfile::TempDir;
use tower::ServiceExt;

use crate::routes::{AppState, build_router};
use crate::terminals::TerminalRegistry;
use crate::{Database, ProjectRecord, TranscriptManager};

fn build_test_state(data_dir: &std::path::Path) -> AppState {
    let db = Arc::new(Database::open_in_memory().expect("database opens"));
    let terminals = Arc::new(TerminalRegistry::new(Some(data_dir.join("terminals"))));
    AppState {
        db,
        transcript_mgr: Arc::new(TranscriptManager::new(data_dir.join("transcripts"))),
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
        event_bus: EventBus::default(),
        relay: Default::default(),
        web_provider: Arc::new(crate::web_provider::WebProvider::unavailable_for_tests()),
        antigravity_quota: crate::antigravity_quota::AntigravityQuotaCache::new(),
        opencode_quota: crate::opencode_quota::OpenCodeQuotaCache::new(),
        processes: crate::process_registry::ProcessRegistry::in_memory_for_tests(),
        terminals,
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
        .expect("request executes");
    let status = response.status();
    let bytes = to_bytes(response.into_body(), usize::MAX)
        .await
        .expect("read body");
    let json: Value = serde_json::from_slice(&bytes).expect("valid json response");
    (status, json)
}

fn fixture(names: &[&str]) -> (Router, TempDir) {
    let dir = TempDir::new().expect("temp dir");
    let state = build_test_state(dir.path());
    for name in names {
        state
            .db
            .insert_project(&ProjectRecord {
                id: (*name).to_string(),
                path: format!("{}/{name}", dir.path().display()),
                name: (*name).to_string(),
                created_at: chrono::Utc::now(),
            })
            .expect("project created");
    }
    (build_router(state), dir)
}

async fn patch(router: &Router, id: &str, body: Value) -> (StatusCode, Value) {
    send_json(router, Method::PATCH, &format!("/api/projects/{id}"), Some(body)).await
}

async fn find(router: &Router, id: &str) -> Value {
    let (_, list) = send_json(router, Method::GET, "/api/projects", None).await;
    list.as_array().unwrap().iter().find(|p| p["id"] == id).unwrap().clone()
}

#[tokio::test]
async fn reorder_persists_sort_order() {
    let (router, _dir) = fixture(&["a", "b"]);
    assert!(find(&router, "a").await["sort_order"].is_null());
    let (st, body) = patch(&router, "b", json!({ "sort_order": 0 })).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(body["sort_order"], 0);
    assert_eq!(find(&router, "b").await["sort_order"], 0);
    assert!(find(&router, "b").await["parent_project_id"].is_null());
}

#[tokio::test]
async fn nest_and_unnest() {
    let (router, _dir) = fixture(&["a", "b"]);
    let (st, _) = patch(&router, "b", json!({ "parent_project_id": "a" })).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(find(&router, "b").await["parent_project_id"], "a");
    // Unrelated field keeps the parent.
    patch(&router, "b", json!({ "sort_order": 3 })).await;
    assert_eq!(find(&router, "b").await["parent_project_id"], "a");
    let (st, _) = patch(&router, "b", json!({ "parent_project_id": null })).await;
    assert_eq!(st, StatusCode::OK);
    assert!(find(&router, "b").await["parent_project_id"].is_null());
    assert_eq!(find(&router, "b").await["sort_order"], 3);
}

#[tokio::test]
async fn rejects_self_cycle_missing_and_unknown() {
    let (router, _dir) = fixture(&["a", "b", "c"]);
    let (st, body) = patch(&router, "a", json!({ "parent_project_id": "a" })).await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["error"], "invalid_parent_project");

    let (st, body) = patch(&router, "a", json!({ "parent_project_id": "nope" })).await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["error"], "invalid_parent_project");

    patch(&router, "b", json!({ "parent_project_id": "a" })).await;
    // Cycle: a under its own child.
    let (st, body) = patch(&router, "a", json!({ "parent_project_id": "b" })).await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["error"], "invalid_parent_project");
    // Depth: c under nested b, and a (has children) under c.
    let (st, _) = patch(&router, "c", json!({ "parent_project_id": "b" })).await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
    let (st, _) = patch(&router, "a", json!({ "parent_project_id": "c" })).await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);

    let (st, body) = patch(&router, "ghost", json!({ "sort_order": 1 })).await;
    assert_eq!(st, StatusCode::NOT_FOUND);
    assert_eq!(body["error"], "project_not_found");
}
