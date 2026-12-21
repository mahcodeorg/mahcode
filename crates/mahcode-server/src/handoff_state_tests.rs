use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, RwLock};

use axum::body::Body;
use axum::http::{Request, StatusCode};
use mahcode_core::{EventBus, Session, SessionId, SystemEvent};
use serde_json::Value;
use tempfile::TempDir;
use tower::ServiceExt;

use crate::antigravity_quota::AntigravityQuotaCache;
use crate::handoff_state::{ActiveHandoff, HandoffGuard, active_handoff};
use crate::opencode_quota::OpenCodeQuotaCache;
use crate::permissions::PermissionCoordinator;
use crate::process_registry::ProcessRegistry;
use crate::routes::{AppState, build_unprotected_router};
use crate::terminals::TerminalRegistry;
use crate::web_provider::WebProvider;
use crate::{Database, ProjectRecord, TranscriptManager};

fn test_state() -> (TempDir, AppState) {
    let dir = TempDir::new().expect("temp dir");
    let db = Arc::new(Database::open(dir.path().join("test.db")).expect("db"));
    let transcript_mgr = Arc::new(TranscriptManager::new(dir.path().join("transcripts")));
    let state = AppState {
        db,
        transcript_mgr,
        active_cancellations: Arc::new(RwLock::new(HashMap::new())),
        child_controls: Default::default(),
        todo_tools: Arc::default(),
        active_steers: Arc::default(),
        active_migrations: Arc::default(),
        permission_service: Arc::new(PermissionCoordinator::new()),
        provider: None,
        wirellm_url: None,
        wirellm_key: None,
        models: BTreeMap::new(),
        discovered_models: Arc::new(RwLock::new(BTreeMap::new())),
        default_model: None,
        max_provider_retries: 0,
        event_bus: EventBus::default(),
        web_provider: Arc::new(WebProvider::unavailable_for_tests()),
        relay: Default::default(),
        antigravity_quota: AntigravityQuotaCache::new(),
        opencode_quota: OpenCodeQuotaCache::new(),
        processes: ProcessRegistry::in_memory_for_tests(),
        terminals: Arc::new(TerminalRegistry::in_memory_for_tests()),
    };
    (dir, state)
}

fn sample_handoff() -> ActiveHandoff {
    ActiveHandoff {
        model: "glm-5.3-flash".to_string(),
        override_current: false,
    }
}

#[test]
fn guard_start_and_finish_emit_events_and_clear_state() {
    let (_dir, state) = test_state();
    let session_id = SessionId::new();
    let mut rx = state.event_bus.subscribe();

    let guard = HandoffGuard::start(state.clone(), session_id, sample_handoff());
    assert_eq!(active_handoff(&session_id), Some(sample_handoff()));

    let started = rx.try_recv().expect("started event published");
    assert!(matches!(
        started,
        SystemEvent::SessionHandoffStarted {
            session_id: sid,
            ref model,
            override_current: false,
        } if sid == session_id && model == "glm-5.3-flash"
    ));

    let new_session_id = SessionId::new();
    guard.finish(Some(new_session_id));
    assert_eq!(active_handoff(&session_id), None);

    let finished = rx.try_recv().expect("finished event published");
    assert!(matches!(
        finished,
        SystemEvent::SessionHandoffFinished {
            session_id: sid,
            new_session_id: Some(new_id),
            error: None,
        } if sid == session_id && new_id == new_session_id
    ));
}

#[test]
fn guard_drop_without_finish_publishes_finished_and_clears_state() {
    let (_dir, state) = test_state();
    let session_id = SessionId::new();
    let mut rx = state.event_bus.subscribe();

    {
        let _guard = HandoffGuard::start(state.clone(), session_id, sample_handoff());
        assert!(active_handoff(&session_id).is_some());
        let _ = rx.try_recv().expect("started event");
    }

    assert_eq!(active_handoff(&session_id), None);
    let finished = rx.try_recv().expect("finished event published on drop");
    assert!(matches!(
        finished,
        SystemEvent::SessionHandoffFinished {
            session_id: sid,
            new_session_id: None,
            error: None,
        } if sid == session_id
    ));
}

#[test]
fn guard_fail_publishes_the_error() {
    let (_dir, state) = test_state();
    let session_id = SessionId::new();
    let mut rx = state.event_bus.subscribe();

    let guard = HandoffGuard::start(state.clone(), session_id, sample_handoff());
    let _ = rx.try_recv().expect("started event");
    guard.fail("provider exploded".to_string());

    assert_eq!(active_handoff(&session_id), None);
    let finished = rx.try_recv().expect("finished event published");
    assert!(matches!(
        finished,
        SystemEvent::SessionHandoffFinished {
            session_id: sid,
            error: Some(ref message),
            ..
        } if sid == session_id && message == "provider exploded"
    ));
}

#[tokio::test]
async fn get_session_exposes_the_active_handoff() {
    let (dir, state) = test_state();
    state
        .db
        .insert_project(&ProjectRecord {
            id: "p1".to_string(),
            path: dir.path().to_string_lossy().to_string(),
            name: "proj".to_string(),
            created_at: chrono::Utc::now(),
        })
        .expect("project");
    let session = Session::new("claude-code", "p1", None);
    let session_id = session.id;
    state.db.insert_session(&session).expect("session");

    let app = build_unprotected_router(state.clone(), false);

    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/api/sessions/{session_id}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let body = axum::body::to_bytes(res.into_body(), usize::MAX).await.unwrap();
    let json: Value = serde_json::from_slice(&body).unwrap();
    assert!(json["handoff"].is_null());

    let _guard = HandoffGuard::start(state.clone(), session_id, sample_handoff());
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/api/sessions/{session_id}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let body = axum::body::to_bytes(res.into_body(), usize::MAX).await.unwrap();
    let json: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(json["handoff"]["model"], "glm-5.3-flash");
    assert_eq!(json["handoff"]["override_current"], false);
}

async fn list_json(app: &axum::Router) -> Vec<Value> {
    let res = app
        .clone()
        .oneshot(Request::builder().uri("/api/sessions").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let body = axum::body::to_bytes(res.into_body(), usize::MAX).await.unwrap();
    serde_json::from_slice(&body).unwrap()
}

#[tokio::test]
async fn session_list_carries_the_handoff_activity() {
    let (dir, state) = test_state();
    state
        .db
        .insert_project(&ProjectRecord {
            id: "p1".to_string(),
            path: dir.path().to_string_lossy().to_string(),
            name: "proj".to_string(),
            created_at: chrono::Utc::now(),
        })
        .expect("project");
    let session = Session::new("claude-code", "p1", None);
    let session_id = session.id;
    state.db.insert_session(&session).expect("session");
    let app = build_unprotected_router(state.clone(), false);

    let list = list_json(&app).await;
    assert_eq!(list.len(), 1);
    assert!(list[0].get("activity").is_none());

    let _guard = HandoffGuard::start(state.clone(), session_id, sample_handoff());
    let list = list_json(&app).await;
    assert_eq!(list[0]["activity"], "handoff");
    assert_eq!(list[0]["id"], session_id.to_string());
}
