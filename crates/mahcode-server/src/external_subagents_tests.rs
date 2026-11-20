use std::io::Write;
use std::sync::Arc;

use chrono::Utc;
use mahcode_core::{EventBus, Session, SessionId, SessionStatus, SystemEvent};
use tempfile::TempDir;

use super::*;
use crate::db::{Database, ProjectRecord};
use crate::external_stream::ExternalChild;

const CHILD: &str = "b10fff4b-6432-4f89-8d2a-95a74d43b986";

fn test_state() -> (AppState, EventBus, TempDir) {
    let dir = TempDir::new().unwrap();
    let event_bus = EventBus::default();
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
        event_bus: event_bus.clone(),
        relay: Default::default(),
        web_provider: Arc::new(crate::web_provider::WebProvider::unavailable_for_tests()),
        antigravity_quota: crate::antigravity_quota::AntigravityQuotaCache::new(),
        opencode_quota: crate::opencode_quota::OpenCodeQuotaCache::new(),
        processes: crate::process_registry::ProcessRegistry::in_memory_for_tests(),
        terminals: std::sync::Arc::new(crate::terminals::TerminalRegistry::in_memory_for_tests()),
    };
    (state, event_bus, dir)
}

fn parent_session(state: &AppState) -> SessionId {
    state
        .db
        .insert_project(&ProjectRecord {
            id: "p".into(),
            path: "/tmp".into(),
            name: "p".into(),
            created_at: Utc::now(),
        })
        .unwrap();
    let session = Session::new("antigravity", "p", None);
    state.db.insert_session(&session).unwrap()
}

fn drain(rx: &mut tokio::sync::broadcast::Receiver<SystemEvent>) -> Vec<SystemEvent> {
    let mut events = Vec::new();
    while let Ok(event) = rx.try_recv() {
        events.push(event);
    }
    events
}

#[test]
fn idle_notice_yields_child_and_summary() {
    let content = format!(
        "<SYSTEM_MESSAGE>\n[Message] timestamp=x sender=system priority=MESSAGE_PRIORITY_HIGH content=Subagent {CHILD} has gone idle. This was the subagent's most recent response: BANANA\n</SYSTEM_MESSAGE>"
    );
    assert_eq!(parse_idle_notice(&content), vec![(CHILD.to_string(), "BANANA".to_string())]);
    assert!(parse_idle_notice("Task id \"x/task-1\" finished with result").is_empty());
    assert!(parse_idle_notice("Subagent not-a-uuid has gone idle.").is_empty());
}

#[test]
fn tail_returns_only_complete_new_lines() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("t.jsonl");
    std::fs::write(&path, "old\n").unwrap();
    let mut tail = TranscriptTail::at_end(Some(path.clone()));
    assert!(tail.read_new_lines().is_empty());

    let mut file = std::fs::OpenOptions::new().append(true).open(&path).unwrap();
    write!(file, "one\ntw").unwrap();
    assert_eq!(tail.read_new_lines(), vec!["one".to_string()]);
    writeln!(file, "o").unwrap();
    assert_eq!(tail.read_new_lines(), vec!["two".to_string()]);

    let mut missing = TranscriptTail::new(Some(dir.path().join("missing.jsonl")));
    assert!(missing.read_new_lines().is_empty());
}

#[test]
fn child_steps_become_live_tool_events() {
    let child = SessionId::new();
    let mut message_id = mahcode_core::MessageId::new();
    let planner: TranscriptStep = serde_json::from_str(
        r#"{"step_index":5,"type":"PLANNER_RESPONSE","content":"Working","tool_calls":[{"name":"run_command","args":{"CommandLine":"ls"}},{"name":"read_file","args":{}}]}"#,
    )
    .unwrap();
    let events = child_step_events(ExternalEngineKind::Antigravity, child, CHILD, &planner, &mut message_id);
    let ids: Vec<String> = events
        .iter()
        .filter_map(|e| match e {
            SystemEvent::ToolStarted { call_id, .. } => Some(call_id.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(ids, vec!["agy-b10fff4b-6", "agy-b10fff4b-7"]);
    assert!(matches!(events[0], SystemEvent::TokenDelta { ref delta, .. } if delta == "Working"));

    let generic: TranscriptStep =
        serde_json::from_str(r#"{"step_index":7,"type":"GENERIC","status":"ERROR","content":"boom"}"#).unwrap();
    let events = child_step_events(ExternalEngineKind::Antigravity, child, CHILD, &generic, &mut message_id);
    assert!(matches!(
        &events[..],
        [SystemEvent::ToolCompleted { call_id, is_error: true, .. }] if call_id == "agy-b10fff4b-7"
    ));

    let background: TranscriptStep =
        serde_json::from_str(r#"{"step_index":8,"type":"GENERIC","status":"RUNNING","content":"bg task"}"#).unwrap();
    let events = child_step_events(ExternalEngineKind::Antigravity, child, CHILD, &background, &mut message_id);
    assert!(matches!(&events[..], [SystemEvent::ToolCompleted { is_error: false, .. }]));
}

#[test]
fn register_creates_running_child_session_and_announces_it() {
    let (state, bus, _dir) = test_state();
    let parent = parent_session(&state);
    let mut rx = bus.subscribe();
    let mut tracker = ExternalSubagentTracker::new(ExternalEngineKind::Antigravity, parent);
    let child = ExternalChild {
        conversation_id: Some(CHILD.into()),
        role: Some("Echo tester".into()),
        type_name: Some("general".into()),
        prompt: Some("Reply BANANA".into()),
    };
    tracker.register(&state, "agy-f81bedb5-6", &[child.clone(), ExternalChild::default()], None);
    // Duplicate registration is ignored.
    tracker.register(&state, "agy-f81bedb5-6", &[child], None);
    assert!(tracker.has_running());

    let child_id = SessionId(uuid::Uuid::parse_str(CHILD).unwrap());
    let record = state.db.get_session(&child_id).unwrap().expect("child persisted");
    assert_eq!(record.parent_session_id, Some(parent));
    assert_eq!(record.status, SessionStatus::Running);
    assert_eq!(record.title.as_deref(), Some("Echo tester"));
    assert_eq!(record.opencode_session_id.as_deref(), Some(format!("agy:{CHILD}").as_str()));
    let messages = state.db.list_messages(&child_id).unwrap();
    assert_eq!(messages[0].content, "Reply BANANA");
    assert_eq!(state.db.list_descendant_session_ids(&parent).unwrap(), vec![child_id]);

    let events = drain(&mut rx);
    assert!(events.iter().any(|e| matches!(e,
        SystemEvent::SubagentSpawned { child_session_id, call_id: Some(call), agent, .. }
            if *child_session_id == child_id && call == "agy-f81bedb5-6" && agent == "Echo tester")));
    assert_eq!(
        events.iter().filter(|e| matches!(e, SystemEvent::SubagentSpawned { .. })).count(),
        1
    );
    assert!(events.iter().any(|e| matches!(e,
        SystemEvent::SessionStatusChanged { session_id, status: SessionStatus::Running } if *session_id == child_id)));
}

#[test]
fn idle_notice_in_parent_transcript_completes_child() {
    let (state, bus, dir) = test_state();
    let parent = parent_session(&state);
    let parent_log = dir.path().join("parent.jsonl");
    std::fs::write(&parent_log, "{\"step_index\":0,\"type\":\"USER_INPUT\",\"content\":\"go\"}\n").unwrap();

    let mut tracker = ExternalSubagentTracker::new(ExternalEngineKind::Antigravity, parent);
    tracker.watch_parent_at(parent_log.clone());
    let child = ExternalChild { conversation_id: Some(CHILD.into()), ..Default::default() };
    tracker.register(&state, "call", &[child], None);
    let mut rx = bus.subscribe();

    tracker.poll(&state);
    assert!(tracker.has_running());

    let notice = serde_json::json!({
        "step_index": 8,
        "type": "SYSTEM_MESSAGE",
        "content": format!("content=Subagent {CHILD} has gone idle. This was the subagent's most recent response: BANANA\n</SYSTEM_MESSAGE>"),
    });
    let mut file = std::fs::OpenOptions::new().append(true).open(&parent_log).unwrap();
    writeln!(file, "{notice}").unwrap();
    tracker.poll(&state);
    assert!(!tracker.has_running());

    let child_id = SessionId(uuid::Uuid::parse_str(CHILD).unwrap());
    assert_eq!(state.db.get_session(&child_id).unwrap().unwrap().status, SessionStatus::Completed);
    let events = drain(&mut rx);
    assert!(events.iter().any(|e| matches!(e,
        SystemEvent::SubagentCompleted { child_session_id, success: true, summary: Some(s), .. }
            if *child_session_id == child_id && s == "BANANA")));
}

#[test]
fn finish_all_stops_remaining_children_as_failed() {
    let (state, bus, _dir) = test_state();
    let parent = parent_session(&state);
    let mut tracker = ExternalSubagentTracker::new(ExternalEngineKind::Antigravity, parent);
    tracker.register(&state, "call", &[ExternalChild { conversation_id: Some(CHILD.into()), ..Default::default() }], None);
    let mut rx = bus.subscribe();

    tracker.finish_all(&state, false, Some("Stopped"));
    assert!(!tracker.has_running());
    let child_id = SessionId(uuid::Uuid::parse_str(CHILD).unwrap());
    assert_eq!(state.db.get_session(&child_id).unwrap().unwrap().status, SessionStatus::Faulted);
    assert!(drain(&mut rx).iter().any(|e| matches!(e,
        SystemEvent::SubagentCompleted { success: false, .. })));
}

#[test]
fn message_sender_notice_in_parent_transcript_completes_child() {
    let (state, bus, dir) = test_state();
    let parent = parent_session(&state);
    let parent_log = dir.path().join("parent.jsonl");
    std::fs::write(&parent_log, "{\"step_index\":0,\"type\":\"USER_INPUT\",\"content\":\"go\"}\n").unwrap();

    let mut tracker = ExternalSubagentTracker::new(ExternalEngineKind::Antigravity, parent);
    tracker.watch_parent_at(parent_log.clone());
    let child = ExternalChild { conversation_id: Some(CHILD.into()), ..Default::default() };
    tracker.register(&state, "call", &[child], None);
    let mut rx = bus.subscribe();

    let notice = serde_json::json!({
        "step_index": 8,
        "type": "SYSTEM_MESSAGE",
        "content": format!("<SYSTEM_MESSAGE>\n[Message] timestamp=2026-11-20T10:38:50Z sender={CHILD} priority=MESSAGE_PRIORITY_HIGH content=Frontend updated.\n</SYSTEM_MESSAGE>"),
    });
    let mut file = std::fs::OpenOptions::new().append(true).open(&parent_log).unwrap();
    writeln!(file, "{notice}").unwrap();
    tracker.poll(&state);
    assert!(!tracker.has_running());

    let child_id = SessionId(uuid::Uuid::parse_str(CHILD).unwrap());
    assert_eq!(state.db.get_session(&child_id).unwrap().unwrap().status, SessionStatus::Completed);
    let events = drain(&mut rx);
    assert!(events.iter().any(|e| matches!(e,
        SystemEvent::SubagentCompleted { child_session_id, success: true, summary: Some(s), .. }
            if *child_session_id == child_id && s == "Frontend updated.")));
}
