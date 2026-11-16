//! End-to-end Claude Code dispatch against a fake `claude` replaying a real
//! recorded `--output-format stream-json` session with a background `Agent`.

use std::os::unix::fs::PermissionsExt;
use std::sync::Arc;
use std::time::Duration;

use chrono::Utc;
use mahcode_core::{EventBus, Role, Session, SessionId, SessionStatus, SystemEvent};
use tempfile::TempDir;

use super::*;
use crate::db::{Database, ProjectRecord};

const RECORDED: &str = include_str!("testdata/claude_subagent_stream.jsonl");
const CLAUDE_SESSION: &str = "3289fa83-927d-45a1-bbc7-442b46050c96";

fn test_state(dir: &TempDir) -> (AppState, EventBus) {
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
        processes: crate::process_registry::ProcessRegistry::in_memory_for_tests(),
    };
    (state, event_bus)
}

/// Fake `claude`: logs argv and the prompt, replays the session (including the
/// automatic follow-up turn), then emits the closing lines only after stdin
/// EOF — like the real CLI.
fn fake_claude(dir: &TempDir) -> std::path::PathBuf {
    let lines: Vec<&str> = RECORDED.lines().collect();
    let (body, tail) = lines.split_at(lines.len() - 2);
    std::fs::write(dir.path().join("body.jsonl"), body.join("\n") + "\n").unwrap();
    std::fs::write(dir.path().join("tail.jsonl"), tail.join("\n") + "\n").unwrap();
    let d = dir.path().display();
    let script = format!(
        "#!/bin/sh\nprintf '%s\\n' \"$*\" > '{d}/argv.log'\nread -r p1\nprintf '%s\\n' \"$p1\" > '{d}/stdin.log'\ncat '{d}/body.jsonl'\nwhile read -r rest; do :; done\ncat '{d}/tail.jsonl'\nexit 0\n"
    );
    let path = dir.path().join("claude");
    std::fs::write(&path, script).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    path
}

#[tokio::test]
async fn background_agent_becomes_a_live_child_session() {
    let dir = TempDir::new().unwrap();
    let (state, bus) = test_state(&dir);
    state
        .db
        .insert_project(&ProjectRecord { id: "p".into(), path: dir.path().display().to_string(), name: "p".into(), created_at: Utc::now() })
        .unwrap();
    let session_id = state.db.insert_session(&Session::new("claude-code", "p", None)).unwrap();
    let record = state.db.get_session(&session_id).unwrap().unwrap();
    let mut rx = bus.subscribe();

    let turn = run_external_turn(
        state.clone(),
        session_id,
        record,
        dir.path().to_path_buf(),
        "launch an agent".into(),
        Some("claude-code/haiku#low".into()),
        ExternalEngineKind::ClaudeCode,
        fake_claude(&dir),
    );
    tokio::time::timeout(Duration::from_secs(10), turn).await.expect("turn ends once the agent reported back");

    let argv = std::fs::read_to_string(dir.path().join("argv.log")).unwrap();
    for flag in ["--input-format stream-json", "--output-format stream-json", "--model haiku", "--effort low", "-p --verbose --include-partial-messages"] {
        assert!(argv.contains(flag), "missing `{flag}` in {argv}");
    }
    let prompt: serde_json::Value = serde_json::from_str(std::fs::read_to_string(dir.path().join("stdin.log")).unwrap().trim()).unwrap();
    assert_eq!(prompt["type"], "user");

    let events: Vec<SystemEvent> = std::iter::from_fn(|| rx.try_recv().ok()).collect();
    let Some(SystemEvent::SubagentSpawned { child_session_id: child, call_id, agent, .. }) =
        events.iter().find(|e| matches!(e, SystemEvent::SubagentSpawned { .. })).cloned()
    else {
        panic!("no SubagentSpawned");
    };
    assert_eq!(call_id.as_deref(), Some("toolu_0196FcgDF1wJXQHs4gL6Zihv"));
    assert_eq!(agent, "Reply BANANA");
    assert!(events.iter().any(|e| matches!(e, SystemEvent::TokenDelta { session_id, delta, .. } if *session_id == child && delta == "BANANA")));
    let completed = events
        .iter()
        .position(|e| matches!(e, SystemEvent::SubagentCompleted { child_session_id, success: true, summary: Some(s), .. } if *child_session_id == child && s == "BANANA"))
        .expect("child completed with its report");
    let follow_up = events
        .iter()
        .position(|e| matches!(e, SystemEvent::TokenDelta { session_id: s, delta, .. } if *s == session_id && delta == "GOT BANANA"))
        .expect("parent follow-up turn streamed");
    assert!(completed < follow_up);

    let parent = state.db.get_session(&session_id).unwrap().unwrap();
    assert_eq!(parent.status, SessionStatus::Idle);
    assert_eq!(parent.opencode_session_id.as_deref(), Some(format!("claude:{CLAUDE_SESSION}").as_str()));

    let assistants: Vec<_> = state.db.list_messages(&session_id).unwrap().into_iter().filter(|m| m.role == Role::Assistant).collect();
    let card = &assistants[0].tool_calls[0];
    assert_eq!(card.tool_name, "Agent");
    let output: serde_json::Value = serde_json::from_str(card.result.as_deref().unwrap()).unwrap();
    assert_eq!(output["child_session_id"], child.to_string());
    assert_eq!(assistants.last().unwrap().content, "GOT BANANA");
    assert!(assistants.iter().any(|m| m.content.starts_with("The subagent is still running")));

    let child_record = state.db.get_session(&child).unwrap().unwrap();
    assert_eq!(child_record.parent_session_id, Some(session_id));
    assert_eq!(child_record.status, SessionStatus::Completed);
    let child_messages = state.db.list_messages(&child).unwrap();
    assert_eq!(child_messages[0].role, Role::User);
    assert!(child_messages.iter().any(|m| m.content == "BANANA"));
    assert!(child_messages.iter().flat_map(|m| &m.tool_calls).any(|c| c.tool_name == "SubagentHandback"));
    assert_eq!(state.db.list_descendant_session_ids(&session_id).unwrap(), vec![SessionId(child.0)]);
}
