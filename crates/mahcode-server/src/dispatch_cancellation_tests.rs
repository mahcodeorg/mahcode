//! Cancellation tests for server turn dispatch.

use std::sync::Arc;
use std::time::Duration;

use chrono::Utc;
use mahcode_core::{EventBus, Session, SessionStatus, SystemEvent};
use tempfile::TempDir;
use uuid::Uuid;

use crate::db::{Database, ProjectRecord};
use crate::dispatch::dispatch_turn;
use crate::{AppState, TranscriptManager};

#[tokio::test]
async fn cancelled_turn_sets_status_to_idle_and_publishes_idle_status() {
    let temp_dir = TempDir::new().expect("temp dir creates");
    let db = Arc::new(Database::open_in_memory().expect("database opens"));

    let project = ProjectRecord {
        id: Uuid::new_v4().to_string(),
        path: temp_dir.path().to_str().expect("path is utf-8").to_string(),
        name: "test-project".to_string(),
        created_at: Utc::now(),
    };
    db.insert_project(&project).expect("project inserts");

    let session = Session::new("test-agent", &project.id, None);
    let session_id = session.id;
    db.insert_session(&session).expect("session inserts");

    let bus = EventBus::default();
    let state = AppState {
        db: Arc::clone(&db),
        transcript_mgr: Arc::new(TranscriptManager::new(temp_dir.path())),
        active_cancellations: Arc::default(),
        child_controls: Default::default(),
        todo_tools: Arc::default(),
        active_steers: Arc::default(),
        active_migrations: Default::default(),
        permission_service: Arc::new(crate::PermissionCoordinator::new()),
        provider: None,
        wirellm_url: None,
        wirellm_key: None,
        models: [(
            "wirellm/main".to_string(),
            crate::routes::ConfiguredModel {
                name: Some("Main".to_string()),
                context_window_tokens: None,
                vision: None,
            },
        )]
        .into_iter()
        .collect(),
        discovered_models: Arc::default(),
        default_model: Some("wirellm/main".to_string()),
        max_provider_retries: 1,
        event_bus: bus.clone(),
        relay: Default::default(),
        web_provider: Arc::new(crate::web_provider::WebProvider::unavailable_for_tests()),
        antigravity_quota: crate::antigravity_quota::AntigravityQuotaCache::new(),
        opencode_quota: crate::opencode_quota::OpenCodeQuotaCache::new(),
        processes: crate::process_registry::ProcessRegistry::in_memory_for_tests(),
        terminals: std::sync::Arc::new(crate::terminals::TerminalRegistry::in_memory_for_tests()),
    };

    let mut event_rx = bus.subscribe();
    let state_clone = state.clone();

    // Spawn a watcher that cancels as soon as the session starts running
    tokio::spawn(async move {
        for _ in 0..100 {
            tokio::time::sleep(Duration::from_millis(5)).await;
            let active = state_clone
                .active_cancellations
                .read()
                .unwrap()
                .get(&session_id)
                .cloned();
            if let Some(token) = active {
                token.cancel();
                break;
            }
        }
    });

    dispatch_turn(state.clone(), session_id, "test prompt".to_string(), None).await;

    // Verify database status is Idle, not Faulted
    let record = db.get_session(&session_id).unwrap().unwrap();
    assert_eq!(
        record.status,
        SessionStatus::Idle,
        "cancelled session status must be Idle"
    );

    // Verify events include SessionStatusChanged { status: Idle }
    let mut saw_terminal_idle = false;
    let mut saw_faulted = false;
    while let Ok(event) = event_rx.try_recv() {
        if let SystemEvent::SessionStatusChanged { session_id: id, status } = event {
            if id == session_id {
                if status == SessionStatus::Idle {
                    saw_terminal_idle = true;
                } else if status == SessionStatus::Faulted {
                    saw_faulted = true;
                }
            }
        }
    }

    assert!(saw_terminal_idle, "must publish SessionStatusChanged with Idle");
    assert!(!saw_faulted, "must not publish SessionStatusChanged with Faulted");
}
