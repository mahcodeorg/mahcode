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
fn idle_notice_yields_typed_idle_notice() {
    let content = format!(
        "<SYSTEM_MESSAGE>\n[Message] timestamp=x sender=system priority=MESSAGE_PRIORITY_HIGH content=Subagent {CHILD} has gone idle. This was the subagent's most recent response: BANANA\n</SYSTEM_MESSAGE>"
    );
    assert_eq!(
        parse_parent_notices(&content),
        vec![ParentNotice::Idle { id: CHILD.to_string(), summary: "BANANA".to_string() }]
    );
    assert!(parse_parent_notices("Task id \"x/task-1\" finished with result").is_empty());
    assert!(parse_parent_notices("Subagent not-a-uuid has gone idle.").is_empty());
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
fn message_notice_is_typed_separately_from_idle() {
    let content = format!(
        "<SYSTEM_MESSAGE>\n[Message] timestamp=t sender={CHILD} priority=MESSAGE_PRIORITY_HIGH content=Half done.\n[Message] timestamp=t sender=system content=Subagent {CHILD} has gone idle. This was the subagent's most recent response: All done.\n</SYSTEM_MESSAGE>"
    );
    assert_eq!(
        parse_parent_notices(&content),
        vec![
            ParentNotice::Idle { id: CHILD.to_string(), summary: "All done.".to_string() },
            ParentNotice::Message { id: CHILD.to_string(), content: "Half done.".to_string() },
        ]
    );
}

/// A tracker watching a temp parent transcript, with one registered child
/// whose own transcript lives under the same temp brain directory.
fn tracker_with_child(state: &AppState, dir: &TempDir) -> (ExternalSubagentTracker, std::path::PathBuf, std::path::PathBuf) {
    let parent = parent_session(state);
    let parent_log = dir.path().join("parent.jsonl");
    std::fs::write(&parent_log, "{\"step_index\":0,\"type\":\"USER_INPUT\",\"content\":\"go\"}\n").unwrap();
    let mut tracker = ExternalSubagentTracker::new(ExternalEngineKind::Antigravity, parent);
    tracker.set_brain_root(dir.path().join("brain"));
    tracker.watch_parent_at(parent_log.clone());
    let child_log = dir.path().join(format!("brain/{CHILD}/.system_generated/logs/transcript_full.jsonl"));
    std::fs::create_dir_all(child_log.parent().unwrap()).unwrap();
    std::fs::write(&child_log, "").unwrap();
    tracker.register(state, "call", &[ExternalChild { conversation_id: Some(CHILD.into()), ..Default::default() }], None);
    (tracker, parent_log, child_log)
}

fn append(path: &std::path::Path, line: &serde_json::Value) {
    let mut file = std::fs::OpenOptions::new().append(true).open(path).unwrap();
    writeln!(file, "{line}").unwrap();
}

fn child_message(text: &str) -> serde_json::Value {
    serde_json::json!({
        "step_index": 8,
        "type": "SYSTEM_MESSAGE",
        "content": format!("<SYSTEM_MESSAGE>\n[Message] timestamp=2026-11-20T10:38:50Z sender={CHILD} priority=MESSAGE_PRIORITY_HIGH content={text}\n</SYSTEM_MESSAGE>"),
    })
}

fn child_step(idx: usize) -> serde_json::Value {
    serde_json::json!({"step_index": idx, "type": "PLANNER_RESPONSE", "content": "still working"})
}

/// Pretend the child's last message and transcript growth are `by` old.
fn backdate(tracker: &mut ExternalSubagentTracker, by: std::time::Duration) {
    for child in tracker.running.values_mut() {
        child.message_at = child.message_at.map(|at| at - by);
        child.last_growth -= by;
    }
}

fn child_id() -> SessionId {
    SessionId(uuid::Uuid::parse_str(CHILD).unwrap())
}

#[test]
fn message_alone_keeps_the_child_running() {
    let (state, _bus, dir) = test_state();
    let (mut tracker, parent_log, _) = tracker_with_child(&state, &dir);
    append(&parent_log, &child_message("Frontend updated."));
    assert!(tracker.poll(&state), "parent transcript grew");
    assert!(tracker.has_running(), "a progress message does not end the child");
    assert_eq!(state.db.get_session(&child_id()).unwrap().unwrap().status, SessionStatus::Running);
}

#[test]
fn message_then_settled_silence_completes_child_with_summary() {
    let (state, bus, dir) = test_state();
    let (mut tracker, parent_log, _) = tracker_with_child(&state, &dir);
    let mut rx = bus.subscribe();
    append(&parent_log, &child_message("Frontend updated."));
    tracker.poll(&state);
    backdate(&mut tracker, MESSAGE_SETTLE);
    assert!(!tracker.poll(&state), "nothing new was read");
    assert!(!tracker.has_running());

    assert_eq!(state.db.get_session(&child_id()).unwrap().unwrap().status, SessionStatus::Completed);
    assert!(drain(&mut rx).iter().any(|e| matches!(e,
        SystemEvent::SubagentCompleted { child_session_id, success: true, summary: Some(s), .. }
            if *child_session_id == child_id() && s == "Frontend updated.")));
}

#[test]
fn message_then_more_child_activity_keeps_it_running() {
    let (state, _bus, dir) = test_state();
    let (mut tracker, parent_log, child_log) = tracker_with_child(&state, &dir);
    append(&parent_log, &child_message("Step 1 of 3 done."));
    tracker.poll(&state);
    backdate(&mut tracker, MESSAGE_SETTLE);
    append(&child_log, &child_step(9));
    assert!(tracker.poll(&state), "child transcript growth is reported");
    assert!(tracker.has_running(), "the child kept working after its message");
}

#[test]
fn message_then_long_tool_run_keeps_it_running_until_the_result() {
    let (state, _bus, dir) = test_state();
    let (mut tracker, parent_log, child_log) = tracker_with_child(&state, &dir);
    append(&child_log, &serde_json::json!({
        "step_index": 9, "type": "PLANNER_RESPONSE", "content": "Building",
        "tool_calls": [{"name": "run_command", "args": {"CommandLine": "cargo build"}}],
    }));
    append(&parent_log, &child_message("Step 1 of 2 done, building now."));
    tracker.poll(&state);
    backdate(&mut tracker, MESSAGE_SETTLE);
    tracker.poll(&state);
    assert!(tracker.has_running(), "a silent tool run is not the end of the child's work");

    append(&child_log, &serde_json::json!({"step_index": 10, "type": "GENERIC", "content": "ok"}));
    tracker.poll(&state);
    backdate(&mut tracker, MESSAGE_SETTLE);
    tracker.poll(&state);
    assert!(!tracker.has_running(), "settles once the tool result is in and the child is quiet");
}

#[test]
fn idle_notice_without_response_falls_back_to_last_message() {
    let (state, bus, dir) = test_state();
    let (mut tracker, parent_log, _) = tracker_with_child(&state, &dir);
    let mut rx = bus.subscribe();
    append(&parent_log, &child_message("Report: 3 bugs fixed."));
    let idle = serde_json::json!({
        "step_index": 9,
        "type": "SYSTEM_MESSAGE",
        "content": format!("content=Subagent {CHILD} has gone idle.\n</SYSTEM_MESSAGE>"),
    });
    append(&parent_log, &idle);
    tracker.poll(&state);
    assert!(!tracker.has_running(), "an idle notice completes the child at once");
    assert!(drain(&mut rx).iter().any(|e| matches!(e,
        SystemEvent::SubagentCompleted { success: true, summary: Some(s), .. } if s == "Report: 3 bugs fixed.")));
}

#[test]
fn finish_all_keeps_the_last_message_as_summary() {
    let (state, bus, dir) = test_state();
    let (mut tracker, parent_log, _) = tracker_with_child(&state, &dir);
    let mut rx = bus.subscribe();
    append(&parent_log, &child_message("Partial result."));
    tracker.finish_all(&state, true, None);
    assert!(drain(&mut rx).iter().any(|e| matches!(e,
        SystemEvent::SubagentCompleted { success: true, summary: Some(s), .. } if s == "Partial result.")));
}
