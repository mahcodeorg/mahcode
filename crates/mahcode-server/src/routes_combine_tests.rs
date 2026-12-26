//! HTTP integration tests for `/api/sessions/combine` routes and locking.

use std::sync::Arc;

use axum::body::Body;
use axum::http::{Method, Request, StatusCode};
use chrono::Utc;
use mahcode_core::{Session, SessionId, SessionStatus};
use tower::ServiceExt;
use uuid::Uuid;

use super::*;
use crate::{Database, ProjectRecord, TranscriptManager};

struct RouteFixture {
    state: AppState,
    base: std::path::PathBuf,
    project_a: ProjectRecord,
    project_b: ProjectRecord,
}

impl RouteFixture {
    fn new() -> Self {
        let base = std::env::current_dir()
            .expect("cwd")
            .join(".tmp")
            .join("combine-route-tests")
            .join(Uuid::new_v4().to_string());
        std::fs::create_dir_all(&base).expect("create dir");
        let db = Arc::new(Database::open(base.join("test.db")).expect("open db"));
        let project_a = ProjectRecord {
            id: format!("proj-a-{}", Uuid::new_v4()),
            path: base.join("a").to_string_lossy().to_string(),
            name: "a".into(),
            created_at: Utc::now(),
        };
        let project_b = ProjectRecord {
            id: format!("proj-b-{}", Uuid::new_v4()),
            path: base.join("b").to_string_lossy().to_string(),
            name: "b".into(),
            created_at: Utc::now(),
        };
        db.insert_project(&project_a).expect("insert a");
        db.insert_project(&project_b).expect("insert b");
        let event_bus = mahcode_core::EventBus::default();
        let processes = crate::process_registry::ProcessRegistry::new(
            Arc::clone(&db),
            event_bus.clone(),
            base.join("processes"),
        );
        let terminals = Arc::new(crate::terminals::TerminalRegistry::with_db(
            None,
            Arc::clone(&db),
        ));
        let state = AppState {
            db,
            transcript_mgr: Arc::new(TranscriptManager::new(base.join("transcripts"))),
            active_cancellations: Arc::default(),
            child_controls: Default::default(),
            todo_tools: Arc::default(),
            active_steers: Arc::default(),
            active_migrations: Arc::default(),
            permission_service: Arc::new(crate::PermissionCoordinator::new()),
            provider: None,
            models: Default::default(),
            discovered_models: Arc::default(),
            default_model: None, // Keep runner paused cleanly during route tests.
            max_provider_retries: 1,
            wirellm_url: None,
            wirellm_key: None,
            event_bus,
            relay: Default::default(),
            web_provider: Arc::new(crate::web_provider::WebProvider::disabled("test")),
            antigravity_quota: crate::antigravity_quota::AntigravityQuotaCache::new(),
            opencode_quota: crate::opencode_quota::OpenCodeQuotaCache::new(),
            processes,
            terminals,
        };
        Self {
            state,
            base,
            project_a,
            project_b,
        }
    }

    fn add_session(&self, project_id: &str, status: SessionStatus) -> SessionId {
        let mut s = Session::new("coder", project_id, None);
        s.status = status;
        s.title = Some("Work".into());
        self.state.db.insert_session(&s).expect("insert session");
        s.id
    }
}

impl Drop for RouteFixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.base);
    }
}

#[tokio::test]
async fn create_list_lock_and_cancel_combine() {
    let fx = RouteFixture::new();
    let s1 = fx.add_session(&fx.project_a.id, SessionStatus::Idle);
    let s2 = fx.add_session(&fx.project_a.id, SessionStatus::Idle);
    let app = crate::routes::build_unprotected_router(fx.state.clone(), false);
    // A job needs a utility model; this one is not configured, so the runner pauses.
    fx.state
        .db
        .set_preference(crate::dispatch_handoff::HANDOFF_MODEL_PREF_KEY, "test/utility")
        .expect("set utility model");

    let create_req = Request::builder()
        .method(Method::POST)
        .uri("/api/sessions/combine")
        .header("content-type", "application/json")
        .body(Body::from(
            serde_json::json!({
                "session_ids": [s1.to_string(), s2.to_string()],
                "title": "Merged"
            })
            .to_string(),
        ))
        .unwrap();
    let resp = app.clone().oneshot(create_req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::CREATED);
    let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX).await.unwrap();
    let created: CombineJobView = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(created.total, 2);
    assert_eq!(created.title.as_deref(), Some("Merged"));
    assert!(active_combine(&s1).is_some());
    assert!(active_combine(&s2).is_some());

    // Sending a message to a locked session returns 409 Conflict.
    let send_req = Request::builder()
        .method(Method::POST)
        .uri(format!("/api/v1/sessions/{s1}/messages"))
        .header("content-type", "application/json")
        .body(Body::from(serde_json::json!({ "content": "hi" }).to_string()))
        .unwrap();
    let send_resp = app.clone().oneshot(send_req).await.unwrap();
    assert_eq!(send_resp.status(), StatusCode::CONFLICT);

    // GET lists the active job.
    let list_req = Request::builder()
        .method(Method::GET)
        .uri("/api/sessions/combine")
        .body(Body::empty())
        .unwrap();
    let list_resp = app.clone().oneshot(list_req).await.unwrap();
    assert_eq!(list_resp.status(), StatusCode::OK);
    let list_bytes = axum::body::to_bytes(list_resp.into_body(), usize::MAX).await.unwrap();
    let jobs: Vec<CombineJobView> = serde_json::from_slice(&list_bytes).unwrap();
    assert!(jobs.iter().any(|j| j.job_id == created.job_id));

    // Cancel removes the job and unlocks source sessions.
    let cancel_req = Request::builder()
        .method(Method::POST)
        .uri(format!("/api/sessions/combine/{}/cancel", created.job_id))
        .body(Body::empty())
        .unwrap();
    let cancel_resp = app.oneshot(cancel_req).await.unwrap();
    assert_eq!(cancel_resp.status(), StatusCode::OK);
    assert!(active_combine(&s1).is_none());
    assert!(active_combine(&s2).is_none());
    assert!(fx.state.db.get_session(&s1).unwrap().is_some());
    assert!(fx.state.db.get_session(&s2).unwrap().is_some());
}

#[tokio::test]
async fn validation_rejects_fewer_than_two_and_cross_project_and_running() {
    let fx = RouteFixture::new();
    let s_a = fx.add_session(&fx.project_a.id, SessionStatus::Idle);
    let s_b = fx.add_session(&fx.project_b.id, SessionStatus::Idle);
    let s_run = fx.add_session(&fx.project_a.id, SessionStatus::Running);
    let app = crate::routes::build_unprotected_router(fx.state.clone(), false);

    for (ids, expected) in [
        (vec![s_a.to_string()], StatusCode::BAD_REQUEST),
        (vec![s_a.to_string(), s_a.to_string()], StatusCode::BAD_REQUEST),
        (vec![s_a.to_string(), s_b.to_string()], StatusCode::BAD_REQUEST),
        (vec![s_a.to_string(), s_run.to_string()], StatusCode::CONFLICT),
    ] {
        let req = Request::builder()
            .method(Method::POST)
            .uri("/api/sessions/combine")
            .header("content-type", "application/json")
            .body(Body::from(
                serde_json::json!({ "session_ids": ids }).to_string(),
            ))
            .unwrap();
        let resp = app.clone().oneshot(req).await.unwrap();
        assert_eq!(resp.status(), expected);
    }
}
