use std::sync::Arc;

use chrono::Utc;
use mahcode_core::{EventBus, Role, Session, SessionStatus};
use tempfile::TempDir;

use super::*;
use crate::db::{Database, ProjectRecord};

fn setup() -> (AppState, EventBus, TempDir, SessionId) {
    let dir = TempDir::new().unwrap();
    let event_bus = EventBus::default();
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
        event_bus: event_bus.clone(),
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
    let parent = state.db.insert_session(&Session::new("claude-code", "p", None)).unwrap();
    (state, event_bus, dir, parent)
}

fn input() -> serde_json::Value {
    serde_json::json!({"description": "Reply BANANA", "prompt": "Reply with BANANA", "subagent_type": "general-purpose"})
}

#[test]
fn foreground_child_finishes_with_its_tool_result() {
    let (state, bus, _dir, parent) = setup();
    let mut rx = bus.subscribe();
    let mut inline = InlineSubagents::new(parent);
    let child = inline.spawn(&state, "toolu_1", &input(), None);
    assert_eq!(inline.spawn(&state, "toolu_1", &input(), None), child, "idempotent");

    let record = state.db.get_session(&child).unwrap().unwrap();
    assert_eq!(record.parent_session_id, Some(parent));
    assert_eq!(record.title.as_deref(), Some("Reply BANANA"));
    assert_eq!(record.agent, "general-purpose");

    inline.content(&state, "toolu_1", "Working".into(), false);
    inline.tool_started(&state, "toolu_1", "toolu_c1".into(), "Read".into(), serde_json::json!({"file_path": "a"}));
    inline.tool_finished(&state, "toolu_1", "toolu_c1".into(), "contents".into(), false);
    inline.content(&state, "toolu_1", "BANANA".into(), false);

    let output = inline.spawn_result(&state, "toolu_1", "BANANA", false).unwrap();
    let value: serde_json::Value = serde_json::from_str(&output).unwrap();
    assert_eq!(value["child_session_id"], child.to_string());
    assert_eq!(value["report"], "BANANA");
    assert!(!inline.has_running());

    assert_eq!(state.db.get_session(&child).unwrap().unwrap().status, SessionStatus::Completed);
    let messages = state.db.list_messages(&child).unwrap();
    let roles: Vec<Role> = messages.iter().map(|m| m.role).collect();
    assert_eq!(roles, [Role::User, Role::Assistant, Role::Assistant]);
    assert_eq!(messages[1].content, "Working");
    assert_eq!(messages[1].tool_calls[0].result.as_deref(), Some("contents"));
    assert_eq!(messages[2].content, "BANANA");

    let events: Vec<SystemEvent> = std::iter::from_fn(|| rx.try_recv().ok()).collect();
    assert!(events.iter().any(|e| matches!(e, SystemEvent::SubagentSpawned { call_id: Some(c), .. } if c == "toolu_1")));
    assert!(events.iter().any(|e| matches!(e, SystemEvent::TokenDelta { session_id, .. } if *session_id == child)));
    assert!(events.iter().any(|e| matches!(e, SystemEvent::SubagentCompleted { success: true, summary: Some(s), .. } if s == "BANANA")));
}

#[test]
fn background_child_waits_for_task_notification() {
    let (state, _bus, _dir, parent) = setup();
    let mut inline = InlineSubagents::new(parent);
    let child = inline.spawn(&state, "toolu_1", &input(), None);
    let receipt = inline
        .spawn_result(&state, "toolu_1", "Async agent launched successfully.\nagentId: a1", false)
        .unwrap();
    assert!(receipt.contains(&child.to_string()));
    assert!(inline.has_running(), "async launch keeps the child running");
    assert_eq!(state.db.get_session(&child).unwrap().unwrap().status, SessionStatus::Running);

    inline.finish(&state, "toolu_1", true, Some("BANANA".into()));
    assert!(!inline.has_running());
    assert_eq!(state.db.get_session(&child).unwrap().unwrap().status, SessionStatus::Completed);
}

#[test]
fn unknown_scopes_and_cancel() {
    let (state, _bus, _dir, parent) = setup();
    let mut inline = InlineSubagents::new(parent);
    inline.content(&state, "nope", "x".into(), false);
    assert!(inline.spawn_result(&state, "nope", "x", false).is_none());

    let child = inline.spawn(&state, "toolu_1", &input(), None);
    inline.spawn_result(&state, "toolu_1", "Async agent launched", false);
    inline.finish_all(&state, false, Some("Stopped"));
    assert_eq!(state.db.get_session(&child).unwrap().unwrap().status, SessionStatus::Faulted);
}

#[test]
fn nested_agent_becomes_a_grandchild_session() {
    let (state, bus, _dir, parent) = setup();
    let mut rx = bus.subscribe();
    let mut inline = InlineSubagents::new(parent);
    let child = inline.spawn(&state, "toolu_1", &input(), None);
    inline.tool_started(&state, "toolu_1", "toolu_2".into(), "Agent".into(), serde_json::json!({"description": "Nested", "prompt": "go"}));
    let grandchild = inline.child_of("toolu_2").expect("nested call spawns a grandchild");
    assert_eq!(state.db.get_session(&grandchild).unwrap().unwrap().parent_session_id, Some(child));

    inline.content(&state, "toolu_2", "deep".into(), false);
    inline.tool_finished(&state, "toolu_1", "toolu_2".into(), "nested report".into(), false);
    assert!(inline.child_of("toolu_2").is_none(), "nested foreground result finishes the grandchild");
    assert!(inline.has_running(), "the child itself still runs");
    assert_eq!(state.db.get_session(&grandchild).unwrap().unwrap().status, SessionStatus::Completed);
    assert!(state.db.list_messages(&grandchild).unwrap().iter().any(|m| m.content == "deep"));

    inline.spawn_result(&state, "toolu_1", "outer report", false);
    let card = state.db.list_messages(&child).unwrap().into_iter().flat_map(|m| m.tool_calls).find(|c| c.id == "toolu_2").unwrap();
    let output: serde_json::Value = serde_json::from_str(card.result.as_deref().unwrap()).unwrap();
    assert_eq!(output["child_session_id"], grandchild.to_string());
    assert_eq!(output["report"], "nested report");

    let events: Vec<SystemEvent> = std::iter::from_fn(|| rx.try_recv().ok()).collect();
    assert!(events.iter().any(|e| matches!(e, SystemEvent::SubagentCompleted { parent_session_id, child_session_id, .. }
        if *parent_session_id == child && *child_session_id == grandchild)));
}

#[test]
fn running_grandchild_keeps_the_turn_open_and_is_closed_by_finish_all() {
    let (state, _bus, _dir, parent) = setup();
    let mut inline = InlineSubagents::new(parent);
    inline.spawn(&state, "toolu_1", &input(), None);
    inline.tool_started(&state, "toolu_1", "toolu_2".into(), "Task".into(), serde_json::json!({}));
    let grandchild = inline.child_of("toolu_2").unwrap();
    inline.spawn_result(&state, "toolu_1", "outer report", false);
    assert!(inline.has_running(), "grandchild still running");
    inline.spawn_result(&state, "toolu_2", "Async agent launched", false);
    assert!(!inline.is_background_root_child("toolu_2"), "a nested wake belongs to the child, not the session");
    inline.finish_all(&state, false, Some("Stopped"));
    assert!(!inline.has_running());
    assert_eq!(state.db.get_session(&grandchild).unwrap().unwrap().status, SessionStatus::Faulted);
}

#[test]
fn run_in_background_input_marks_the_child_and_task_ids_do_not() {
    let (state, _bus, _dir, parent) = setup();
    let mut inline = InlineSubagents::new(parent);
    inline.spawn(&state, "toolu_fg", &input(), None);
    inline.set_task_id("toolu_fg", Some("task_fg".into()));
    assert!(!inline.is_background("toolu_fg"), "a task id alone does not make a child background");
    inline.reconcile_background(&state, &[]);
    assert!(inline.child_of("toolu_fg").is_some(), "foreground children are not reconciled away");

    let mut bg = input();
    bg["run_in_background"] = serde_json::json!(true);
    inline.spawn(&state, "toolu_bg", &bg, None);
    assert!(inline.is_background("toolu_bg"));
}
