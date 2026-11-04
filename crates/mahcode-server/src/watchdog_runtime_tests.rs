use std::sync::{Arc, atomic::{AtomicUsize, Ordering}};

use async_trait::async_trait;
use chrono::Utc;
use futures_util::stream;
use mahcode_agent::{WatchdogMode, WatchdogSettings};
use crate::db::{Database, PendingSubagentResult, ProjectRecord};
use mahcode_core::{Session, SessionStatus};
use mahcode_provider::{BoxStreamChunk, CompletionRequest, LlmProvider, ProviderError, StreamChunk};
use tempfile::TempDir;

use super::{aggregate_tree_quiescent, claim_stop_handoff, current_session_model_id, evaluate_once, react_to_stop, EvaluationJob};
use crate::routes::AppState;
use crate::TranscriptManager;

struct CountingProvider(AtomicUsize);

#[async_trait]
impl LlmProvider for CountingProvider {
    fn provider_name(&self) -> &'static str { "watchdog-periodic-test" }

    async fn stream(&self, _: &CompletionRequest) -> Result<BoxStreamChunk, ProviderError> {
        self.0.fetch_add(1, Ordering::SeqCst);
        Ok(Box::pin(stream::iter([Ok(StreamChunk::Done(None))])))
    }
}

fn app_state(db: Database, directory: &TempDir, provider: Arc<dyn LlmProvider>) -> AppState {
    AppState {
        db: Arc::new(db),
        transcript_mgr: Arc::new(TranscriptManager::new(directory.path().join("transcripts"))),
        active_cancellations: Arc::default(),
        child_controls: Default::default(),
        todo_tools: Arc::default(),
        active_steers: Arc::default(),
        permission_service: Arc::new(crate::PermissionCoordinator::new()),
        provider: Some(provider),
        wirellm_url: None,
        wirellm_key: None,
        models: Default::default(),
        discovered_models: Arc::default(),
        default_model: Some("test/test-model".into()),
        max_provider_retries: 0,
        event_bus: Default::default(),
        web_provider: Arc::new(crate::web_provider::WebProvider::unavailable_for_tests()),
    }
}

fn insert_project(db: &Database) {
    db.insert_project(&ProjectRecord {
        id: "watchdog-runtime-project".into(),
        path: "/tmp/watchdog-runtime-project".into(),
        name: "watchdog-runtime".into(),
        created_at: chrono::Utc::now(),
    })
    .unwrap();
}

#[tokio::test]
async fn stop_handoff_is_claimed_before_root_turn_lock_release() {
    let db = Database::open_in_memory().unwrap();
    insert_project(&db);
    let root = Session::new("Code", "watchdog-runtime-project", None);
    let root_id = root.id;
    db.insert_session(&root).unwrap();
    let directory = tempfile::tempdir().unwrap();
    std::fs::create_dir(directory.path().join(".mc")).unwrap();
    std::fs::write(directory.path().join(".mc/watchdog.md"), "watch for drift").unwrap();
    let lock = db.turn_lock(root_id);
    let guard = lock.lock().await;

    assert!(claim_stop_handoff(&db, directory.path(), &root_id));
    assert!(db.watchdog_processing(&root_id).unwrap());
    assert!(lock.try_lock().is_err(), "the turn lock remains held across the claim");
    assert!(db.watchdog_stop_reserved(&root_id).unwrap());
    assert!(db.begin_watchdog_processing(&root_id).unwrap());
    assert!(!db.promote_watchdog_stop_reservation(&root_id).unwrap());
    db.finish_watchdog_processing(&root_id).unwrap();
    assert!(db.promote_watchdog_stop_reservation(&root_id).unwrap());

    drop(guard);
    assert!(db.watchdog_processing(&root_id).unwrap());
    db.finish_watchdog_processing(&root_id).unwrap();
    assert!(!db.watchdog_processing(&root_id).unwrap());
}

#[tokio::test]
async fn periodic_tick_evaluates_while_stop_reservation_is_pending() {
    let directory = tempfile::tempdir().unwrap();
    let project_root = directory.path().join("project");
    std::fs::create_dir_all(project_root.join(".mc")).unwrap();
    std::fs::write(project_root.join(".mc/watchdog.md"), "---\nfrequency: 600\n---\nperiodically review drift").unwrap();
    let db = Database::open_in_memory().unwrap();
    db.insert_project(&ProjectRecord {
        id: "periodic-reservation-project".into(),
        path: project_root.to_string_lossy().into_owned(),
        name: "periodic reservation".into(),
        created_at: Utc::now(),
    }).unwrap();
    let session = Session::new("Code", "periodic-reservation-project", None);
    let session_id = session.id;
    db.insert_session(&session).unwrap();
    assert!(db.reserve_watchdog_stop(&session_id).unwrap());
    let provider = Arc::new(CountingProvider(AtomicUsize::new(0)));
    let state = app_state(db, &directory, provider.clone());
    let settings = WatchdogSettings::load(&project_root).unwrap().unwrap();

    evaluate_once(state.clone(), EvaluationJob {
        session_id,
        workspace_root: project_root.clone(),
        model_id: "test/test-model".into(),
        settings,
        mode: WatchdogMode::Watching,
        runner_cancellation: None,
        turn_finished: None,
        processing_claimed: false,
    }).await.unwrap();

    assert_eq!(provider.0.load(Ordering::SeqCst), 1);
    assert!(state.db.watchdog_stop_reserved(&session_id).unwrap());
}

#[tokio::test]
async fn stop_task_without_reservation_leaves_periodic_processing_alone() {
    let directory = tempfile::tempdir().unwrap();
    let db = Database::open_in_memory().unwrap();
    insert_project(&db);
    let root = Session::new("Code", "watchdog-runtime-project", None);
    let root_id = root.id;
    db.insert_session(&root).unwrap();
    assert!(db.begin_watchdog_processing(&root_id).unwrap());
    let state = app_state(db, &directory, Arc::new(CountingProvider(AtomicUsize::new(0))));

    react_to_stop(state.clone(), root_id, directory.path(), "test/test-model", false).await;

    assert!(state.db.watchdog_processing(&root_id).unwrap());
    assert!(!state.db.watchdog_stop_reserved(&root_id).unwrap());
}

#[test]
fn delayed_stop_handoff_uses_latest_selected_model() {
    let directory = tempfile::tempdir().unwrap();
    let db = Database::open_in_memory().unwrap();
    insert_project(&db);
    let root = Session::new("Code", "watchdog-runtime-project", None);
    let root_id = root.id;
    db.insert_session(&root).unwrap();
    let state = app_state(db, &directory, Arc::new(CountingProvider(AtomicUsize::new(0))));
    state.db.update_session_selected_model(&root_id, Some("provider/latest-model")).unwrap();

    assert_eq!(
        current_session_model_id(&state, root_id, "provider/old-model"),
        "provider/latest-model",
    );
}

#[test]
fn stop_handoff_without_reservation_does_not_consume_processing_marker() {
    let db = Database::open_in_memory().unwrap();
    insert_project(&db);
    let root = Session::new("Code", "watchdog-runtime-project", None);
    let root_id = root.id;
    db.insert_session(&root).unwrap();
    assert!(db.begin_watchdog_processing(&root_id).unwrap());
    assert!(!claim_stop_handoff(&db, std::path::Path::new("/missing"), &root_id));
    assert!(db.watchdog_processing(&root_id).unwrap());
    db.finish_watchdog_processing(&root_id).unwrap();
}

#[test]
fn stop_mode_requires_every_descendant_to_be_stopped() {
    let db = Database::open_in_memory().unwrap();
    insert_project(&db);
    let root = Session::new("Code", "watchdog-runtime-project", None);
    let child = Session::new("Worker", "watchdog-runtime-project", Some(root.id));
    let root_id = root.id;
    let child_id = child.id;
    db.insert_session(&root).unwrap();
    db.insert_session(&child).unwrap();
    db.update_session_status(&child_id, SessionStatus::Running).unwrap();
    assert!(!aggregate_tree_quiescent(&db, root_id).unwrap());
    db.update_session_status(&root_id, SessionStatus::Idle).unwrap();
    db.update_session_status(&child_id, SessionStatus::Idle).unwrap();
    assert_eq!(db.get_session(&child_id).unwrap().unwrap().status, SessionStatus::Idle);
    assert!(!db.has_pending_reaction_for_tree(&[root_id, child_id]).unwrap());
    assert!(aggregate_tree_quiescent(&db, root_id).unwrap());
}

#[test]
fn stop_mode_waits_for_pending_child_reactions() {
    let db = Database::open_in_memory().unwrap();
    insert_project(&db);
    let root = Session::new("Code", "watchdog-runtime-project", None);
    let child = Session::new("Worker", "watchdog-runtime-project", Some(root.id));
    let root_id = root.id;
    let child_id = child.id;
    db.insert_session(&root).unwrap();
    db.insert_session(&child).unwrap();
    db.store_pending_subagent_result(&PendingSubagentResult {
        parent_session_id: root_id,
        child_session_id: child_id,
        agent: "Worker".into(),
        success: true,
        summary: "done".into(),
    }).unwrap();
    assert!(!aggregate_tree_quiescent(&db, root_id).unwrap());
}
