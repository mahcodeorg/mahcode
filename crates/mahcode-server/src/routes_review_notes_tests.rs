//! Tests for [`crate::routes_review_notes`].

use std::path::Path;
use std::sync::Arc;

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{Method, Request, StatusCode};
use axum::response::IntoResponse;
use mahcode_core::EventBus;
use serde_json::{Value, json};
use tempfile::TempDir;
use tower::ServiceExt;

use crate::db_workspaces::{NewWorkspace, WorkspaceKind, WorkspaceSetupState};
use crate::routes::{AppState, build_router};
use crate::routes_review_notes::{
    NewSessionSpec, SendReviewNotesRequest, send_workspace_notes_with,
};
use crate::terminals::TerminalRegistry;
use crate::{Database, ProjectRecord, TranscriptManager};

struct Fixture {
    router: Router,
    state: AppState,
    workspace_id: String,
    _dir: TempDir,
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

fn fixture() -> Fixture {
    let dir = TempDir::new().expect("temp dir");
    let state = build_test_state(dir.path());
    let project = ProjectRecord {
        id: "proj-notes".to_string(),
        path: dir.path().to_str().unwrap().to_string(),
        name: "demo".to_string(),
        created_at: chrono::Utc::now(),
    };
    state.db.insert_project(&project).expect("project created");
    let ws = state
        .db
        .insert_workspace(&NewWorkspace {
            project_id: &project.id,
            path: dir.path().to_str().unwrap(),
            kind: WorkspaceKind::Primary,
            name: "demo",
            display_name: None,
            base_ref: Some("main"),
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
        .expect("request executes");
    let status = response.status();
    let bytes = to_bytes(response.into_body(), usize::MAX)
        .await
        .expect("read body");
    let json: Value = serde_json::from_slice(&bytes).expect("valid json response");
    (status, json)
}

#[tokio::test]
async fn crud_notes_and_validation_errors() {
    let fx = fixture();

    // Validation: invalid path
    let (st, body) = send_json(
        &fx.router,
        Method::POST,
        &format!("/api/workspaces/{}/notes", fx.workspace_id),
        Some(json!({
            "path": "../secret.ts",
            "line": 10,
            "scope": "unstaged",
            "body": "bad path"
        })),
    )
    .await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["error"], "invalid_path");

    // Validation: start_line > line
    let (st, body) = send_json(
        &fx.router,
        Method::POST,
        &format!("/api/workspaces/{}/notes", fx.workspace_id),
        Some(json!({
            "path": "src/a.ts",
            "start_line": 20,
            "line": 10,
            "scope": "unstaged",
            "body": "bad range"
        })),
    )
    .await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["error"], "invalid_note");

    // Create note
    let (st, created) = send_json(
        &fx.router,
        Method::POST,
        &format!("/api/workspaces/{}/notes", fx.workspace_id),
        Some(json!({
            "path": "src/checkout/tax.ts",
            "start_line": 40,
            "line": 44,
            "scope": "unstaged",
            "body": "VAT must be applied after the promo discount."
        })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let note_id = created["id"].as_str().unwrap().to_string();
    assert!(created["sent_at"].is_null());

    // List notes
    let (st, list) = send_json(
        &fx.router,
        Method::GET,
        &format!("/api/workspaces/{}/notes", fx.workspace_id),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(list.as_array().unwrap().len(), 1);

    // Patch note
    let (st, updated) = send_json(
        &fx.router,
        Method::PATCH,
        &format!("/api/notes/{note_id}"),
        Some(json!({ "body": "Updated note", "start_line": null, "line": 45 })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(updated["body"], "Updated note");
    assert!(updated["start_line"].is_null());
    assert_eq!(updated["line"], 45);

    // Delete note
    let (st, _) = send_json(&fx.router, Method::DELETE, &format!("/api/notes/{note_id}"), None).await;
    assert_eq!(st, StatusCode::OK);

    // Missing note -> 404 note_not_found
    let (st, body) = send_json(
        &fx.router,
        Method::DELETE,
        &format!("/api/notes/{note_id}"),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::NOT_FOUND);
    assert_eq!(body["error"], "note_not_found");

    // Unknown workspace -> 404 workspace_not_found
    let (st, body) = send_json(
        &fx.router,
        Method::GET,
        "/api/workspaces/missing/notes",
        None,
    )
    .await;
    assert_eq!(st, StatusCode::NOT_FOUND);
    assert_eq!(body["error"], "workspace_not_found");
}

#[tokio::test]
async fn send_notes_formats_message_stamps_sent_at_and_patch_clears_it() {
    let fx = fixture();

    let (_, n1) = send_json(
        &fx.router,
        Method::POST,
        &format!("/api/workspaces/{}/notes", fx.workspace_id),
        Some(json!({
            "path": "src/checkout/tax.ts",
            "start_line": 40,
            "line": 44,
            "scope": "unstaged",
            "body": "VAT must be applied after the promo discount."
        })),
    )
    .await;
    let n1_id = n1["id"].as_str().unwrap().to_string();

    let (_, _n2) = send_json(
        &fx.router,
        Method::POST,
        &format!("/api/workspaces/{}/notes", fx.workspace_id),
        Some(json!({
            "path": "src/a.ts",
            "line": 12,
            "scope": "staged",
            "body": "Single line"
        })),
    )
    .await;

    // Missing session_id and new_session -> 422 session_required
    let (st, body) = send_json(
        &fx.router,
        Method::POST,
        &format!("/api/workspaces/{}/notes/send", fx.workspace_id),
        Some(json!({})),
    )
    .await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["error"], "session_required");

    // Send with new_session
    let (resp, formatted) = send_workspace_notes_with(
        &fx.state,
        &fx.workspace_id,
        SendReviewNotesRequest {
            session_id: None,
            new_session: Some(NewSessionSpec { model: None }),
            note_ids: None,
        },
        false,
    )
    .await
    .map_err(|e| e.into_response().status())
    .expect("send succeeds");

    assert_eq!(resp.sent_count, 2);
    assert!(!resp.session_id.is_empty());
    assert_eq!(
        formatted,
        "Review notes on the current changes:\n\n\
         File: src/checkout/tax.ts\n\
         Lines: 40-44\n\
         Note: \"VAT must be applied after the promo discount.\"\n\n\
         File: src/a.ts\n\
         Line: 12\n\
         Note: \"Single line\""
    );

    // Verify sent_at is stamped
    let (_, list) = send_json(
        &fx.router,
        Method::GET,
        &format!("/api/workspaces/{}/notes", fx.workspace_id),
        None,
    )
    .await;
    assert!(list[0]["sent_at"].is_string());
    assert!(list[1]["sent_at"].is_string());

    // Editing n1 clears sent_at
    let (st, patched) = send_json(
        &fx.router,
        Method::PATCH,
        &format!("/api/notes/{n1_id}"),
        Some(json!({ "body": "Edited after send" })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert!(patched["sent_at"].is_null());
}

#[tokio::test]
async fn send_notes_binds_new_session_to_non_primary_workspace_and_checks_empty_first() {
    let fx = fixture();
    let wt_dir = TempDir::new().expect("wt dir");
    let non_primary = fx
        .state
        .db
        .insert_workspace(&NewWorkspace {
            project_id: "proj-notes",
            path: wt_dir.path().to_str().unwrap(),
            kind: WorkspaceKind::Managed,
            name: "wt-notes",
            display_name: None,
            base_ref: Some("main"),
            parent_workspace_id: None,
            created_by_session_id: None,
            note: "",
            setup_state: WorkspaceSetupState::None,
            sort_order: None,
        })
        .expect("non-primary workspace");

    // No notes yet -> 422 no_notes and no session created.
    let before_count: i64 = fx
        .state
        .db
        .lock()
        .query_row("SELECT COUNT(*) FROM sessions", [], |r| r.get(0))
        .unwrap();
    let err = send_workspace_notes_with(
        &fx.state,
        &non_primary.id,
        SendReviewNotesRequest {
            session_id: None,
            new_session: Some(NewSessionSpec { model: None }),
            note_ids: None,
        },
        false,
    )
    .await
    .unwrap_err()
    .into_response();
    assert_eq!(err.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let body = axum::body::to_bytes(err.into_body(), usize::MAX)
        .await
        .unwrap();
    let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(json["error"], "no_notes");
    let after_count: i64 = fx
        .state
        .db
        .lock()
        .query_row("SELECT COUNT(*) FROM sessions", [], |r| r.get(0))
        .unwrap();
    assert_eq!(after_count, before_count);

    // Add a note on the non-primary workspace and send with new_session.
    let (_, _) = send_json(
        &fx.router,
        Method::POST,
        &format!("/api/workspaces/{}/notes", non_primary.id),
        Some(json!({
            "path": "src/lib.rs",
            "line": 10,
            "scope": "unstaged",
            "body": "Check this"
        })),
    )
    .await;

    let (resp, _) = send_workspace_notes_with(
        &fx.state,
        &non_primary.id,
        SendReviewNotesRequest {
            session_id: None,
            new_session: Some(NewSessionSpec { model: None }),
            note_ids: None,
        },
        false,
    )
    .await
    .expect("send succeeds");

    let sid: mahcode_core::SessionId = resp.session_id.parse().expect("valid session id");
    let sess = fx
        .state
        .db
        .get_session(&sid)
        .expect("db ok")
        .expect("session exists");
    assert_eq!(sess.workspace_id.as_deref(), Some(non_primary.id.as_str()));
    assert_eq!(
        sess.working_dir.as_deref(),
        Some(non_primary.path.as_str())
    );
}
