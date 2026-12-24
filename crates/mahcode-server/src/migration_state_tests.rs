use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, RwLock};

use axum::body::Body;
use axum::http::{Request, StatusCode};
use mahcode_agent::ChildControlRegistry;
use mahcode_core::{EventBus, Session, SessionId, SessionStatus, SystemEvent};
use serde_json::Value;
use tempfile::TempDir;
use tower::ServiceExt;

use crate::antigravity_quota::AntigravityQuotaCache;
use crate::migration_state::{ActiveMigration, MigrationGuard, active_migration};
use crate::opencode_quota::OpenCodeQuotaCache;
use crate::permissions::PermissionCoordinator;
use crate::process_registry::ProcessRegistry;
use crate::routes::{AppState, build_unprotected_router};
use crate::routes_session_api::status_snapshot;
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
        child_controls: ChildControlRegistry::new(),
        todo_tools: Arc::new(RwLock::new(HashMap::new())),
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

fn sample_migration() -> ActiveMigration {
    ActiveMigration {
        from: "Codex".to_string(),
        from_key: "codex".to_string(),
        to: "Claude Code".to_string(),
        to_key: "claude_code".to_string(),
        model: Some("Opus (claude-code/opus)".to_string()),
        strategy: "summarize".to_string(),
        summary_model: Some("Gemini 4 Hydrogen (Medium)".to_string()),
        headline: "Summarizing with Gemini 4 Hydrogen (Medium) and migrating to Claude Code from Codex".to_string(),
    }
}

#[test]
fn guard_start_and_finish_emit_events_and_clear_state() {
    let (_dir, state) = test_state();
    let session_id = SessionId::new();
    let mut rx = state.event_bus.subscribe();

    let guard = MigrationGuard::start(state.clone(), session_id, sample_migration());
    assert_eq!(active_migration(&state, &session_id), Some(sample_migration()));

    let started = rx.try_recv().expect("started event published");
    assert!(matches!(
        started,
        SystemEvent::SessionMigrationStarted {
            session_id: sid,
            ref from,
            ref to,
            ref strategy,
            ..
        } if sid == session_id && from == "Codex" && to == "Claude Code" && strategy == "summarize"
    ));

    guard.finish(15, 2, "bridged");
    assert_eq!(active_migration(&state, &session_id), None);

    let finished = rx.try_recv().expect("finished event published");
    assert!(matches!(
        finished,
        SystemEvent::SessionMigrationFinished {
            session_id: sid,
            carried: 15,
            omitted: 2,
            ref method,
            ..
        } if sid == session_id && method == "bridged"
    ));
}

#[test]
fn guard_drop_without_finish_publishes_finished_and_clears_state() {
    let (_dir, state) = test_state();
    let session_id = SessionId::new();
    let mut rx = state.event_bus.subscribe();

    {
        let _guard = MigrationGuard::start(state.clone(), session_id, sample_migration());
        assert!(active_migration(&state, &session_id).is_some());
        let _ = rx.try_recv().expect("started event");
    }

    assert_eq!(active_migration(&state, &session_id), None);
    let finished = rx.try_recv().expect("finished event published on drop");
    assert!(matches!(
        finished,
        SystemEvent::SessionMigrationFinished {
            session_id: sid,
            carried: 0,
            omitted: 0,
            ref method,
            ..
        } if sid == session_id && method == "direct"
    ));
}

#[tokio::test]
async fn get_session_and_status_snapshot_expose_active_migration() {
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
    let mut session = Session::new("codex", "p1", None);
    session.status = SessionStatus::Running;
    let session_id = session.id;
    state.db.insert_session(&session).expect("session");

    let app = build_unprotected_router(state.clone(), false);

    // Before migration: `migration` is null on both endpoints.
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
    assert!(json["migration"].is_null());
    assert!(status_snapshot(&state, session_id).unwrap().migration.is_none());

    // Mid-migration: both endpoints include the active migration.
    let guard = MigrationGuard::start(state.clone(), session_id, sample_migration());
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
    assert_eq!(json["migration"]["from"], "Codex");
    assert_eq!(json["migration"]["to"], "Claude Code");
    assert_eq!(
        json["migration"]["headline"],
        "Summarizing with Gemini 4 Hydrogen (Medium) and migrating to Claude Code from Codex"
    );
    assert_eq!(
        status_snapshot(&state, session_id).unwrap().migration,
        Some(sample_migration())
    );

    guard.finish(10, 0, "direct");
    assert!(status_snapshot(&state, session_id).unwrap().migration.is_none());
}

#[test]
fn session_with_migration_and_list_entry_report_active_compaction() {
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
    let session = Session::new("native", "p1", None);
    let session_id = session.id;
    state.db.insert_session(&session).expect("session");
    let record = state.db.get_session(&session_id).unwrap().unwrap();

    // Idle session: not compacting.
    let detail = crate::migration_state::SessionWithMigration::for_session(&state, record.clone());
    let entry = crate::migration_state::SessionListEntry::for_session(
        &state,
        record.clone(),
        crate::SessionMessageStats::default(),
    );
    assert!(!detail.compacting);
    assert_eq!(entry.activity, None);

    // Active compaction guard: both endpoints report compacting.
    {
        let _guard =
            crate::bot_compactor::CompactionRunGuard::start(
                &state,
                session_id,
                SessionStatus::Idle,
                mahcode_agent::utility_queue::Urgency::waiting(),
            );
        let detail =
            crate::migration_state::SessionWithMigration::for_session(&state, record.clone());
        let entry = crate::migration_state::SessionListEntry::for_session(
            &state,
            record.clone(),
            crate::SessionMessageStats::default(),
        );
        assert!(detail.compacting);
        assert_eq!(entry.activity, Some("compacting"));
        // A client opening now learns the elapsed time and what has been written.
        mahcode_agent::summary_request::publish_summary_progress(
            &state.event_bus,
            session_id,
            "two words",
            false,
        );
        let json = serde_json::to_value(
            crate::migration_state::SessionWithMigration::for_session(&state, record.clone()),
        )
        .expect("json");
        assert!(json["summary_progress"]["compaction_ms"].is_u64());
        assert_eq!(json["summary_progress"]["words"], 2);
        assert_eq!(json["summary_progress"]["writing"], true);
    }
    // A run dropped without finishing (failure, cancel) leaves nothing behind.
    assert_eq!(state.event_bus.summary_progress(&session_id), None);

    // After guard drops: cleared again.
    let detail = crate::migration_state::SessionWithMigration::for_session(&state, record.clone());
    let entry = crate::migration_state::SessionListEntry::for_session(
        &state,
        record,
        crate::SessionMessageStats::default(),
    );
    assert!(!detail.compacting);
    assert_eq!(entry.activity, None);
}
