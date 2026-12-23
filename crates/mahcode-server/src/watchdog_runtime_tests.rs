use std::sync::{Arc, atomic::{AtomicUsize, Ordering}};

use async_trait::async_trait;
use chrono::Utc;
use futures_util::stream;
use mahcode_agent::{WatchdogMode, WatchdogSettings};
use crate::db::{Database, PendingSubagentResult, ProjectRecord, SessionStopSource};
use mahcode_core::{Session, SessionStatus, SystemEvent};
use mahcode_provider::{BoxStreamChunk, CompletionRequest, LlmProvider, ProviderError, StreamChunk};
use tempfile::TempDir;

use super::{aggregate_tree_quiescent, apply_action, claim_stop_handoff, current_session_model_id, evaluate_once, finish_root_turn, react_to_stop, react_to_stop_with_updates, register_turn_updates, notify_config_changed, unregister_turn_updates, start_for_turn, project_config_generation, subscribe_turn_updates, WatchdogActionContext, EvaluationJob};
use crate::watchdog_tools::{QueuedWatchdogAction, WatchdogAction};
use crate::routes::AppState;
use crate::TranscriptManager;

struct CountingProvider(AtomicUsize);

#[async_trait]
impl LlmProvider for CountingProvider {
    fn provider_name(&self) -> &'static str { "watchdog-periodic-test" }

    async fn stream(&self, _: &CompletionRequest) -> Result<BoxStreamChunk, ProviderError> {
        self.0.fetch_add(1, Ordering::SeqCst);
        let reply = StreamChunk::Content("Nothing to do.".into());
        Ok(Box::pin(stream::iter([Ok(reply), Ok(StreamChunk::Done(None))])))
    }
}

struct StalledProvider(Arc<tokio::sync::Notify>);

#[async_trait]
impl LlmProvider for StalledProvider {
    fn provider_name(&self) -> &'static str { "watchdog-stalled-test" }

    async fn stream(&self, _: &CompletionRequest) -> Result<BoxStreamChunk, ProviderError> {
        self.0.notify_one();
        Ok(Box::pin(stream::pending()))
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
        active_migrations: Default::default(),
        permission_service: Arc::new(crate::PermissionCoordinator::new()),
        provider: Some(provider),
        wirellm_url: None,
        wirellm_key: None,
        models: Default::default(),
        discovered_models: Arc::default(),
        default_model: Some("test/test-model".into()),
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

fn insert_project(db: &Database) {
    db.insert_project(&ProjectRecord {
        id: "watchdog-runtime-project".into(),
        path: "/tmp/watchdog-runtime-project".into(),
        name: "watchdog-runtime".into(),
        created_at: chrono::Utc::now(),
    })
    .unwrap();
}

#[test]
fn disabled_watchdog_is_not_claimed_and_status_reports_disabled() {
    let directory = tempfile::tempdir().unwrap();
    let project_root = directory.path().join("disabled-watchdog");
    std::fs::create_dir_all(project_root.join(".mc")).unwrap();
    std::fs::write(
        project_root.join(".mc/watchdog.md"),
        "---\nenabled: false\nfrequency: 600\n---\nDo not run.\n",
    ).unwrap();
    let db = Database::open_in_memory().unwrap();
    db.insert_project(&ProjectRecord {
        id: "disabled-watchdog-project".into(),
        path: project_root.to_string_lossy().into_owned(),
        name: "disabled watchdog".into(),
        created_at: Utc::now(),
    }).unwrap();
    let session = Session::new("Code", "disabled-watchdog-project", None);
    let session_id = session.id;
    db.insert_session(&session).unwrap();

    assert!(!claim_stop_handoff(&db, &project_root, &session_id));
    assert!(!db.watchdog_processing(&session_id).unwrap());
    let state = app_state(db, &directory, Arc::new(CountingProvider(AtomicUsize::new(0))));
    assert!(matches!(
        super::watchdog_status_event(&state, session_id),
        SystemEvent::WatchdogStatus {
            enabled: false,
            available: false,
            frequency_seconds: None,
            running: false,
            ..
        }
    ));
}

#[test]
fn enabled_project_file_without_session_opt_in_is_not_active() {
    let directory = tempfile::tempdir().unwrap();
    let project_root = directory.path().join("opt-in-required");
    std::fs::create_dir_all(project_root.join(".mc")).unwrap();
    std::fs::write(
        project_root.join(".mc/watchdog.md"),
        "---\nenabled: true\nfrequency: 600\n---\nReview when a session opts in.\n",
    ).unwrap();
    let db = Database::open_in_memory().unwrap();
    db.insert_project(&ProjectRecord {
        id: "opt-in-required-project".into(),
        path: project_root.to_string_lossy().into_owned(),
        name: "opt in required".into(),
        created_at: Utc::now(),
    }).unwrap();
    let session = Session::new("Code", "opt-in-required-project", None);
    let session_id = session.id;
    db.insert_session(&session).unwrap();

    // Available to the project, but this session never opted in.
    assert!(!claim_stop_handoff(&db, &project_root, &session_id));
    assert!(!db.watchdog_stop_reserved(&session_id).unwrap());
    let state = app_state(db, &directory, Arc::new(CountingProvider(AtomicUsize::new(0))));
    assert!(matches!(
        super::watchdog_status_event(&state, session_id),
        SystemEvent::WatchdogStatus {
            enabled: false,
            available: true,
            frequency_seconds: Some(600),
            running: false,
            ..
        }
    ));

    // After opting in, the same file makes the session active.
    state.db.set_session_watchdog_enabled(&session_id, true).unwrap();
    assert!(claim_stop_handoff(&state.db, &project_root, &session_id));
    assert!(state.db.watchdog_stop_reserved(&session_id).unwrap());
    assert!(matches!(
        super::watchdog_status_event(&state, session_id),
        SystemEvent::WatchdogStatus {
            enabled: true,
            available: true,
            frequency_seconds: Some(600),
            ..
        }
    ));
}

#[tokio::test]
async fn enabling_during_a_disabled_root_turn_starts_periodic_watching() {
    let directory = tempfile::tempdir().unwrap();
    let project_root = directory.path().join("watch-toggle-runtime");
    std::fs::create_dir_all(project_root.join(".mc")).unwrap();
    std::fs::write(
        project_root.join(".mc/watchdog.md"),
        "---\nenabled: false\nfrequency: 1\n---\nWatch while enabled.\n",
    ).unwrap();
    let db = Database::open_in_memory().unwrap();
    db.insert_project(&ProjectRecord {
        id: "watch-toggle-project".into(),
        path: project_root.to_string_lossy().into_owned(),
        name: "watch toggle".into(),
        created_at: Utc::now(),
    }).unwrap();
    let session = Session::new("Code", "watch-toggle-project", None);
    let session_id = session.id;
    db.insert_session(&session).unwrap();
    db.set_session_watchdog_enabled(&session_id, true).unwrap();
    let provider = Arc::new(CountingProvider(AtomicUsize::new(0)));
    let state = app_state(db, &directory, provider.clone());
    let runner_cancel = mahcode_agent::CancellationToken::new();
    let turn_finished = mahcode_agent::CancellationToken::new();
    let updates = register_turn_updates(session_id, &project_root);
    let owner = updates.owner;
    start_for_turn(true, super::RootTurnWatchdog {
        state,
        session_id,
        workspace_root: project_root.clone(),
        model_id: "test/test-model".into(),
        runner_cancellation: runner_cancel,
        turn_finished: turn_finished.clone(),
        updates: Some(updates),
    });

    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    assert_eq!(provider.0.load(Ordering::SeqCst), 0);
    mahcode_agent::WatchdogSettings::set_enabled(&project_root, true).unwrap();
    tokio::time::timeout(std::time::Duration::from_secs(3), async {
        while provider.0.load(Ordering::SeqCst) == 0 {
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
    }).await.expect("the reconfigured watcher evaluates within its interval");
    turn_finished.cancel();
    unregister_turn_updates(session_id, owner);
}

#[tokio::test]
async fn config_change_reaches_every_active_session_in_the_project() {
    let directory = tempfile::tempdir().unwrap();
    let workspace = directory.path().join("shared-project");
    std::fs::create_dir_all(workspace.join(".mc")).unwrap();
    let first_id = mahcode_core::SessionId::new();
    let second_id = mahcode_core::SessionId::new();
    let first = register_turn_updates(first_id, &workspace);
    let second = register_turn_updates(second_id, &workspace);
    let mut first_updates = first.receiver;
    let mut second_updates = second.receiver;

    notify_config_changed(&workspace);
    tokio::time::timeout(std::time::Duration::from_millis(100), first_updates.changed())
        .await.expect("first active session receives the project update").unwrap();
    tokio::time::timeout(std::time::Duration::from_millis(100), second_updates.changed())
        .await.expect("second active session receives the project update").unwrap();

    unregister_turn_updates(first_id, first.owner);
    unregister_turn_updates(second_id, second.owner);
}

#[tokio::test]
async fn replaced_turn_channel_ends_old_stop_waiter_without_removing_new_owner() {
    let directory = tempfile::tempdir().unwrap();
    let project_root = directory.path().join("replaced-turn");
    std::fs::create_dir_all(project_root.join(".mc")).unwrap();
    std::fs::write(project_root.join(".mc/watchdog.md"), "---\nenabled: true\n---\nReview.\n").unwrap();
    let db = Database::open_in_memory().unwrap();
    db.insert_project(&ProjectRecord {
        id: "replaced-turn-project".into(),
        path: project_root.to_string_lossy().into_owned(),
        name: "replaced turn".into(),
        created_at: Utc::now(),
    }).unwrap();
    let session = Session::new("Code", "replaced-turn-project", None);
    let session_id = session.id;
    db.insert_session(&session).unwrap();
    db.set_session_watchdog_enabled(&session_id, true).unwrap();
    db.update_session_status(&session_id, SessionStatus::Idle).unwrap();
    assert!(db.reserve_watchdog_stop(&session_id).unwrap());
    let state = app_state(db, &directory, Arc::new(CountingProvider(AtomicUsize::new(0))));
    let lock = state.db.turn_lock(session_id);
    let guard = lock.lock().await;
    let old = register_turn_updates(session_id, &project_root);
    let old_owner = old.owner;
    let root_for_task = project_root.clone();
    let state_for_task = state.clone();
    let old_stop = tokio::spawn(async move {
        react_to_stop_with_updates(
            state_for_task, session_id, &root_for_task, "test/test-model", true, old.receiver,
        ).await;
    });
    tokio::task::yield_now().await;

    let new = register_turn_updates(session_id, &project_root);
    tokio::time::timeout(std::time::Duration::from_millis(200), old_stop)
        .await.expect("closed old channel cancels the old stop waiter").unwrap();
    unregister_turn_updates(session_id, old_owner);
    assert!(subscribe_turn_updates(session_id, new.owner).is_some());
    assert!(state.db.watchdog_stop_reserved(&session_id).unwrap(),
        "the superseding turn must be able to adopt the reservation without a /wait gap");

    drop(guard);
    state.db.clear_watchdog_stop_reservation(&session_id).unwrap();
    unregister_turn_updates(session_id, new.owner);
}

#[tokio::test]
async fn new_completed_turn_adopts_stale_reservation_and_runs_stop_reaction() {
    let directory = tempfile::tempdir().unwrap();
    let project_root = directory.path().join("overlapping-stop");
    std::fs::create_dir_all(project_root.join(".mc")).unwrap();
    std::fs::write(project_root.join(".mc/watchdog.md"), "---\nenabled: true\n---\nReview latest work.\n").unwrap();
    let db = Database::open_in_memory().unwrap();
    db.insert_project(&ProjectRecord {
        id: "overlapping-stop-project".into(),
        path: project_root.to_string_lossy().into_owned(),
        name: "overlapping stop".into(),
        created_at: Utc::now(),
    }).unwrap();
    let session = Session::new("Code", "overlapping-stop-project", None);
    let session_id = session.id;
    db.insert_session(&session).unwrap();
    db.set_session_watchdog_enabled(&session_id, true).unwrap();
    db.update_session_status(&session_id, SessionStatus::Idle).unwrap();
    assert!(db.reserve_watchdog_stop(&session_id).unwrap());
    let provider = Arc::new(CountingProvider(AtomicUsize::new(0)));
    let state = app_state(db, &directory, provider.clone());
    let lock = state.db.turn_lock(session_id);
    let guard = lock.lock().await;

    let old = register_turn_updates(session_id, &project_root);
    let old_owner = old.owner;
    let root_for_old_stop = project_root.clone();
    let state_for_old_stop = state.clone();
    let old_stop = tokio::spawn(async move {
        react_to_stop_with_updates(
            state_for_old_stop, session_id, &root_for_old_stop, "test/test-model", true, old.receiver,
        ).await;
    });
    tokio::task::yield_now().await;
    let new = register_turn_updates(session_id, &project_root);

    finish_root_turn(
        state.clone(), true, session_id, project_root.clone(),
        "test/test-model".into(), Some(new.owner),
    );
    assert!(state.db.watchdog_processing(&session_id).unwrap(),
        "the pending stop reservation keeps /wait active while the new reaction is queued");
    drop(guard);
    tokio::time::timeout(std::time::Duration::from_millis(200), old_stop)
        .await.expect("replaced old stop releases its reservation").unwrap();
    unregister_turn_updates(session_id, old_owner);

    tokio::time::timeout(std::time::Duration::from_secs(1), async {
        while provider.0.load(Ordering::SeqCst) == 0
            || state.db.watchdog_processing(&session_id).unwrap()
        {
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
    }).await.expect("new turn's stop reaction runs after the stale reservation clears");
    assert_eq!(provider.0.load(Ordering::SeqCst), 1,
        "only the new owner may run the promoted stop reaction");
    assert!(!state.db.watchdog_stop_reserved(&session_id).unwrap());
    unregister_turn_updates(session_id, new.owner);
}

#[tokio::test]
async fn disabled_or_manually_interrupted_new_turn_clears_inherited_reservation() {
    for manually_interrupted in [false, true] {
        let directory = tempfile::tempdir().unwrap();
        let project_root = directory.path().join("abandoned-stop");
        std::fs::create_dir_all(project_root.join(".mc")).unwrap();
        std::fs::write(
            project_root.join(".mc/watchdog.md"),
            format!("---\nenabled: {}\n---\nReview.\n", manually_interrupted),
        ).unwrap();
        let db = Database::open_in_memory().unwrap();
        db.insert_project(&ProjectRecord {
            id: format!("abandoned-stop-{manually_interrupted}"),
            path: project_root.to_string_lossy().into_owned(),
            name: "abandoned stop".into(),
            created_at: Utc::now(),
        }).unwrap();
        let project_id = format!("abandoned-stop-{manually_interrupted}");
        let session = Session::new("Code", &project_id, None);
        let session_id = session.id;
        db.insert_session(&session).unwrap();
        db.set_session_watchdog_enabled(&session_id, true).unwrap();
        assert!(db.reserve_watchdog_stop(&session_id).unwrap());
        if manually_interrupted {
            db.set_stop_latch(&session_id, SessionStopSource::ManualUser).unwrap();
        }
        let state = app_state(db, &directory, Arc::new(CountingProvider(AtomicUsize::new(0))));
        let owner = register_turn_updates(session_id, &project_root).owner;

        finish_root_turn(
            state.clone(), true, session_id, project_root.clone(),
            "test/test-model".into(), Some(owner),
        );

        assert!(!state.db.watchdog_stop_reserved(&session_id).unwrap());
        assert!(!state.db.watchdog_processing(&session_id).unwrap());
        unregister_turn_updates(session_id, owner);
    }
}

#[tokio::test]
async fn disabling_before_deferred_resume_lock_release_suppresses_followup() {
    let directory = tempfile::tempdir().unwrap();
    let project_root = directory.path().join("resume-disabled");
    std::fs::create_dir_all(project_root.join(".mc")).unwrap();
    std::fs::write(
        project_root.join(".mc/watchdog.md"),
        "---\nenabled: true\n---\nFollow up only while enabled.\n",
    ).unwrap();
    let db = Database::open_in_memory().unwrap();
    db.insert_project(&ProjectRecord {
        id: "resume-disabled-project".into(),
        path: project_root.to_string_lossy().into_owned(),
        name: "resume disabled".into(),
        created_at: Utc::now(),
    }).unwrap();
    let session = Session::new("Code", "resume-disabled-project", None);
    let session_id = session.id;
    let initial_status = session.status;
    db.insert_session(&session).unwrap();
    db.set_session_watchdog_enabled(&session_id, true).unwrap();
    let user = mahcode_core::Message::user(session_id, "initial request");
    db.insert_message(&user).unwrap();
    let settings = WatchdogSettings::load(&project_root).unwrap().unwrap();
    let state = app_state(db, &directory, Arc::new(CountingProvider(AtomicUsize::new(0))));
    assert!(state.db.begin_watchdog_processing(&session_id).unwrap());
    let lock = state.db.turn_lock(session_id);
    let guard = lock.lock().await;

    assert!(apply_action(
        &state,
        QueuedWatchdogAction {
            session_id,
            epoch: 1,
            action: WatchdogAction::SendMessage("do not persist if invalidated".into()),
        },
        WatchdogActionContext {
            workspace_root: &project_root,
            model_id: "test/test-model",
            settings: &settings,
            user_epoch: 1,
            config_generation: project_config_generation(&project_root),
            cancel_active_runner: false,
        },
    ).unwrap());
    tokio::task::yield_now().await;
    mahcode_agent::WatchdogSettings::set_enabled(&project_root, false).unwrap();
    notify_config_changed(&project_root);
    drop(guard);
    tokio::time::timeout(std::time::Duration::from_secs(1), async {
        while state.db.watchdog_processing(&session_id).unwrap() {
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
    }).await.expect("invalidated follow-up releases watchdog processing");

    assert_eq!(state.db.get_session(&session_id).unwrap().unwrap().status, initial_status);
    assert_eq!(state.db.list_messages(&session_id).unwrap().len(), 1);
}

#[tokio::test]
async fn off_then_on_before_deferred_resume_still_invalidates_old_action() {
    let directory = tempfile::tempdir().unwrap();
    let project_root = directory.path().join("resume-off-on");
    std::fs::create_dir_all(project_root.join(".mc")).unwrap();
    std::fs::write(project_root.join(".mc/watchdog.md"), "---\nenabled: true\n---\nFollow up.\n").unwrap();
    let db = Database::open_in_memory().unwrap();
    db.insert_project(&ProjectRecord {
        id: "resume-off-on-project".into(),
        path: project_root.to_string_lossy().into_owned(),
        name: "resume off on".into(),
        created_at: Utc::now(),
    }).unwrap();
    let session = Session::new("Code", "resume-off-on-project", None);
    let session_id = session.id;
    let initial_status = session.status;
    db.insert_session(&session).unwrap();
    db.set_session_watchdog_enabled(&session_id, true).unwrap();
    db.insert_message(&mahcode_core::Message::user(session_id, "initial request")).unwrap();
    let settings = WatchdogSettings::load(&project_root).unwrap().unwrap();
    let expected_generation = project_config_generation(&project_root);
    let state = app_state(db, &directory, Arc::new(CountingProvider(AtomicUsize::new(0))));
    assert!(state.db.begin_watchdog_processing(&session_id).unwrap());
    let lock = state.db.turn_lock(session_id);
    let guard = lock.lock().await;

    assert!(apply_action(
        &state,
        QueuedWatchdogAction {
            session_id,
            epoch: 1,
            action: WatchdogAction::SendMessage("discard after a config change".into()),
        },
        WatchdogActionContext {
            workspace_root: &project_root,
            model_id: "test/test-model",
            settings: &settings,
            user_epoch: 1,
            config_generation: expected_generation,
            cancel_active_runner: false,
        },
    ).unwrap());
    tokio::task::yield_now().await;
    mahcode_agent::WatchdogSettings::set_enabled(&project_root, false).unwrap();
    notify_config_changed(&project_root);
    mahcode_agent::WatchdogSettings::set_enabled(&project_root, true).unwrap();
    notify_config_changed(&project_root);
    drop(guard);
    tokio::time::timeout(std::time::Duration::from_secs(1), async {
        while state.db.watchdog_processing(&session_id).unwrap() {
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
    }).await.expect("off/on generation change releases deferred action");

    assert_eq!(state.db.get_session(&session_id).unwrap().unwrap().status, initial_status);
    assert_eq!(state.db.list_messages(&session_id).unwrap().len(), 1);
}

#[tokio::test]
async fn new_user_epoch_before_deferred_resume_lock_release_suppresses_followup() {
    let directory = tempfile::tempdir().unwrap();
    let project_root = directory.path().join("resume-new-user");
    std::fs::create_dir_all(project_root.join(".mc")).unwrap();
    std::fs::write(project_root.join(".mc/watchdog.md"), "---\nenabled: true\n---\nFollow up.\n").unwrap();
    let db = Database::open_in_memory().unwrap();
    db.insert_project(&ProjectRecord {
        id: "resume-new-user-project".into(),
        path: project_root.to_string_lossy().into_owned(),
        name: "resume new user".into(),
        created_at: Utc::now(),
    }).unwrap();
    let session = Session::new("Code", "resume-new-user-project", None);
    let session_id = session.id;
    let initial_status = session.status;
    db.insert_session(&session).unwrap();
    db.set_session_watchdog_enabled(&session_id, true).unwrap();
    db.insert_message(&mahcode_core::Message::user(session_id, "initial request")).unwrap();
    let settings = WatchdogSettings::load(&project_root).unwrap().unwrap();
    let state = app_state(db, &directory, Arc::new(CountingProvider(AtomicUsize::new(0))));
    assert!(state.db.begin_watchdog_processing(&session_id).unwrap());
    let lock = state.db.turn_lock(session_id);
    let guard = lock.lock().await;

    assert!(apply_action(
        &state,
        QueuedWatchdogAction {
            session_id,
            epoch: 1,
            action: WatchdogAction::SendMessage("stale".into()),
        },
        WatchdogActionContext {
            workspace_root: &project_root,
            model_id: "test/test-model",
            settings: &settings,
            user_epoch: 1,
            config_generation: project_config_generation(&project_root),
            cancel_active_runner: false,
        },
    ).unwrap());
    tokio::task::yield_now().await;
    state.db.insert_message(&mahcode_core::Message::user(session_id, "new request")).unwrap();
    drop(guard);
    tokio::time::timeout(std::time::Duration::from_secs(1), async {
        while state.db.watchdog_processing(&session_id).unwrap() {
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
    }).await.expect("stale follow-up releases watchdog processing");

    assert_eq!(state.db.get_session(&session_id).unwrap().unwrap().status, initial_status);
    assert_eq!(state.db.list_messages(&session_id).unwrap().len(), 2);
}

#[tokio::test]
async fn disabling_during_stalled_stop_evaluation_cancels_watchdog_only() {
    let directory = tempfile::tempdir().unwrap();
    let project_root = directory.path().join("stalled-stop");
    std::fs::create_dir_all(project_root.join(".mc")).unwrap();
    std::fs::write(project_root.join(".mc/watchdog.md"), "---\nenabled: true\n---\nReview stopped work.\n").unwrap();
    let db = Database::open_in_memory().unwrap();
    db.insert_project(&ProjectRecord {
        id: "stalled-stop-project".into(),
        path: project_root.to_string_lossy().into_owned(),
        name: "stalled stop".into(),
        created_at: Utc::now(),
    }).unwrap();
    let session = Session::new("Code", "stalled-stop-project", None);
    let session_id = session.id;
    db.insert_session(&session).unwrap();
    db.set_session_watchdog_enabled(&session_id, true).unwrap();
    db.update_session_status(&session_id, SessionStatus::Idle).unwrap();
    assert!(db.reserve_watchdog_stop(&session_id).unwrap());
    let started = Arc::new(tokio::sync::Notify::new());
    let state = app_state(db, &directory, Arc::new(StalledProvider(started.clone())));
    let main_runner_token = mahcode_agent::CancellationToken::new();
    state.active_cancellations.write().unwrap().insert(session_id, main_runner_token.clone());
    let updates = register_turn_updates(session_id, &project_root);
    let owner = updates.owner;
    let updates_receiver = updates.receiver;
    let root_for_task = project_root.clone();
    let state_for_task = state.clone();
    let stop_task = tokio::spawn(async move {
        react_to_stop_with_updates(
            state_for_task, session_id, &root_for_task, "test/test-model", true, updates_receiver,
        ).await;
    });

    tokio::time::timeout(std::time::Duration::from_secs(1), started.notified())
        .await.expect("stop evaluation reaches the stalled provider");
    mahcode_agent::WatchdogSettings::set_enabled(&project_root, false).unwrap();
    tokio::time::timeout(std::time::Duration::from_secs(1), stop_task)
        .await.expect("disable cancels the stalled stop evaluation").unwrap();

    assert!(!main_runner_token.is_cancelled());
    assert!(!state.db.watchdog_processing(&session_id).unwrap());
    assert!(!state.db.watchdog_stop_reserved(&session_id).unwrap());
    assert!(state.db.turn_lock(session_id).try_lock().is_ok());
    assert!(state.db.list_messages(&session_id).unwrap().is_empty());
    unregister_turn_updates(session_id, owner);
}

#[tokio::test]
async fn stop_handoff_is_claimed_before_root_turn_lock_release() {
    let db = Database::open_in_memory().unwrap();
    insert_project(&db);
    let root = Session::new("Code", "watchdog-runtime-project", None);
    let root_id = root.id;
    db.insert_session(&root).unwrap();
    db.set_session_watchdog_enabled(&root_id, true).unwrap();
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
async fn stop_landing_while_stop_reaction_waits_for_lock_suppresses_it() {
    let directory = tempfile::tempdir().unwrap();
    let project_root = directory.path().join("stop-race");
    std::fs::create_dir_all(project_root.join(".mc")).unwrap();
    std::fs::write(project_root.join(".mc/watchdog.md"), "---\nenabled: true\n---\nReview.\n").unwrap();
    let db = Database::open_in_memory().unwrap();
    db.insert_project(&ProjectRecord {
        id: "stop-race-project".into(),
        path: project_root.to_string_lossy().into_owned(),
        name: "stop race".into(),
        created_at: Utc::now(),
    }).unwrap();
    let session = Session::new("Code", "stop-race-project", None);
    let session_id = session.id;
    db.insert_session(&session).unwrap();
    db.set_session_watchdog_enabled(&session_id, true).unwrap();
    db.update_session_status(&session_id, SessionStatus::Idle).unwrap();
    assert!(db.reserve_watchdog_stop(&session_id).unwrap());
    let provider = Arc::new(CountingProvider(AtomicUsize::new(0)));
    let state = app_state(db, &directory, provider.clone());
    let lock = state.db.turn_lock(session_id);
    let guard = lock.lock().await;
    let updates = register_turn_updates(session_id, &project_root);
    let owner = updates.owner;
    let (reaction_state, reaction_root) = (state.clone(), project_root.clone());
    let reaction = tokio::spawn(async move {
        react_to_stop_with_updates(
            reaction_state, session_id, &reaction_root, "test/test-model", true, updates.receiver,
        ).await;
    });
    tokio::task::yield_now().await;

    // The user stops the session while the reaction waits on the turn lock.
    crate::session_stop::stop_session(&state, session_id).await.unwrap();
    drop(guard);
    tokio::time::timeout(std::time::Duration::from_secs(1), reaction)
        .await.expect("the stop reaction gives up").unwrap();
    assert_eq!(provider.0.load(Ordering::SeqCst), 0, "the watchdog never runs after a stop");
    assert!(!state.db.watchdog_processing(&session_id).unwrap());
    unregister_turn_updates(session_id, owner);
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
    db.set_session_watchdog_enabled(&session_id, true).unwrap();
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
        config_updates: None,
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

#[path = "watchdog_compaction_settings_tests.rs"]
mod compaction_settings_tests;
