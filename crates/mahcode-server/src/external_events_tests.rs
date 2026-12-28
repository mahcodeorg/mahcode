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
    turn.apply(&state, ExternalEngineEvent::TaskStarted { call_id: "toolu_1".into(), task_id: None });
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
    turn.apply(&state, ExternalEngineEvent::TaskStarted { call_id: "toolu_1".into(), task_id: None });
    turn.apply(&state, ExternalEngineEvent::CallFinished {
        call_id: "toolu_1".into(),
        output: "Async agent launched successfully.".into(),
        is_error: false,
        scope: None,
    });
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
fn needs_transcript_args_handles_single_and_multi_edit_file() {
    assert!(!needs_transcript_args(
        "edit_file",
        Some(&serde_json::json!({ "Path": "/r/a.ts", "Target": "old", "Replacement": "new" }))
    ));
    assert!(!needs_transcript_args(
        "edit_file",
        Some(&serde_json::json!({
            "Path": "/r/a.ts",
            "Edits": [{ "Target": "old", "Replacement": "new" }]
        }))
    ));
    assert!(needs_transcript_args(
        "edit_file",
        Some(&serde_json::json!({ "Path": "/r/a.ts" }))
    ));
    assert!(needs_transcript_args(
        "edit_file",
        Some(&serde_json::json!({ "Path": "/r/a.ts", "Edits": [] }))
    ));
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
            ..Default::default()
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
            ..Default::default()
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

fn launch_background(state: &AppState, turn: &mut TurnState, call_id: &str, task_id: Option<&str>) {
    turn.apply(state, ExternalEngineEvent::CallStarted {
        call_id: call_id.into(),
        tool_name: "Agent".into(),
        parameters: serde_json::json!({"description": "d", "prompt": "p"}),
        scope: None,
    });
    turn.apply(state, ExternalEngineEvent::TaskStarted { call_id: call_id.into(), task_id: task_id.map(str::to_string) });
    turn.apply(state, ExternalEngineEvent::CallFinished {
        call_id: call_id.into(),
        output: "Async agent launched successfully.".into(),
        is_error: false,
        scope: None,
    });
}

fn task_finished(call_id: &str) -> ExternalEngineEvent {
    ExternalEngineEvent::TaskFinished { call_id: call_id.into(), success: true, summary: None, status: None }
}

#[test]
fn wake_result_does_not_answer_a_pending_steer() {
    let (state, _dir, session) = setup();
    let mut turn = TurnState::new(ExternalEngineKind::ClaudeCode, session, None);
    turn.prompts_sent = 1;
    launch_background(&state, &mut turn, "toolu_1", None);
    assert!(!turn.apply(&state, result()));
    turn.note_prompt_sent();
    turn.apply(&state, task_finished("toolu_1"));
    assert_eq!(turn.wakes_expected, 1);
    assert!(!turn.apply(&state, result()), "the wake's result is not the steer's answer");
    assert!(!turn.done());
    assert!(turn.apply(&state, result()), "steer answered: close stdin");
}

#[test]
fn wake_merged_with_a_steer_closes_after_the_grace() {
    let (state, _dir, session) = setup();
    let mut turn = TurnState::new(ExternalEngineKind::ClaudeCode, session, None);
    turn.prompts_sent = 1;
    launch_background(&state, &mut turn, "toolu_1", None);
    turn.apply(&state, result());
    turn.note_prompt_sent();
    turn.apply(&state, task_finished("toolu_1"));
    assert!(!turn.apply(&state, result()), "one result for the wake and the steer");
    turn.last_activity -= STEER_MERGE_GRACE;
    assert!(turn.tick(&state));
    assert!(turn.done());
}

#[test]
fn foreground_child_end_expects_no_wake() {
    let (state, _dir, session) = setup();
    let mut turn = TurnState::new(ExternalEngineKind::ClaudeCode, session, None);
    turn.prompts_sent = 1;
    turn.apply(&state, ExternalEngineEvent::CallStarted {
        call_id: "toolu_1".into(),
        tool_name: "Agent".into(),
        parameters: serde_json::json!({}),
        scope: None,
    });
    turn.apply(&state, ExternalEngineEvent::CallFinished { call_id: "toolu_1".into(), output: "done".into(), is_error: false, scope: None });
    turn.apply(&state, task_finished("toolu_1"));
    assert_eq!(turn.wakes_expected, 0);
    assert!(turn.apply(&state, result()));
}

#[test]
fn foreground_agent_with_task_events_expects_no_wake_and_keeps_its_link() {
    let (state, _dir, session) = setup();
    let mut turn = TurnState::new(ExternalEngineKind::ClaudeCode, session, None);
    turn.prompts_sent = 1;
    turn.apply(&state, ExternalEngineEvent::CallStarted {
        call_id: "toolu_1".into(),
        tool_name: "Agent".into(),
        parameters: serde_json::json!({"description": "d", "prompt": "p", "run_in_background": false}),
        scope: None,
    });
    let child = turn.inline.child_of("toolu_1").unwrap();
    turn.apply(&state, ExternalEngineEvent::TaskStarted { call_id: "toolu_1".into(), task_id: Some("task_a".into()) });
    turn.apply(&state, ExternalEngineEvent::BackgroundTasks { task_ids: vec!["task_a".into()] });
    turn.apply(&state, ExternalEngineEvent::ScopedContent { scope: "toolu_1".into(), delta: "working".into() });
    turn.apply(&state, ExternalEngineEvent::TaskFinished {
        call_id: "toolu_1".into(),
        success: true,
        summary: Some("done".into()),
        status: Some("completed".into()),
    });
    turn.apply(&state, ExternalEngineEvent::BackgroundTasks { task_ids: Vec::new() });
    assert_eq!(turn.wakes_expected, 0, "a foreground agent is never woken");
    assert_eq!(turn.inline.child_of("toolu_1"), Some(child), "still awaiting its tool result");
    assert_eq!(state.db.get_session(&child).unwrap().unwrap().status, mahcode_core::SessionStatus::Running);

    turn.apply(&state, ExternalEngineEvent::CallFinished {
        call_id: "toolu_1".into(),
        output: "[Subagent hand-back] final report".into(),
        is_error: false,
        scope: None,
    });
    assert!(turn.inline.child_of("toolu_1").is_none());
    assert_eq!(state.db.get_session(&child).unwrap().unwrap().status, mahcode_core::SessionStatus::Completed);
    let output = card_result(&state, session, "toolu_1").0;
    let value: serde_json::Value = serde_json::from_str(&output).unwrap();
    assert_eq!(value["child_session_id"], child.to_string());
    assert_eq!(value["report"], "[Subagent hand-back] final report");
    assert_eq!(turn.wakes_expected, 0);
    assert!(turn.apply(&state, result()), "single prompt answered: done");
}

#[test]
fn background_task_list_finishes_a_child_whose_notification_was_lost() {
    let (state, _dir, session) = setup();
    let mut turn = TurnState::new(ExternalEngineKind::ClaudeCode, session, None);
    turn.prompts_sent = 1;
    launch_background(&state, &mut turn, "toolu_1", Some("task_a"));
    launch_background(&state, &mut turn, "toolu_2", Some("task_b"));
    let child = turn.inline.child_of("toolu_1").unwrap();
    assert!(!turn.apply(&state, result()));
    turn.apply(&state, ExternalEngineEvent::BackgroundTasks { task_ids: vec!["task_b".into()] });
    assert!(turn.inline.child_of("toolu_1").is_none(), "task_a left the live list");
    assert!(turn.inline.child_of("toolu_2").is_some());
    assert_eq!(state.db.get_session(&child).unwrap().unwrap().status, mahcode_core::SessionStatus::Completed);
    turn.apply(&state, ExternalEngineEvent::BackgroundTasks { task_ids: Vec::new() });
    assert!(!turn.inline.has_running());
    assert_eq!(turn.wakes_expected, 0, "the fallback does not wait for a wake");
}

#[test]
fn stalled_children_are_stopped_so_stdin_can_close() {
    let (state, _dir, session) = setup();
    let mut turn = TurnState::new(ExternalEngineKind::ClaudeCode, session, None);
    turn.child_stall_limit = Duration::from_secs(60);
    turn.prompts_sent = 1;
    launch_background(&state, &mut turn, "toolu_1", None);
    let child = turn.inline.child_of("toolu_1").unwrap();
    turn.apply(&state, result());
    turn.last_activity -= QUIET_CLOSE_AFTER;
    assert!(!turn.tick(&state), "below the stall limit the child keeps running");
    turn.last_activity -= Duration::from_secs(60);
    assert!(turn.tick(&state), "stalled: stop the children and close stdin");
    assert!(!turn.inline.has_running());
    let record = state.db.get_session(&child).unwrap().unwrap();
    assert_eq!(record.status, mahcode_core::SessionStatus::Faulted);
}

#[test]
fn recorded_claude_stream_closes_after_the_wake_result() {
    let (state, _dir, session) = setup();
    let mut turn = TurnState::new(ExternalEngineKind::ClaudeCode, session, None);
    turn.prompts_sent = 1;
    let recorded = include_str!("testdata/claude_subagent_stream.jsonl");
    let lines: Vec<&str> = recorded.lines().collect();
    let mut closed_at = None;
    for (index, line) in lines.iter().enumerate() {
        for event in crate::claude_stream::parse_claude_line(line) {
            if turn.apply(&state, event) && closed_at.is_none() {
                closed_at = Some(index);
            }
        }
    }
    assert_eq!(turn.wakes_expected, 1);
    let wake_result = lines.len() - 3;
    assert_eq!(closed_at, Some(wake_result), "stdin closes on the wake's result, before the EOF tail");
}

const AG_CHILD: &str = "b10fff4b-6432-4f89-8d2a-95a74d43b986";

/// An Antigravity turn (one prompt) whose tracker reads transcripts from
/// `dir`, with one `invoke_subagent` child launched. Returns the parent and
/// child transcript paths.
fn agy_turn_with_child(state: &AppState, dir: &TempDir, session: SessionId) -> (TurnState, std::path::PathBuf, std::path::PathBuf) {
    let mut turn = TurnState::new(ExternalEngineKind::Antigravity, session, None);
    turn.prompts_sent = 1;
    turn.tracker.set_brain_root(dir.path().join("brain"));
    let parent_log = dir.path().join("parent.jsonl");
    std::fs::write(&parent_log, "").unwrap();
    turn.tracker.watch_parent_at(parent_log.clone());
    let child_log = dir.path().join(format!("brain/{AG_CHILD}/.system_generated/logs/transcript_full.jsonl"));
    std::fs::create_dir_all(child_log.parent().unwrap()).unwrap();
    std::fs::write(&child_log, "").unwrap();
    let child = crate::external_stream::ExternalChild { conversation_id: Some(AG_CHILD.into()), ..Default::default() };
    turn.apply(state, ExternalEngineEvent::SubagentLaunched {
        step_index: 2,
        tool_name: "invoke_subagent".into(),
        children: vec![child],
        duration_seconds: None,
    });
    (turn, parent_log, child_log)
}

fn append_line(path: &std::path::Path, line: serde_json::Value) {
    use std::io::Write;
    let mut file = std::fs::OpenOptions::new().append(true).open(path).unwrap();
    writeln!(file, "{line}").unwrap();
}

fn ag_child_status(state: &AppState) -> mahcode_core::SessionStatus {
    let id = SessionId(uuid::Uuid::parse_str(AG_CHILD).unwrap());
    state.db.get_session(&id).unwrap().unwrap().status
}

#[test]
fn antigravity_result_keeps_stdin_open_while_its_subagent_runs() {
    let (state, dir, session) = setup();
    let (mut turn, parent_log, _) = agy_turn_with_child(&state, &dir, session);
    assert!(!turn.apply(&state, result()), "agy answered but its child still runs");
    turn.last_activity -= QUIET_CLOSE_AFTER;
    assert!(!turn.tick(&state), "no quiet close while the child runs");
    assert_eq!(ag_child_status(&state), mahcode_core::SessionStatus::Running);

    append_line(&parent_log, serde_json::json!({
        "step_index": 9,
        "type": "SYSTEM_MESSAGE",
        "content": format!("content=Subagent {AG_CHILD} has gone idle. This was the subagent's most recent response: BANANA"),
    }));
    assert!(!turn.tick(&state), "the child just finished: give agy time to self-wake");
    assert_eq!(ag_child_status(&state), mahcode_core::SessionStatus::Completed);
    assert_eq!(turn.wakes_expected, 0, "Antigravity children add no expected wake");
    turn.last_activity -= QUIET_CLOSE_AFTER;
    assert!(turn.tick(&state), "quiet after the child finished: close stdin");
}

#[test]
fn antigravity_wake_result_after_child_report_closes_stdin() {
    let (state, dir, session) = setup();
    let (mut turn, parent_log, _) = agy_turn_with_child(&state, &dir, session);
    assert!(!turn.apply(&state, result()));
    append_line(&parent_log, serde_json::json!({
        "step_index": 9,
        "type": "SYSTEM_MESSAGE",
        "content": format!("content=Subagent {AG_CHILD} has gone idle."),
    }));
    turn.apply(&state, ExternalEngineEvent::SystemMessage { step_index: 9 });
    assert!(turn.apply(&state, result()), "self-woken answer with no child left: close");
}

#[test]
fn stalled_antigravity_children_are_stopped_so_stdin_can_close() {
    let (state, dir, session) = setup();
    let (mut turn, _, _) = agy_turn_with_child(&state, &dir, session);
    turn.child_stall_limit = Duration::from_secs(60);
    turn.apply(&state, result());
    turn.last_activity -= Duration::from_secs(30);
    assert!(!turn.tick(&state), "below the stall limit the child keeps running");
    turn.last_activity -= Duration::from_secs(30);
    assert!(turn.tick(&state), "stalled: stop the child and close stdin");
    assert!(!turn.tracker.has_running());
    assert_eq!(ag_child_status(&state), mahcode_core::SessionStatus::Faulted);
}

#[test]
fn antigravity_child_transcript_growth_counts_as_activity() {
    let (state, dir, session) = setup();
    let (mut turn, _, child_log) = agy_turn_with_child(&state, &dir, session);
    turn.child_stall_limit = Duration::from_secs(60);
    turn.apply(&state, result());
    turn.last_activity -= Duration::from_secs(61);
    append_line(&child_log, serde_json::json!({"step_index": 3, "type": "PLANNER_RESPONSE", "content": "working"}));
    assert!(!turn.tick(&state), "the child is still writing its transcript");
    assert!(turn.last_activity.elapsed() < Duration::from_secs(1));
    assert_eq!(ag_child_status(&state), mahcode_core::SessionStatus::Running);
}

// Codex collab agents: children keyed by Codex thread id.
const CODEX_CHILD: &str = "019a6b1e-2f3c-7d4e-8a9b-0c1d2e3f4a5b";

fn codex_child_id() -> SessionId {
    SessionId(uuid::Uuid::parse_str(CODEX_CHILD).unwrap())
}

fn codex_spawn(state: &AppState, turn: &mut TurnState) {
    turn.apply(state, ExternalEngineEvent::CallStarted {
        call_id: "item_0".into(),
        tool_name: "Agent".into(),
        parameters: serde_json::json!({"description": "draft a plan", "prompt": "draft a plan"}),
        scope: None,
    });
    turn.apply(state, ExternalEngineEvent::CodexAgentSpawned {
        call_id: "item_0".into(),
        thread_ids: vec![CODEX_CHILD.into()],
        prompt: Some("draft a plan".into()),
        output: format!("Spawned Codex agent {CODEX_CHILD}"),
        is_error: false,
    });
}

fn codex_state(status: &str, message: Option<&str>) -> crate::external_stream::CodexAgentState {
    crate::external_stream::CodexAgentState {
        thread_id: CODEX_CHILD.into(),
        status: status.into(),
        message: message.map(str::to_string),
    }
}

fn completions(events: &[SystemEvent]) -> Vec<(bool, Option<String>)> {
    events
        .iter()
        .filter_map(|e| match e {
            SystemEvent::SubagentCompleted { child_session_id, success, summary, .. } if *child_session_id == codex_child_id() => {
                Some((*success, summary.clone()))
            }
            _ => None,
        })
        .collect()
}

fn card_result(state: &AppState, session: SessionId, call_id: &str) -> (String, bool) {
    let calls = state.db.list_tool_calls(&session).unwrap();
    let call = calls.iter().find(|c| c.id == call_id).expect("card stored");
    (call.result.clone().unwrap_or_default(), call.is_error)
}

fn child_status(state: &AppState) -> mahcode_core::SessionStatus {
    state.db.get_session(&codex_child_id()).unwrap().unwrap().status
}

#[test]
fn codex_spawn_starts_a_child_linked_to_its_card() {
    let (state, _dir, session) = setup();
    let mut rx = state.event_bus.subscribe();
    let mut turn = TurnState::new(ExternalEngineKind::Codex, session, None);
    turn.prompts_sent = 1;
    codex_spawn(&state, &mut turn);

    let card = &turn.accum.tool_calls[0];
    assert!(card.id.starts_with("codex-") && card.id.ends_with("-item_0"));
    let events: Vec<SystemEvent> = std::iter::from_fn(|| rx.try_recv().ok()).collect();
    let spawned: Vec<_> = events.iter().filter(|e| matches!(e, SystemEvent::SubagentSpawned { .. })).collect();
    assert_eq!(spawned.len(), 1, "one child per thread, none per call id");
    assert!(matches!(spawned[0], SystemEvent::SubagentSpawned { parent_session_id, child_session_id, call_id: Some(c), .. }
        if *parent_session_id == session && *child_session_id == codex_child_id() && c == &card.id));
    assert_eq!(child_status(&state), mahcode_core::SessionStatus::Running);
    let output: serde_json::Value = serde_json::from_str(&card_result(&state, session, &card.id).0).unwrap();
    assert_eq!(output["child_session_id"], CODEX_CHILD, "card links to the child session");
    assert_eq!(output["status"], "spawned");
}

#[test]
fn codex_wait_completion_finishes_the_child_with_its_message() {
    let (state, _dir, session) = setup();
    let mut turn = TurnState::new(ExternalEngineKind::Codex, session, None);
    turn.prompts_sent = 1;
    codex_spawn(&state, &mut turn);
    let mut rx = state.event_bus.subscribe();
    turn.apply(&state, ExternalEngineEvent::CodexAgentsUpdated { states: vec![codex_state("running", None)], closed: false });
    assert_eq!(child_status(&state), mahcode_core::SessionStatus::Running, "running is not terminal");

    turn.apply(&state, ExternalEngineEvent::CodexAgentsUpdated {
        states: vec![codex_state("completed", Some("PLAN READY"))],
        closed: false,
    });
    let events: Vec<SystemEvent> = std::iter::from_fn(|| rx.try_recv().ok()).collect();
    assert_eq!(completions(&events), [(true, Some("PLAN READY".to_string()))]);
    assert_eq!(child_status(&state), mahcode_core::SessionStatus::Completed);
    assert!(turn.apply(&state, result()), "no child left: done");
}

#[test]
fn codex_errored_agent_fails_its_child() {
    let (state, _dir, session) = setup();
    let mut turn = TurnState::new(ExternalEngineKind::Codex, session, None);
    codex_spawn(&state, &mut turn);
    let mut rx = state.event_bus.subscribe();
    turn.apply(&state, ExternalEngineEvent::CodexAgentsUpdated { states: vec![codex_state("errored", Some("boom"))], closed: false });
    let events: Vec<SystemEvent> = std::iter::from_fn(|| rx.try_recv().ok()).collect();
    assert_eq!(completions(&events), [(false, Some("boom".to_string()))]);
    assert_eq!(child_status(&state), mahcode_core::SessionStatus::Faulted);
}

#[test]
fn codex_close_of_a_running_agent_stops_it() {
    let (state, _dir, session) = setup();
    let mut turn = TurnState::new(ExternalEngineKind::Codex, session, None);
    codex_spawn(&state, &mut turn);
    let mut rx = state.event_bus.subscribe();
    turn.apply(&state, ExternalEngineEvent::CodexAgentsUpdated { states: vec![codex_state("running", None)], closed: true });
    let events: Vec<SystemEvent> = std::iter::from_fn(|| rx.try_recv().ok()).collect();
    assert!(matches!(completions(&events).as_slice(), [(false, Some(_))]));
}

#[test]
fn codex_child_running_at_exit_is_stopped_not_completed() {
    let (state, _dir, session) = setup();
    let mut turn = TurnState::new(ExternalEngineKind::Codex, session, None);
    turn.prompts_sent = 1;
    codex_spawn(&state, &mut turn);
    turn.apply(&state, result());
    let mut rx = state.event_bus.subscribe();
    // What the dispatcher does once the `codex exec` process exits: the
    // agent never reported, so it is stopped even though the turn succeeded.
    assert!(turn.turn_succeeded);
    turn.finish_children_at_exit(&state, turn.turn_succeeded);
    let events: Vec<SystemEvent> = std::iter::from_fn(|| rx.try_recv().ok()).collect();
    assert!(matches!(completions(&events).as_slice(), [(false, Some(reason))] if reason.contains("Codex process exited")));
    assert!(!turn.inline.has_running());
}

#[test]
fn codex_failed_spawn_finishes_the_card_without_a_child() {
    let (state, _dir, session) = setup();
    let mut turn = TurnState::new(ExternalEngineKind::Codex, session, None);
    turn.apply(&state, ExternalEngineEvent::CodexAgentSpawned {
        call_id: "item_0".into(),
        thread_ids: Vec::new(),
        prompt: Some("x".into()),
        output: "Codex could not spawn the agent.".into(),
        is_error: true,
    });
    let card = &turn.accum.tool_calls[0];
    assert_eq!(card.name, "Agent");
    assert_eq!(card_result(&state, session, &card.id), ("Codex could not spawn the agent.".to_string(), true));
    assert!(!turn.inline.has_running());
}

/// Answer prompt 1, launch a background agent, let it finish and start the
/// woken follow-up turn: every user prompt is already answered.
fn woken_turn(state: &AppState, session: SessionId) -> TurnState {
    let mut turn = TurnState::new(ExternalEngineKind::ClaudeCode, session, None);
    turn.prompts_sent = 1;
    turn.apply(state, ExternalEngineEvent::CallStarted {
        call_id: "toolu_a".into(),
        tool_name: "Agent".into(),
        parameters: serde_json::json!({"description": "d", "prompt": "p"}),
        scope: None,
    });
    turn.apply(state, ExternalEngineEvent::TaskStarted { call_id: "toolu_a".into(), task_id: None });
    turn.apply(state, ExternalEngineEvent::CallFinished {
        call_id: "toolu_a".into(),
        output: "Async agent launched successfully.".into(),
        is_error: false,
        scope: None,
    });
    assert!(!turn.apply(state, result()));
    turn.apply(state, ExternalEngineEvent::TaskFinished { call_id: "toolu_a".into(), success: true, summary: None, status: None });
    turn.apply(state, ExternalEngineEvent::ContentDelta { delta: "Agent done, running gates.".into() });
    turn
}

#[test]
fn long_tool_call_in_a_woken_turn_keeps_stdin_open() {
    let (state, _dir, session) = setup();
    let mut turn = woken_turn(&state, session);
    turn.apply(&state, ExternalEngineEvent::CallStarted {
        call_id: "toolu_bash".into(),
        tool_name: "Bash".into(),
        parameters: serde_json::json!({"command": "cargo test --workspace"}),
        scope: None,
    });
    turn.last_activity -= MID_TURN_QUIET_CLOSE + QUIET_CLOSE_AFTER;
    assert!(!turn.tick(&state), "a running tool call must never be cut off");

    turn.apply(&state, ExternalEngineEvent::CallFinished {
        call_id: "toolu_bash".into(),
        output: "ok".into(),
        is_error: false,
        scope: None,
    });
    turn.last_activity -= QUIET_CLOSE_AFTER;
    assert!(!turn.tick(&state), "mid-turn: waiting on the model is not a lost wake");
    assert!(turn.apply(&state, result()), "the woken turn answered: close stdin");
}

#[test]
fn mid_turn_silence_closes_only_after_the_long_limit() {
    let (state, _dir, session) = setup();
    let mut turn = woken_turn(&state, session);
    turn.last_activity -= QUIET_CLOSE_AFTER;
    assert!(!turn.tick(&state));
    turn.last_activity -= MID_TURN_QUIET_CLOSE;
    assert!(turn.tick(&state), "a hung woken turn still ends eventually");
}

#[test]
fn steer_during_a_long_tool_call_is_not_dropped() {
    let (state, _dir, session) = setup();
    let mut turn = woken_turn(&state, session);
    turn.apply(&state, ExternalEngineEvent::CallStarted {
        call_id: "toolu_bash".into(),
        tool_name: "Bash".into(),
        parameters: serde_json::json!({"command": "sleep 100"}),
        scope: None,
    });
    turn.note_prompt_sent();
    turn.last_activity -= MID_TURN_QUIET_CLOSE;
    assert!(!turn.tick(&state), "the steer is still owed an answer");
}

#[test]
fn codex_usage_uses_rollout_context_or_zero() {
    let usage = TokenUsage { input_tokens: 2_700_000, output_tokens: 10, cache_read_tokens: 2_600_000, ..Default::default() };
    let ctx = crate::codex_rollout::RolloutContext { context_tokens: 40_000, context_window: Some(272_000) };
    let fixed = codex_turn_usage(usage, Some(ctx));
    assert_eq!((fixed.input_tokens, fixed.output_tokens, fixed.cache_read_tokens), (40_000, 10, 40_000));
    assert_eq!(codex_turn_usage(usage, None).input_tokens, 0);
}

#[test]
fn antigravity_send_message_wakes_completed_child_across_turns() {
    let (state, dir, session) = setup();
    let (mut turn1, _, child_log) = agy_turn_with_child(&state, &dir, session);
    append_line(&child_log, serde_json::json!({
        "step_index": 1, "type": "PLANNER_RESPONSE", "status": "DONE", "content": "Iteration 1 done."
    }));
    turn1.tracker.poll(&state);
    assert!(!turn1.tracker.has_running());
    assert!(turn1.apply(&state, result()));
    let child_id = SessionId(uuid::Uuid::parse_str(AG_CHILD).unwrap());
    assert_eq!(ag_child_status(&state), mahcode_core::SessionStatus::Completed);

    // Resumed turn: parent calls send_message to wake the completed child.
    let mut turn2 = TurnState::new(ExternalEngineKind::Antigravity, session, Some("parent-conv".into()));
    turn2.prompts_sent = 1;
    turn2.tracker.set_brain_root(dir.path().join("brain"));
    turn2.apply(&state, ExternalEngineEvent::ToolStarted {
        step_index: 10,
        tool_name: "send_message".into(),
        parameters: serde_json::json!({ "Recipient": AG_CHILD, "Message": "Start Iteration 2" }),
    });
    assert_eq!(ag_child_status(&state), mahcode_core::SessionStatus::Running);
    turn2.apply(&state, ExternalEngineEvent::ToolCompleted {
        step_index: 10,
        tool_name: "send_message".into(),
        output: format!("Message sent to \"{AG_CHILD}\"."),
        duration_seconds: Some(0.2),
        parameters: None,
    });
    // Parent replies "Waiting..." and emits Result: stdin must stay open while woken child runs!
    assert!(!turn2.apply(&state, result()), "woken child must keep parent turn open");
    assert_eq!(ag_child_status(&state), mahcode_core::SessionStatus::Running);

    append_line(&child_log, serde_json::json!({
        "step_index": 2, "type": "SYSTEM_MESSAGE", "content": "[Message] sender=parent-conv content=Start Iteration 2"
    }));
    append_line(&child_log, serde_json::json!({
        "step_index": 3, "type": "PLANNER_RESPONSE", "status": "DONE", "content": "Iteration 2 done."
    }));
    turn2.tracker.poll(&state);
    assert_eq!(ag_child_status(&state), mahcode_core::SessionStatus::Completed);
    assert!(turn2.done());
    assert_eq!(state.db.get_session(&child_id).unwrap().unwrap().status, mahcode_core::SessionStatus::Completed);
}

#[test]
fn antigravity_failed_send_message_reverts_optimistic_wake() {
    let (state, dir, session) = setup();
    let (mut turn, _, child_log) = agy_turn_with_child(&state, &dir, session);
    append_line(&child_log, serde_json::json!({
        "step_index": 1, "type": "PLANNER_RESPONSE", "status": "DONE", "content": "Done."
    }));
    turn.tracker.poll(&state);
    assert_eq!(ag_child_status(&state), mahcode_core::SessionStatus::Completed);

    turn.apply(&state, ExternalEngineEvent::ToolStarted {
        step_index: 11,
        tool_name: "send_message".into(),
        parameters: serde_json::json!({ "Recipient": AG_CHILD, "Message": "ping" }),
    });
    assert_eq!(ag_child_status(&state), mahcode_core::SessionStatus::Running);

    turn.apply(&state, ExternalEngineEvent::ToolFailed {
        step_index: 11,
        tool_name: "send_message".into(),
        error: "delivery failed".into(),
    });
    assert_eq!(ag_child_status(&state), mahcode_core::SessionStatus::Completed);
    assert!(!turn.tracker.has_running());
}

fn interrupted_result() -> ExternalEngineEvent {
    ExternalEngineEvent::Result { response: String::new(), status: "ERROR".into(), usage: None }
}

#[test]
fn interrupt_during_a_tool_call_is_not_a_failure_and_waits_for_the_steer() {
    let (state, _dir, session) = setup();
    let mut turn = TurnState::new(ExternalEngineKind::ClaudeCode, session, None);
    turn.prompts_sent = 1;
    turn.apply(&state, ExternalEngineEvent::CallStarted {
        call_id: "toolu_bash".into(),
        tool_name: "Bash".into(),
        parameters: serde_json::json!({"command": "cargo test"}),
        scope: None,
    });
    turn.note_interrupt_sent();
    turn.note_prompt_sent();
    let mut rx = state.event_bus.subscribe();
    assert!(!turn.apply(&state, interrupted_result()), "the steer is still owed an answer");
    while let Ok(event) = rx.try_recv() {
        assert!(!matches!(event, SystemEvent::TurnCompleted { .. }), "the user's turn is not over");
    }
    assert_eq!(turn.last_error, None, "a stopped turn is not an error");
    turn.last_activity -= STEER_MERGE_GRACE;
    assert!(!turn.tick(&state), "no merge grace: Claude answers the steer next");
    turn.apply(&state, ExternalEngineEvent::ContentDelta { delta: "4".into() });
    assert!(turn.apply(&state, result()), "the steer's answer ends the turn");
    assert!(turn.turn_succeeded);
}

#[test]
fn interrupt_while_idle_expects_no_extra_result() {
    let (state, _dir, session) = setup();
    let mut turn = TurnState::new(ExternalEngineKind::ClaudeCode, session, None);
    turn.prompts_sent = 1;
    turn.apply(&state, result());
    turn.note_interrupt_sent();
    turn.note_prompt_sent();
    let failed = ExternalEngineEvent::Result { response: "API Error: overloaded".into(), status: "ERROR".into(), usage: None };
    assert!(turn.apply(&state, failed), "the steer's own result closes the turn");
    assert_eq!(turn.last_error.as_deref(), Some("API Error: overloaded"), "a real failure is still reported");
}

#[test]
fn only_polling_waits_count_as_interruptible() {
    let (state, _dir, session) = setup();
    let mut turn = TurnState::new(ExternalEngineKind::ClaudeCode, session, None);
    turn.prompts_sent = 1;
    assert!(!turn.only_waiting(), "nothing running");
    let bash = |id: &str, command: &str| ExternalEngineEvent::CallStarted {
        call_id: id.into(),
        tool_name: "Bash".into(),
        parameters: serde_json::json!({"command": command}),
        scope: None,
    };
    turn.apply(&state, bash("toolu_wait", "until grep -q done run.log; do sleep 10; done"));
    assert!(turn.only_waiting());
    turn.apply(&state, bash("toolu_test", "cargo test --workspace"));
    assert!(!turn.only_waiting(), "tests are running alongside the wait");
    turn.apply(&state, ExternalEngineEvent::CallFinished { call_id: "toolu_wait".into(), output: String::new(), is_error: false, scope: None });
    assert!(!turn.only_waiting(), "cargo test is real work");
}

#[test]
fn live_background_tasks_keep_stdin_open() {
    let (state, _dir, session) = setup();
    let mut turn = TurnState::new(ExternalEngineKind::ClaudeCode, session, None);
    turn.prompts_sent = 1;
    turn.apply(&state, ExternalEngineEvent::BackgroundTasks { task_ids: vec!["bshell1".into()] });
    assert!(!turn.apply(&state, result()), "the CLI outlives EOF until its tasks end");
    turn.last_activity -= QUIET_CLOSE_AFTER;
    assert!(!turn.tick(&state), "no quiet close while a task runs");
    turn.apply(&state, ExternalEngineEvent::BackgroundTasks { task_ids: Vec::new() });
    assert!(turn.apply(&state, result()), "the wake result closes stdin");
}

#[path = "external_result_reply_tests.rs"]
mod result_reply;
