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
        opencode_quota: crate::opencode_quota::OpenCodeQuotaCache::new(),
        processes: crate::process_registry::ProcessRegistry::in_memory_for_tests(),
        terminals: std::sync::Arc::new(crate::terminals::TerminalRegistry::in_memory_for_tests()),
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

#[test]
fn steer_merged_into_running_claude_turn_still_closes_the_turn() {
    let (state, _dir, session) = setup();
    let mut turn = TurnState::new(ExternalEngineKind::ClaudeCode, session, None);
    turn.prompts_sent = 1;
    turn.apply(&state, ExternalEngineEvent::ContentDelta { delta: "working".into() });
    // User steers mid-turn; Claude absorbs it and answers both with one result.
    turn.note_prompt_sent();
    assert!(!turn.apply(&state, result()), "one result for two prompts");
    assert!(!turn.tick(&state), "give a queued prompt time to start");
    turn.last_activity -= STEER_MERGE_GRACE;
    assert!(turn.tick(&state), "quiet after the result: the steer was merged");
    assert!(turn.done());
}

#[test]
fn steer_after_result_waits_for_its_own_answer() {
    let (state, _dir, session) = setup();
    let mut turn = TurnState::new(ExternalEngineKind::ClaudeCode, session, None);
    turn.prompts_sent = 1;
    turn.apply(&state, result());
    turn.last_activity -= STEER_MERGE_GRACE;
    turn.note_prompt_sent();
    turn.last_activity -= STEER_MERGE_GRACE;
    assert!(!turn.tick(&state), "a fresh prompt gets its own result");
    turn.apply(&state, ExternalEngineEvent::ContentDelta { delta: "answer".into() });
    turn.last_activity -= STEER_MERGE_GRACE;
    assert!(!turn.tick(&state), "still streaming");
    assert!(turn.apply(&state, result()));
}

#[test]
fn antigravity_never_assumes_merged_steers() {
    let (state, _dir, session) = setup();
    let mut turn = TurnState::new(ExternalEngineKind::Antigravity, session, None);
    turn.prompts_sent = 1;
    turn.note_prompt_sent();
    turn.apply(&state, result());
    turn.last_activity -= STEER_MERGE_GRACE;
    assert!(!turn.tick(&state));
}

#[test]
fn rate_limit_event_does_not_touch_turn_accounting() {
    let (state, _dir, session) = setup();
    let mut turn = TurnState::new(ExternalEngineKind::ClaudeCode, session, None);
    turn.note_prompt_sent();
    let windows = vec![crate::external_stream::RateLimitWindow { name: "five_hour".into(), utilization: 0.5, resets_at: None }];
    let close = turn.apply(&state, ExternalEngineEvent::RateLimit { windows });
    assert!(!close);
    assert_eq!(turn.results, 0);
    assert!(!turn.done());
    assert!(!turn.quiet_after_result);
    assert!(turn.accum.content.is_empty() && turn.accum.tool_calls.is_empty());
}

#[test]
fn antigravity_tool_completed_upgrades_truncated_started_args() {
    let (state, _dir, session) = setup();
    let mut events = state.event_bus.subscribe();
    let mut turn = TurnState::new(ExternalEngineKind::Antigravity, session, Some("d80ddfab-3e7c".into()));
    turn.prompts_sent = 1;

    turn.apply(&state, ExternalEngineEvent::ToolStarted {
        step_index: 145,
        tool_name: "edit_file".into(),
        parameters: serde_json::json!({ "Path": "/r/values.yaml" }),
    });
    turn.apply(&state, ExternalEngineEvent::ToolCompleted {
        step_index: 145,
        tool_name: "edit_file".into(),
        output: "Made 1 replacement".into(),
        duration_seconds: Some(0.1),
        parameters: Some(serde_json::json!({
            "Path": "/r/values.yaml",
            "Target": "old",
            "Replacement": "new",
        })),
    });

    let calls = state.db.list_tool_calls(&session).unwrap();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].arguments,
        serde_json::json!({ "Path": "/r/values.yaml", "Target": "old", "Replacement": "new" })
    );

    let mut started_args = Vec::new();
    while let Ok(ev) = events.try_recv() {
        if let SystemEvent::ToolStarted { arguments: Some(args), .. } = ev {
            started_args.push(args);
        }
    }
    assert_eq!(started_args.len(), 2, "upgraded args re-published for live UI");
    assert_eq!(started_args[1]["Replacement"], "new");
}

#[test]
fn antigravity_result_converts_cumulative_usage_to_turn_deltas() {
    let (state, _dir, session) = setup();
    let mut turn = TurnState::new(ExternalEngineKind::Antigravity, session, None);

    turn.prompts_sent = 1;
    turn.apply(&state, ExternalEngineEvent::ContentDelta { delta: "First".into() });
    turn.apply(&state, ExternalEngineEvent::Result {
        response: "First".into(),
        status: "SUCCESS".into(),
        usage: Some(mahcode_core::TokenUsage {
            input_tokens: 1_000,
            output_tokens: 100,
            reasoning_tokens: 20,
            cache_read_tokens: 5_000,
            cache_write_tokens: 0,
            cost_nanos: 0,
            list_cost_nanos: 0,
        }),
    });

    turn.prompts_sent = 2;
    turn.apply(&state, ExternalEngineEvent::ContentDelta { delta: "Second".into() });
    turn.apply(&state, ExternalEngineEvent::Result {
        response: "Second".into(),
        status: "SUCCESS".into(),
        usage: Some(mahcode_core::TokenUsage {
            input_tokens: 2_500,
            output_tokens: 250,
            reasoning_tokens: 50,
            cache_read_tokens: 12_000,
            cache_write_tokens: 0,
            cost_nanos: 0,
            list_cost_nanos: 0,
        }),
    });

    let messages = state.db.list_messages(&session).unwrap();
    assert_eq!(messages.len(), 2);
    let second = messages[1].token_usage.expect("second turn usage");
    assert_eq!(second.input_tokens, 1_500);
    assert_eq!(second.output_tokens, 150);
    assert_eq!(second.reasoning_tokens, 30);
    assert_eq!(second.cache_read_tokens, 7_000);
}

#[test]
fn codex_item_ids_are_namespaced_per_turn() {
    let (state, _dir, session) = setup();
    let started = || ExternalEngineEvent::CallStarted {
        call_id: "item_0".into(),
        tool_name: "Bash".into(),
        parameters: serde_json::json!({"command": "ls"}),
        scope: None,
    };
    let mut first = TurnState::new(ExternalEngineKind::Codex, session, None);
    first.prompts_sent = 1;
    first.apply(&state, started());
    first.apply(&state, started());
    assert_eq!(first.accum.tool_calls.len(), 1, "repeated start of one item is one call");
    first.apply(&state, ExternalEngineEvent::CallFinished { call_id: "item_0".into(), output: "a".into(), is_error: false, scope: None });

    let mut second = TurnState::new(ExternalEngineKind::Codex, session, None);
    second.apply(&state, started());
    let (a, b) = (&first.accum.tool_calls[0].id, &second.accum.tool_calls[0].id);
    assert!(a.starts_with("codex-") && a.ends_with("-item_0"));
    assert_ne!(a, b, "item_0 of the next codex exec process is a different call");
    assert!(first.apply(&state, result()), "single prompt answered: done");
}
