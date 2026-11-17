use std::sync::Arc;

use chrono::Utc;
use mahcode_core::{EventBus, Session};
use tempfile::TempDir;

use super::*;
use crate::db::{Database, ProjectRecord};

fn setup() -> (AppState, TempDir, SessionId) {
    let dir = TempDir::new().unwrap();
    let state = AppState {
        db: Arc::new(Database::open_in_memory().unwrap()),
        transcript_mgr: Arc::new(crate::TranscriptManager::new(dir.path())),
        active_cancellations: Arc::default(),
        child_controls: Default::default(),
        todo_tools: Arc::default(),
        active_steers: Arc::default(),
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
        processes: crate::process_registry::ProcessRegistry::in_memory_for_tests(),
    };
    state
        .db
        .insert_project(&ProjectRecord { id: "p".into(), path: "/tmp".into(), name: "p".into(), created_at: Utc::now() })
        .unwrap();
    let session = state.db.insert_session(&Session::new("claude-code", "p", None)).unwrap();
    (state, dir, session)
}

fn result() -> ExternalEngineEvent {
    ExternalEngineEvent::Result { response: String::new(), status: "SUCCESS".into(), usage: None }
}

#[test]
fn stdin_stays_open_while_a_background_subagent_runs() {
    let (state, _dir, session) = setup();
    let mut turn = TurnState::new(ExternalEngineKind::ClaudeCode, session, None);
    turn.prompts_sent = 1;
    turn.apply(&state, ExternalEngineEvent::CallStarted {
        call_id: "toolu_1".into(),
        tool_name: "Agent".into(),
        parameters: serde_json::json!({"description": "d", "prompt": "p"}),
        scope: None,
    });
    turn.apply(&state, ExternalEngineEvent::TaskStarted { call_id: "toolu_1".into() });
    turn.apply(&state, ExternalEngineEvent::CallFinished {
        call_id: "toolu_1".into(),
        output: "Async agent launched successfully.".into(),
        is_error: false,
        scope: None,
    });
    assert!(!turn.apply(&state, result()), "background child still running");
    turn.last_activity -= QUIET_CLOSE_AFTER;
    assert!(!turn.tick(&state), "never closes while a child runs");

    turn.apply(&state, ExternalEngineEvent::TaskFinished { call_id: "toolu_1".into(), success: true, summary: None, status: None });
    assert!(turn.apply(&state, result()), "follow-up turn answered: close stdin");
}

#[test]
fn quiet_engine_is_closed_after_its_last_child_finishes() {
    let (state, _dir, session) = setup();
    let mut turn = TurnState::new(ExternalEngineKind::ClaudeCode, session, None);
    turn.prompts_sent = 1;
    turn.apply(&state, ExternalEngineEvent::CallStarted {
        call_id: "toolu_1".into(),
        tool_name: "Task".into(),
        parameters: serde_json::json!({}),
        scope: None,
    });
    turn.apply(&state, ExternalEngineEvent::TaskStarted { call_id: "toolu_1".into() });
    assert!(!turn.apply(&state, result()));
    turn.apply(&state, ExternalEngineEvent::TaskFinished { call_id: "toolu_1".into(), success: true, summary: None, status: None });
    assert!(!turn.tick(&state), "recent activity: wait for a follow-up turn");
    turn.last_activity -= QUIET_CLOSE_AFTER;
    assert!(turn.tick(&state));
}

#[test]
fn result_text_does_not_duplicate_streamed_text_into_a_tool_step() {
    let (state, _dir, session) = setup();
    let mut turn = TurnState::new(ExternalEngineKind::ClaudeCode, session, None);
    turn.prompts_sent = 1;
    turn.apply(&state, ExternalEngineEvent::ContentDelta { delta: "Looking.".into() });
    turn.apply(&state, ExternalEngineEvent::CallStarted {
        call_id: "toolu_2".into(),
        tool_name: "Bash".into(),
        parameters: serde_json::json!({"command": "ls"}),
        scope: None,
    });
    turn.apply(&state, ExternalEngineEvent::CallFinished { call_id: "toolu_2".into(), output: "a".into(), is_error: false, scope: None });
    assert!(turn.apply(&state, ExternalEngineEvent::Result { response: "Looking.".into(), status: "SUCCESS".into(), usage: None }));
    let messages = state.db.list_messages(&session).unwrap();
    assert_eq!(messages.len(), 1);
    assert_eq!(messages[0].content, "Looking.");
    assert_eq!(messages[0].tool_calls[0].tool_name, "Bash");
}

#[test]
fn pending_call_is_published_without_touching_the_transcript() {
    let (state, _dir, session) = setup();
    let mut events = state.event_bus.subscribe();
    let mut turn = TurnState::new(ExternalEngineKind::ClaudeCode, session, None);
    turn.prompts_sent = 1;
    turn.apply(&state, ExternalEngineEvent::CallPending { call_id: "toolu_3".into(), tool_name: "Edit".into() });
    match events.try_recv().unwrap() {
        SystemEvent::ToolCallPending { session_id, call_id, tool_name, .. } => {
            assert_eq!((session_id, call_id.as_str(), tool_name.as_str()), (session, "toolu_3", "Edit"));
        }
        other => panic!("unexpected event {other:?}"),
    }
    assert!(turn.accum.tool_calls.is_empty(), "pending calls are not recorded");
}
