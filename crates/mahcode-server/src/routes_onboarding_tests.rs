use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode, header};
use serde_json::{Value, json};
use tempfile::TempDir;
use tower::ServiceExt;

use std::sync::Arc;

use super::*;
use crate::{Database, TranscriptManager};

fn state() -> AppState {
    let directory = TempDir::new().unwrap();
    AppState {
        db: Arc::new(Database::open_in_memory().unwrap()),
        transcript_mgr: Arc::new(TranscriptManager::new(directory.path())),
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
        max_provider_retries: 0,
        event_bus: Default::default(),
        relay: Default::default(),
        web_provider: Arc::new(crate::web_provider::WebProvider::unavailable_for_tests()),
        antigravity_quota: crate::antigravity_quota::AntigravityQuotaCache::new(),
        opencode_quota: crate::opencode_quota::OpenCodeQuotaCache::new(),
        processes: crate::process_registry::ProcessRegistry::in_memory_for_tests(),
        terminals: std::sync::Arc::new(crate::terminals::TerminalRegistry::in_memory_for_tests()),
    }
}

async fn call(state: &AppState, method: &str, uri: &str, body: Value) -> (StatusCode, Value) {
    let response = onboarding_routes()
        .with_state(state.clone())
        .oneshot(
            Request::builder()
                .method(method)
                .uri(uri)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(body.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    let status = response.status();
    let bytes = to_bytes(response.into_body(), 1 << 20).await.unwrap();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

#[tokio::test]
async fn progress_is_saved_for_every_device() {
    let state = state();
    let (_, before) = call(&state, "GET", "/api/onboarding", Value::Null).await;
    assert_eq!(before["show"], json!(true));
    let (status, after) = call(
        &state,
        "PUT",
        "/api/onboarding",
        json!({"state": "skipped"}),
    )
    .await;
    assert_eq!((status, &after["show"]), (StatusCode::OK, &json!(false)));
    let (status, _) = call(&state, "PUT", "/api/onboarding", json!({"state": "x"})).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn an_existing_folder_becomes_one_project_however_often_it_is_sent() {
    let state = state();
    let folder = TempDir::new().unwrap();
    let body = json!({"name": "", "path": folder.path()});
    let (status, first) = call(&state, "POST", "/api/onboarding/project", body.clone()).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(first["is_git"], json!(false));
    let (_, again) = call(&state, "POST", "/api/onboarding/project", body).await;
    assert_eq!(first["project"]["id"], again["project"]["id"]);
    assert_eq!(state.db.list_projects().unwrap().len(), 1);
}

#[tokio::test]
async fn a_missing_folder_is_refused_and_nothing_is_registered() {
    let state = state();
    let body = json!({"name": "x", "path": "/nonexistent/mahcode-test"});
    let (status, _) = call(&state, "POST", "/api/onboarding/project", body).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(state.db.list_projects().unwrap().is_empty());
}

#[tokio::test]
async fn only_listed_api_models_are_checked() {
    let state = state();
    for model in ["claude-code/sonnet", "nobody/nothing"] {
        let (status, _) = call(
            &state,
            "POST",
            "/api/onboarding/check-model",
            json!({"model": model}),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{model}");
    }
}

#[tokio::test]
async fn folders_route_lists_subdirs_and_rejects_relative_paths() {
    let state = state();
    let root = TempDir::new().unwrap();
    std::fs::create_dir_all(root.path().join("repo/.git")).unwrap();
    std::fs::create_dir(root.path().join(".hidden")).unwrap();
    let encoded = root.path().to_string_lossy().replace('/', "%2F");
    let (status, body) = call(
        &state,
        "GET",
        &format!("/api/onboarding/folders?path={encoded}"),
        Value::Null,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let names: Vec<&str> = body["folders"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["repo"]);
    assert_eq!(body["folders"][0]["git"], json!(true));

    let (status, err) = call(
        &state,
        "GET",
        "/api/onboarding/folders?path=relative",
        Value::Null,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(
        err["error"]
            .as_str()
            .unwrap_or("")
            .contains("drive letter")
    );
}
