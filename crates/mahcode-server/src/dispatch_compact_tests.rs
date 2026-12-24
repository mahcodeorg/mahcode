use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use chrono::Utc;
use futures_util::stream;
use mahcode_agent::WatchdogSettings;
use mahcode_core::{EventBus, Message, Session, SystemEvent};
use mahcode_provider::{
    BoxStreamChunk, CompletionRequest, LlmProvider, ProviderError, StreamChunk,
};

use crate::db::{ProjectRecord, SessionStopSource};
use crate::routes::AppState;
use crate::{Database, TranscriptManager};

use super::{WatchdogCompactValidation, dispatch_watchdog_compact, watchdog_compact_is_current};

struct SequencedCompactProvider(Mutex<Vec<Vec<StreamChunk>>>);

#[async_trait]
impl LlmProvider for SequencedCompactProvider {
    fn provider_name(&self) -> &'static str {
        "sequenced-watchdog-compact-test"
    }

    async fn stream(&self, _: &CompletionRequest) -> Result<BoxStreamChunk, ProviderError> {
        let chunks = self.0.lock().unwrap().remove(0);
        Ok(Box::pin(stream::iter(chunks.into_iter().map(Ok))))
    }
}

struct StalledCompactProvider(Arc<tokio::sync::Notify>);

#[async_trait]
impl LlmProvider for StalledCompactProvider {
    fn provider_name(&self) -> &'static str {
        "stalled-watchdog-compact-test"
    }

    async fn stream(&self, _: &CompletionRequest) -> Result<BoxStreamChunk, ProviderError> {
        self.0.notify_one();
        Ok(Box::pin(stream::unfold((), |_| async {
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
            Some((
                Ok::<_, ProviderError>(StreamChunk::Content("continuing ".into())),
                (),
            ))
        })))
    }
}

#[test]
fn queued_watchdog_compact_rejects_stale_epoch_config_and_manual_stop() {
    let directory = tempfile::tempdir().unwrap();
    let project_root = directory.path().join("project");
    std::fs::create_dir_all(project_root.join(".mc")).unwrap();
    std::fs::write(project_root.join(".mc/watchdog.md"), "watch for drift").unwrap();
    let db = Arc::new(Database::open_in_memory().unwrap());
    let project = ProjectRecord {
        id: "watchdog-compact-project".into(),
        path: project_root.to_string_lossy().into_owned(),
        name: "watchdog compact".into(),
        created_at: Utc::now(),
    };
    db.insert_project(&project).unwrap();
    let session = Session::new("Code", &project.id, None);
    let session_id = session.id;
    db.insert_session(&session).unwrap();
    db.set_session_watchdog_enabled(&session_id, true).unwrap();
    db.insert_message(&Message::user(session_id, "original work"))
        .unwrap();
    let settings = WatchdogSettings::load(&project_root).unwrap().unwrap();
    let validation = WatchdogCompactValidation {
        epoch: 1,
        expected_settings: settings,
        expected_config_generation: crate::watchdog_runtime::project_config_generation(
            &project_root,
        ),
    };
    let state = AppState {
        db: Arc::clone(&db),
        transcript_mgr: Arc::new(TranscriptManager::new(directory.path().join("transcripts"))),
        active_cancellations: Arc::default(),
        child_controls: Default::default(),
        todo_tools: Arc::default(),
        active_steers: Arc::default(),
        active_migrations: Default::default(),
        permission_service: Arc::new(crate::PermissionCoordinator::new()),
        provider: None,
        wirellm_url: None,
        wirellm_key: None,
        models: BTreeMap::new(),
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
    };

    assert!(watchdog_compact_is_current(&state, session_id, &validation));
    db.set_stop_latch(&session_id, SessionStopSource::ManualUser)
        .unwrap();
    assert!(!watchdog_compact_is_current(
        &state,
        session_id,
        &validation
    ));
    db.clear_stop_latch(&session_id).unwrap();
    std::fs::write(project_root.join(".mc/watchdog.md"), "changed policy").unwrap();
    assert!(!watchdog_compact_is_current(
        &state,
        session_id,
        &validation
    ));
    std::fs::write(project_root.join(".mc/watchdog.md"), "watch for drift").unwrap();
    db.insert_message(&Message::user(session_id, "new explicit user activity"))
        .unwrap();
    assert!(!watchdog_compact_is_current(
        &state,
        session_id,
        &validation
    ));
    mahcode_agent::WatchdogSettings::set_enabled(&project_root, false).unwrap();
    crate::watchdog_runtime::notify_config_changed(&project_root);
    mahcode_agent::WatchdogSettings::set_enabled(&project_root, true).unwrap();
    crate::watchdog_runtime::notify_config_changed(&project_root);
    assert!(!watchdog_compact_is_current(
        &state,
        session_id,
        &validation
    ));
}

#[tokio::test]
async fn disabling_during_continuous_watchdog_compaction_cancels_before_checkpoint_persist() {
    let directory = tempfile::tempdir().unwrap();
    let project_root = directory.path().join("stalled-compact");
    std::fs::create_dir_all(project_root.join(".mc")).unwrap();
    std::fs::write(
        project_root.join(".mc/watchdog.md"),
        "---\nenabled: true\n---\nCompact if needed.\n",
    )
    .unwrap();
    let db = Arc::new(Database::open_in_memory().unwrap());
    let project = ProjectRecord {
        id: "stalled-compact-project".into(),
        path: project_root.to_string_lossy().into_owned(),
        name: "stalled compact".into(),
        created_at: Utc::now(),
    };
    db.insert_project(&project).unwrap();
    let session = Session::new("Code", &project.id, None);
    let session_id = session.id;
    db.insert_session(&session).unwrap();
    db.set_session_watchdog_enabled(&session_id, true).unwrap();
    for i in 1..=6 {
        let mut msg = Message::user(session_id, format!("earlier work {i}"));
        msg.created_at = Utc::now() + chrono::Duration::milliseconds(i * 10);
        db.insert_message(&msg).unwrap();
    }
    let mut last = Message::user(session_id, "work to preserve");
    last.created_at = Utc::now() + chrono::Duration::milliseconds(100);
    db.insert_message(&last).unwrap();
    let started = Arc::new(tokio::sync::Notify::new());
    let state = AppState {
        db: Arc::clone(&db),
        transcript_mgr: Arc::new(TranscriptManager::new(directory.path().join("transcripts"))),
        active_cancellations: Arc::default(),
        child_controls: Default::default(),
        todo_tools: Arc::default(),
        active_steers: Arc::default(),
        active_migrations: Default::default(),
        permission_service: Arc::new(crate::PermissionCoordinator::new()),
        provider: Some(Arc::new(StalledCompactProvider(started.clone()))),
        wirellm_url: None,
        wirellm_key: None,
        models: [(
            "test/test-model".to_string(),
            crate::routes::ConfiguredModel {
                name: Some("Test Model".into()),
                context_window_tokens: None,
                vision: None,
            },
        )]
        .into_iter()
        .collect(),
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
    };
    let settings = WatchdogSettings::load(&project_root).unwrap().unwrap();
    let generation = crate::watchdog_runtime::project_config_generation(&project_root);
    let root_for_task = project_root.clone();
    let compact = tokio::spawn(dispatch_watchdog_compact(
        state.clone(),
        session_id,
        Some("test/test-model".into()),
        7,
        settings,
        generation,
        root_for_task,
    ));

    tokio::time::timeout(std::time::Duration::from_secs(1), started.notified())
        .await
        .expect("watchdog compaction enters its provider stream");
    mahcode_agent::WatchdogSettings::set_enabled(&project_root, false).unwrap();
    tokio::time::timeout(std::time::Duration::from_secs(1), compact)
        .await
        .expect("disable cancels stalled compact stream")
        .unwrap();

    let messages = db.list_messages(&session_id).unwrap();
    assert_eq!(messages.len(), 7);
    assert_eq!(messages[6].content, "work to preserve");
    assert_eq!(
        db.get_session(&session_id).unwrap().unwrap().status,
        mahcode_core::SessionStatus::Idle
    );
}

#[tokio::test]
async fn watchdog_compaction_continues_generation_after_checkpoint() {
    let directory = tempfile::tempdir().unwrap();
    let project_root = directory.path().join("successful-compact");
    std::fs::create_dir_all(project_root.join(".mc")).unwrap();
    std::fs::write(
        project_root.join(".mc/watchdog.md"),
        "---\nenabled: true\n---\nCompact if needed.\n",
    )
    .unwrap();
    let db = Arc::new(Database::open_in_memory().unwrap());
    let project = ProjectRecord {
        id: "successful-compact-project".into(),
        path: project_root.to_string_lossy().into_owned(),
        name: "successful compact".into(),
        created_at: Utc::now(),
    };
    db.insert_project(&project).unwrap();
    let session = Session::new("Code", &project.id, None);
    let session_id = session.id;
    db.insert_session(&session).unwrap();
    db.set_session_watchdog_enabled(&session_id, true).unwrap();
    for i in 1..=6 {
        let mut msg = Message::user(session_id, format!("work turn {i}"));
        msg.created_at = Utc::now() + chrono::Duration::milliseconds(i * 10);
        db.insert_message(&msg).unwrap();
    }
    let mut last_msg = Message::user(session_id, "continue active work");
    last_msg.created_at = Utc::now() + chrono::Duration::milliseconds(100);
    db.insert_message(&last_msg).unwrap();
    let provider = Arc::new(SequencedCompactProvider(Mutex::new(vec![
        vec![
            StreamChunk::Content("Checkpoint state.".into()),
            StreamChunk::Done(None),
        ],
        vec![
            StreamChunk::Content("Automatic follow-up completed.".into()),
            StreamChunk::Done(None),
        ],
    ])));
    let event_bus = EventBus::default();
    let mut events = event_bus.subscribe();
    let state = AppState {
        db: Arc::clone(&db),
        transcript_mgr: Arc::new(TranscriptManager::new(directory.path().join("transcripts"))),
        active_cancellations: Arc::default(),
        child_controls: Default::default(),
        todo_tools: Arc::default(),
        active_steers: Arc::default(),
        active_migrations: Default::default(),
        permission_service: Arc::new(crate::PermissionCoordinator::new()),
        provider: Some(provider.clone()),
        wirellm_url: None,
        wirellm_key: None,
        models: [(
            "test/test-model".to_string(),
            crate::routes::ConfiguredModel {
                name: Some("Test Model".into()),
                context_window_tokens: None,
                vision: None,
            },
        )]
        .into_iter()
        .collect(),
        discovered_models: Arc::default(),
        default_model: Some("test/test-model".into()),
        max_provider_retries: 0,
        event_bus,
        relay: Default::default(),
        web_provider: Arc::new(crate::web_provider::WebProvider::unavailable_for_tests()),
        antigravity_quota: crate::antigravity_quota::AntigravityQuotaCache::new(),
        opencode_quota: crate::opencode_quota::OpenCodeQuotaCache::new(),
        processes: crate::process_registry::ProcessRegistry::in_memory_for_tests(),
        terminals: std::sync::Arc::new(crate::terminals::TerminalRegistry::in_memory_for_tests()),
    };
    let settings = WatchdogSettings::load(&project_root).unwrap().unwrap();
    let generation = crate::watchdog_runtime::project_config_generation(&project_root);

    dispatch_watchdog_compact(
        state.clone(),
        session_id,
        Some("test/test-model".into()),
        7,
        settings,
        generation,
        project_root,
    )
    .await;

    let mut compact_events = Vec::new();
    while let Ok(event) = events.try_recv() {
        compact_events.push(event);
    }
    let started = compact_events
        .iter()
        .position(|event| matches!(event, SystemEvent::CompactionStarted { .. }))
        .expect("watchdog compaction start event");
    let completed = compact_events
        .iter()
        .position(|event| matches!(event, SystemEvent::CompactionCompleted { .. }))
        .expect("watchdog compaction completion event");
    assert!(started < completed);

    let messages = db.list_messages(&session_id).unwrap();
    assert!(messages.iter().any(|message| {
        message
            .content
            .starts_with("Automatic context compaction occurred.")
    }));
    assert!(
        messages
            .iter()
            .any(|message| { message.content.contains("Automatic follow-up completed.") })
    );
    assert_eq!(provider.0.lock().unwrap().len(), 0);
}

#[tokio::test]
async fn noop_compact_without_context_emits_compaction_completed_and_no_token_delta() {
    let h = crate::automation_test_support::harness();
    let mut session = Session::new("Code", crate::automation_test_support::PROJECT, None);
    session.status = mahcode_core::SessionStatus::Idle;
    let session_id = session.id;
    h.state.db.insert_session(&session).unwrap();
    h.state
        .db
        .insert_message(&Message::user(session_id, "hello"))
        .unwrap();
    h.state
        .db
        .insert_message(&Message::assistant(session_id, "hi there"))
        .unwrap();

    let mut events = h.state.event_bus.subscribe();
    super::dispatch_compact(h.state.clone(), session_id, None).await;

    let mut seen = Vec::new();
    while let Ok(event) = events.try_recv() {
        seen.push(event);
    }
    assert!(
        !seen
            .iter()
            .any(|event| matches!(event, SystemEvent::TokenDelta { .. })),
        "no-op /compact must not emit a fake assistant TokenDelta"
    );
    assert!(
        seen.iter().any(|event| matches!(
            event,
            SystemEvent::CompactionCompleted {
                session_id: sid,
                compacted_message_count: 0,
                original_message_count: 2,
                tokens_before: 0,
                tokens_after: 0,
                summary: None,
            } if *sid == session_id
        )),
        "expected zero-compacted CompactionCompleted notice, got {seen:?}"
    );
    assert!(
        seen.iter()
            .any(|event| matches!(event, SystemEvent::TurnCompleted { session_id: sid, .. } if *sid == session_id))
    );
    assert!(seen.iter().any(|event| matches!(
        event,
        SystemEvent::SessionStatusChanged {
            session_id: sid,
            status: mahcode_core::SessionStatus::Idle,
        } if *sid == session_id
    )));
}

#[tokio::test]
async fn noop_compact_with_context_enabled_sets_flag_and_skips_token_delta() {
    let h = crate::automation_test_support::harness();
    let mut session = Session::new("Code", crate::automation_test_support::PROJECT, None);
    session.status = mahcode_core::SessionStatus::Idle;
    let session_id = session.id;
    h.state.db.insert_session(&session).unwrap();
    let now = Utc::now().timestamp_millis();
    let bot = crate::db_bots::BotRecord {
        id: "bot-noop-ctx".into(),
        project_id: crate::automation_test_support::PROJECT.into(),
        session_id,
        name: "Context Bot".into(),
        description: String::new(),
        icon: "bot".into(),
        color: "purple".into(),
        instructions: "Help.".into(),
        compactor_model: None,
        compactor_prompt: None,
        auto_compact_tokens: Some(crate::db_bots::DEFAULT_AUTO_COMPACT_TOKENS),
        auto_compact_on_idle: false,
        keep_recent_turns: crate::db_bots::DEFAULT_KEEP_RECENT_TURNS,
        context_enabled: true,
        quota_resume_enabled: false,
        kind: Default::default(),
        permissions: None,
        folder_created: false,
        created_at: now,
        updated_at: now,
    };
    h.state.db.insert_bot(&bot).unwrap();
    h.state
        .db
        .insert_message(&Message::user(session_id, "hello"))
        .unwrap();
    h.state
        .db
        .insert_message(&Message::assistant(session_id, "hi there"))
        .unwrap();

    let outcome = crate::bot_compactor::compact_session(&h.state, session_id, None)
        .await
        .unwrap();
    assert!(outcome.noop);

    let mut events = h.state.event_bus.subscribe();
    super::dispatch_compact(h.state.clone(), session_id, None).await;

    let mut seen = Vec::new();
    while let Ok(event) = events.try_recv() {
        seen.push(event);
    }
    assert!(
        !seen
            .iter()
            .any(|event| matches!(event, SystemEvent::TokenDelta { .. })),
        "no-op /compact with context must not emit a fake assistant TokenDelta"
    );
    assert!(
        seen.iter()
            .any(|event| matches!(event, SystemEvent::CompactionCompleted { .. })),
        "no-op /compact reports itself like any other"
    );
    assert!(
        !seen
            .iter()
            .any(|event| matches!(event, SystemEvent::BotContextUpdateStarted { .. })),
        "compaction starts no Bot Context update"
    );
    assert!(seen.iter().any(|event| matches!(
        event,
        SystemEvent::SessionStatusChanged {
            session_id: sid,
            status: mahcode_core::SessionStatus::Idle,
        } if *sid == session_id
    )));
}
