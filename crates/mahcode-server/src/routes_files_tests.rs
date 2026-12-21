//! Integration tests for [`crate::routes_files`].

use std::fs;
use std::path::Path;
use std::sync::Arc;

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{Method, Request, StatusCode};
use mahcode_core::EventBus;
use serde_json::Value;
use tempfile::TempDir;
use tower::ServiceExt;

use crate::db_workspaces::{NewWorkspace, WorkspaceKind, WorkspaceSetupState};
use crate::routes::{AppState, build_router};
use crate::terminals::TerminalRegistry;
use crate::{Database, ProjectRecord, TranscriptManager};

struct Fixture {
    router: Router,
    state: AppState,
    workspace_id: String,
    ws_dir: TempDir,
    _data_dir: TempDir,
}

fn build_test_state(data_dir: &Path) -> AppState {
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

fn setup_fixture() -> Fixture {
    let data_dir = TempDir::new().expect("temp data dir");
    let ws_dir = TempDir::new().expect("temp ws dir");
    let state = build_test_state(data_dir.path());
    let project_id = "proj-files-test".to_string();
    let project = ProjectRecord {
        id: project_id.clone(),
        path: ws_dir.path().to_str().unwrap().to_string(),
        name: "files-demo".to_string(),
        created_at: chrono::Utc::now(),
    };
    state.db.insert_project(&project).expect("project created");

    let ws = state
        .db
        .insert_workspace(&NewWorkspace {
            project_id: &project_id,
            path: ws_dir.path().to_str().unwrap(),
            kind: WorkspaceKind::Managed,
            name: "files-ws",
            display_name: None,
            base_ref: None,
            parent_workspace_id: None,
            created_by_session_id: None,
            note: "",
            setup_state: WorkspaceSetupState::None,
            sort_order: None,
        })
        .expect("workspace created");

    Fixture {
        router: build_router(state.clone()),
        state,
        workspace_id: ws.id,
        ws_dir,
        _data_dir: data_dir,
    }
}

async fn get_json(router: Router, uri: &str) -> (StatusCode, Value) {
    let req = Request::builder()
        .method(Method::GET)
        .uri(uri)
        .body(Body::empty())
        .expect("request");
    let resp = router.oneshot(req).await.expect("response");
    let status = resp.status();
    let bytes = to_bytes(resp.into_body(), 1024 * 1024)
        .await
        .expect("body bytes");
    let val: Value = serde_json::from_slice(&bytes).expect("json response");
    (status, val)
}

#[tokio::test]
async fn get_files_happy_path_returns_matches_and_respects_query() {
    let fx = setup_fixture();
    fs::create_dir_all(fx.ws_dir.path().join("src")).expect("mkdir src");
    fs::write(fx.ws_dir.path().join("src/tax.rs"), "").expect("write tax.rs");
    fs::write(fx.ws_dir.path().join("src/lib.rs"), "").expect("write lib.rs");
    fs::write(fx.ws_dir.path().join("README.md"), "").expect("write README.md");

    let uri = format!("/api/workspaces/{}/files?q=tax&limit=50", fx.workspace_id);
    let (status, body) = get_json(fx.router.clone(), &uri).await;
    assert_eq!(status, StatusCode::OK);

    let arr = body.as_array().expect("json array");
    assert_eq!(arr.len(), 1);
    assert_eq!(arr[0]["path"], "src/tax.rs");
    assert_eq!(arr[0]["kind"], "file");

    // Empty query returns dirs and files sorted by depth then path.
    let uri_all = format!("/api/workspaces/{}/files", fx.workspace_id);
    let (status_all, body_all) = get_json(fx.router, &uri_all).await;
    assert_eq!(status_all, StatusCode::OK);
    let all = body_all.as_array().expect("json array");
    assert_eq!(all.len(), 4);
    assert_eq!(all[0]["path"], "README.md");
    assert_eq!(all[0]["kind"], "file");
    assert_eq!(all[1]["path"], "src");
    assert_eq!(all[1]["kind"], "dir");
}

#[tokio::test]
async fn get_files_unknown_workspace_returns_404() {
    let fx = setup_fixture();
    let (status, body) = get_json(fx.router, "/api/workspaces/does-not-exist/files").await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(body["error"], "workspace_not_found");
}

#[tokio::test]
async fn get_files_missing_workspace_path_returns_404() {
    let fx = setup_fixture();
    let missing_dir = fx.ws_dir.path().join("missing-subdir");
    let ws = fx
        .state
        .db
        .insert_workspace(&NewWorkspace {
            project_id: "proj-files-test",
            path: missing_dir.to_str().unwrap(),
            kind: WorkspaceKind::Managed,
            name: "missing-ws",
            display_name: None,
            base_ref: None,
            parent_workspace_id: None,
            created_by_session_id: None,
            note: "",
            setup_state: WorkspaceSetupState::None,
            sort_order: None,
        })
        .expect("workspace created");

    let uri = format!("/api/workspaces/{}/files", ws.id);
    let (status, body) = get_json(fx.router, &uri).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(body["error"], "workspace_path_missing");
}

#[tokio::test]
async fn get_files_clamps_limit_zero_and_thousand() {
    let fx = setup_fixture();
    for i in 0..220 {
        fs::write(fx.ws_dir.path().join(format!("f_{i:03}.txt")), "").expect("write file");
    }

    let uri_zero = format!("/api/workspaces/{}/files?limit=0", fx.workspace_id);
    let (status_zero, body_zero) = get_json(fx.router.clone(), &uri_zero).await;
    assert_eq!(status_zero, StatusCode::OK);
    assert_eq!(body_zero.as_array().expect("array").len(), 1);

    let uri_high = format!("/api/workspaces/{}/files?limit=1000", fx.workspace_id);
    let (status_high, body_high) = get_json(fx.router, &uri_high).await;
    assert_eq!(status_high, StatusCode::OK);
    assert_eq!(body_high.as_array().expect("array").len(), 200);
}
