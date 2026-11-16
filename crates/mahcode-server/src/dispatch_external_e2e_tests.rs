//! End-to-end dispatcher test against a fake `agy` that replays the event
//! shapes recorded from `agy 1.5.9 --input-format stream-json`.

use std::os::unix::fs::PermissionsExt;
use std::sync::Arc;
use std::time::Duration;

use chrono::Utc;
use mahcode_core::{EventBus, Session, SessionId, SessionStatus, SystemEvent};
use tempfile::TempDir;

use super::*;
use crate::db::{Database, ProjectRecord};

const PARENT_CONV: &str = "f81bedb5-692e-46bf-b4c7-ef9eb105670d";
const CHILD_CONV: &str = "b10fff4b-6432-4f89-8d2a-95a74d43b986";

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

/// Fake engine: echoes the first prompt, launches a subagent, waits for a
/// steering line on the same stdin, answers both, exits on stdin EOF.
fn fake_agy(dir: &TempDir) -> std::path::PathBuf {
    let log = dir.path().join("stdin.log");
    let step = |idx: usize, body: &str| {
        format!(r#"{{"event":"step_update","step_update":{{"conversation_id":"{PARENT_CONV}","step_index":{idx},{body}}}}}"#)
    };
    let child = format!(
        r#""subagent_info":{{"subagents":[{{"type_name":"general","role":"Echo tester","initial_prompt":"Reply BANANA","conversation_id":"{CHILD_CONV}"}}]}}"#
    );
    let lines = [
        format!(r#"{{"event":"init","conversation_id":"{PARENT_CONV}"}}"#),
        step(0, r#""state":"DONE","step_type":"user_input""#),
        step(2, r#""state":"ACTIVE","step_type":"subagent","tool_name":"invoke_subagent","subagent_info":{"subagents":[{"type_name":"general","role":"Echo tester","initial_prompt":"Reply BANANA"}]}"#),
        step(2, &format!(r#""state":"DONE","step_type":"subagent","tool_name":"invoke_subagent","duration_seconds":0.07,{child}"#)),
        step(3, r#""state":"ACTIVE","step_type":"agent_response","text_delta":"Launched.""#),
    ];
    let first: String = lines.iter().map(|l| format!("printf '%s\\n' '{l}'\n")).collect();
    let script = format!(
        "#!/bin/sh\nread -r p1\nprintf '%s\\n' \"$p1\" >> '{log}'\n{first}read -r p2\nprintf '%s\\n' \"$p2\" >> '{log}'\nprintf '%s\\n' '{r1}'\nprintf '%s\\n' '{reply}'\nprintf '%s\\n' '{r2}'\nwhile read -r rest; do :; done\nexit 0\n",
        log = log.display(),
        r1 = r#"{"event":"result","result":{"status":"SUCCESS","response":"Launched."}}"#,
        reply = step(6, r#""state":"ACTIVE","step_type":"agent_response","text_delta":"Noted.""#),
        r2 = r#"{"event":"result","result":{"status":"SUCCESS","response":"Noted."}}"#,
    );
    let path = dir.path().join("agy");
    std::fs::write(&path, script).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    path
}

async fn next_matching(rx: &mut tokio::sync::broadcast::Receiver<SystemEvent>, pred: impl Fn(&SystemEvent) -> bool) -> SystemEvent {
    tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            let event = rx.recv().await.expect("event bus open");
            if pred(&event) {
                return event;
            }
        }
    })
    .await
    .expect("expected event within timeout")
}

#[tokio::test]
async fn subagent_is_tracked_and_steer_reaches_the_live_process() {
    let dir = TempDir::new().unwrap();
    let (state, bus) = test_state(&dir);
    state
        .db
        .insert_project(&ProjectRecord { id: "p".into(), path: dir.path().display().to_string(), name: "p".into(), created_at: Utc::now() })
        .unwrap();
    let session = Session::new("antigravity", "p", None);
    let session_id = state.db.insert_session(&session).unwrap();
    let record = state.db.get_session(&session_id).unwrap().unwrap();
    let mut rx = bus.subscribe();

    let turn = tokio::spawn(run_external_turn(
        state.clone(),
        session_id,
        record,
        dir.path().to_path_buf(),
        "dispatch a subagent".into(),
        Some("antigravity/default".into()),
        ExternalEngineKind::Antigravity,
        fake_agy(&dir),
    ));

    let child_id = SessionId(uuid::Uuid::parse_str(CHILD_CONV).unwrap());
    let spawned = next_matching(&mut rx, |e| matches!(e, SystemEvent::SubagentSpawned { .. })).await;
    let SystemEvent::SubagentSpawned { parent_session_id, child_session_id, call_id, agent, .. } = spawned else { unreachable!() };
    assert_eq!((parent_session_id, child_session_id), (session_id, child_id));
    assert_eq!(call_id.as_deref(), Some("agy-f81bedb5-2"));
    assert_eq!(agent, "Echo tester");
    assert_eq!(state.db.get_session(&child_id).unwrap().unwrap().status, SessionStatus::Running);

    // Steer while the engine (and its subagent) is still running.
    let sender = state.active_steers.read().unwrap().get(&session_id).unwrap().sender.clone();
    let (persist_tx, persist_rx) = tokio::sync::oneshot::channel::<tokio::sync::oneshot::Sender<bool>>();
    let (ack_tx, ack_rx) = tokio::sync::oneshot::channel();
    sender
        .send(SteerInput {
            id: mahcode_core::MessageId::new(),
            content: "is it stuck?".into(),
            skill_context: String::new(),
            persistence_request: persist_tx,
            acknowledgment: ack_tx,
        })
        .unwrap();
    persist_rx.await.unwrap().send(true).unwrap();
    assert!(ack_rx.await.unwrap(), "steer acknowledged as delivered");

    tokio::time::timeout(Duration::from_secs(10), turn).await.expect("turn finishes").unwrap();

    let stdin = std::fs::read_to_string(dir.path().join("stdin.log")).unwrap();
    let prompts: Vec<serde_json::Value> = stdin.lines().map(|l| serde_json::from_str(l).unwrap()).collect();
    assert_eq!(prompts.len(), 2, "one process received both prompts");
    assert_eq!(prompts[0]["event"], "user");
    assert_eq!(prompts[1]["message"]["content"], "is it stuck?");

    let assistants: Vec<_> = state
        .db
        .list_messages(&session_id)
        .unwrap()
        .into_iter()
        .filter(|m| m.role == mahcode_core::Role::Assistant)
        .collect();
    // Execution order is preserved: the subagent card, then the text after it.
    assert_eq!(assistants.len(), 3);
    assert_eq!(assistants[0].content, "");
    assert_eq!(assistants[1].content, "Launched.");
    assert!(assistants[1].tool_calls.is_empty());
    let call = &assistants[0].tool_calls[0];
    assert_eq!((call.id.as_str(), call.tool_name.as_str()), ("agy-f81bedb5-2", "invoke_subagent"));
    assert!(call.result.as_deref().unwrap().contains(CHILD_CONV));
    assert_eq!(assistants[2].content, "Noted.");

    let parent = state.db.get_session(&session_id).unwrap().unwrap();
    assert_eq!(parent.status, SessionStatus::Idle);
    assert_eq!(parent.opencode_session_id.as_deref(), Some(format!("agy:{PARENT_CONV}").as_str()));
    assert_eq!(state.db.get_session(&child_id).unwrap().unwrap().status, SessionStatus::Completed);
    assert!(!state.active_steers.read().unwrap().contains_key(&session_id));
}
