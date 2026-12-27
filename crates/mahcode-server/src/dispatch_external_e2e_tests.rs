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
    (state, event_bus)
}

/// Fake engine: echoes the first prompt, launches a subagent and answers
/// while the subagent still runs (as agy may). It then waits for a steering
/// line on the same stdin (logging `EOF` and exiting if stdin was closed
/// instead), reports the subagent idle in its on-disk parent transcript under
/// `dir/brain`, answers the steer and exits on stdin EOF.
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
    let logs = dir.path().join(format!("brain/{PARENT_CONV}/.system_generated/logs"));
    let notice = serde_json::json!({
        "step_index": 5,
        "type": "SYSTEM_MESSAGE",
        "content": format!("[Message] sender=system content=Subagent {CHILD_CONV} has gone idle. This was the most recent response: BANANA"),
    });
    let script = format!(
        "#!/bin/sh\nif [ \"$1\" = \"login\" ] && [ \"$2\" = \"--status\" ]; then exit 0; fi\nread -r p1\nprintf '%s\\n' \"$p1\" >> '{log}'\nmkdir -p '{logs}'\n{first}printf '%s\\n' '{r1}'\nif ! read -r p2; then echo EOF >> '{log}'; exit 0; fi\nprintf '%s\\n' \"$p2\" >> '{log}'\nprintf '%s\\n' '{notice}' >> '{logs}/transcript_full.jsonl'\nprintf '%s\\n' '{sys}'\nprintf '%s\\n' '{reply}'\nprintf '%s\\n' '{r2}'\nwhile read -r rest; do :; done\nexit 0\n",
        log = log.display(),
        logs = logs.display(),
        r1 = r#"{"event":"result","result":{"status":"SUCCESS","response":"Launched."}}"#,
        sys = step(5, r#""state":"DONE","step_type":"system_message""#),
        reply = step(6, r#""state":"ACTIVE","step_type":"agent_response","text_delta":"Noted.""#),
        r2 = r#"{"event":"result","result":{"status":"SUCCESS","response":"Noted."}}"#,
    );
    let path = dir.path().join("agy");
    std::fs::write(&path, script).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    path
}

/// Fake engine for a single resumed prompt: answers once, exits on stdin EOF.
fn fake_agy_single(dir: &TempDir) -> std::path::PathBuf {
    let log = dir.path().join("stdin.log");
    let step = |idx: usize, body: &str| {
        format!(r#"{{"event":"step_update","step_update":{{"conversation_id":"{PARENT_CONV}","step_index":{idx},{body}}}}}"#)
    };
    let script = format!(
        "#!/bin/sh\nif [ \"$1\" = \"login\" ] && [ \"$2\" = \"--status\" ]; then exit 0; fi\nread -r p1\nprintf '%s\\n' \"$p1\" >> '{log}'\nprintf '%s\\n' '{{\"event\":\"init\",\"conversation_id\":\"{PARENT_CONV}\"}}'\nprintf '%s\\n' '{reply}'\nprintf '%s\\n' '{r1}'\nwhile read -r rest; do :; done\nexit 0\n",
        log = log.display(),
        reply = step(6, r#""state":"ACTIVE","step_type":"agent_response","text_delta":"Continued.""#),
        r1 = r#"{"event":"result","result":{"status":"SUCCESS","response":"Continued."}}"#,
    );
    let path = dir.path().join("agy-single");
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
    // dispatch persists the raw user message before running the turn.
    state.db.insert_message(&mahcode_core::Message::user(session_id, "dispatch a subagent")).unwrap();
    let record = state.db.get_session(&session_id).unwrap().unwrap();
    let mut rx = bus.subscribe();
    crate::external_subagents::TEST_BRAIN_ROOTS.lock().unwrap().insert(session_id, dir.path().join("brain"));

    let turn = tokio::spawn(run_external_turn(
        state.clone(),
        session_id,
        record,
        dir.path().to_path_buf(),
        "dispatch a subagent".into(),
        Some("antigravity/default".into()),
        ExternalEngineKind::Antigravity,
        fake_agy(&dir),
        Default::default(),
    ));

    let child_id = SessionId(uuid::Uuid::parse_str(CHILD_CONV).unwrap());
    let spawned = next_matching(&mut rx, |e| matches!(e, SystemEvent::SubagentSpawned { .. })).await;
    let SystemEvent::SubagentSpawned { parent_session_id, child_session_id, call_id, agent, .. } = spawned else { unreachable!() };
    assert_eq!((parent_session_id, child_session_id), (session_id, child_id));
    assert_eq!(call_id.as_deref(), Some("agy-f81bedb5-2"));
    assert_eq!(agent, "Echo tester");
    assert_eq!(state.db.get_session(&child_id).unwrap().unwrap().status, SessionStatus::Running);

    // agy answers while its subagent still runs: the turn must stay open.
    next_matching(&mut rx, |e| matches!(e, SystemEvent::TurnCompleted { .. })).await;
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
            interrupt: false,
        })
        .unwrap();
    persist_rx.await.unwrap().send(true).unwrap();
    assert!(ack_rx.await.unwrap(), "steer acknowledged as delivered");

    let completed = next_matching(&mut rx, |e| matches!(e, SystemEvent::SubagentCompleted { .. })).await;
    assert!(
        matches!(&completed, SystemEvent::SubagentCompleted { child_session_id, success: true, summary: Some(s), .. }
            if *child_session_id == child_id && s == "BANANA"),
        "{completed:?}"
    );
    tokio::time::timeout(Duration::from_secs(10), turn).await.expect("turn finishes").unwrap();

    let stdin = std::fs::read_to_string(dir.path().join("stdin.log")).unwrap();
    let prompts: Vec<serde_json::Value> = stdin.lines().map(|l| serde_json::from_str(l).unwrap()).collect();
    assert_eq!(prompts.len(), 2, "one process received both prompts: {stdin}");
    assert_eq!(prompts[0]["event"], "user");
    // New AG conversation: the identity note leads the first message, with
    // the session id but no (soon stale) model line.
    let first = prompts[0]["message"]["content"].as_str().unwrap();
    assert!(first.starts_with("You are running inside a mahcode session through the Antigravity CLI."), "{first}");
    assert!(first.contains(&format!("mahcode session id: {session_id}")), "{first}");
    assert!(!first.contains("Model:"), "{first}");
    assert!(first.ends_with("dispatch a subagent"), "{first}");
    // The model is recorded after the turn.
    assert_eq!(
        state
            .db
            .engine_binding(&session_id, "antigravity")
            .unwrap()
            .unwrap()
            .model
            .as_deref(),
        Some("antigravity/default")
    );
    // mahcode's own persisted user message stays exactly what the user typed.
    let users: Vec<String> = state
        .db
        .list_messages(&session_id)
        .unwrap()
        .into_iter()
        .filter(|m| m.role == mahcode_core::Role::User)
        .map(|m| m.content)
        .collect();
    assert_eq!(users, vec!["dispatch a subagent".to_string()]);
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
    assert!(
        parent
            .inference_session_id
            .as_deref()
            .is_some_and(|id| id.starts_with("ses_"))
    );
    assert_eq!(
        state
            .db
            .engine_binding(&session_id, "antigravity")
            .unwrap()
            .unwrap()
            .conversation_id,
        PARENT_CONV
    );
    assert_eq!(state.db.get_session(&child_id).unwrap().unwrap().status, SessionStatus::Completed);
    assert!(!state.active_steers.read().unwrap().contains_key(&session_id));
}

/// A resumed `agy` conversation whose model changed between turns gets a
/// byte-stable model-change marker in the first prompt, and after the turn
/// the session's external identity is stamped so the NEXT turn gets no
/// duplicate marker.
#[tokio::test]
async fn resumed_conversation_announces_a_model_change_exactly_once() {
    let dir = TempDir::new().unwrap();
    let (state, _bus) = test_state(&dir);
    state
        .db
        .insert_project(&ProjectRecord { id: "p".into(), path: dir.path().display().to_string(), name: "p".into(), created_at: Utc::now() })
        .unwrap();
    let session = Session::new("antigravity", "p", None);
    let session_id = state.db.insert_session(&session).unwrap();
    // Simulate a previous turn: the engine conversation exists and was
    // established under the old model.
    state
        .db
        .bind_engine_conversation(&session_id, "antigravity", PARENT_CONV)
        .unwrap();
    state
        .db
        .establish_engine_identity(&session_id, "antigravity", "antigravity/gemini-old")
        .unwrap();
    let record = state.db.get_session(&session_id).unwrap().unwrap();

    let turn = tokio::spawn(run_external_turn(
        state.clone(),
        session_id,
        record,
        dir.path().to_path_buf(),
        "continue".into(),
        Some("antigravity/gemini-new#high".into()),
        ExternalEngineKind::Antigravity,
        fake_agy_single(&dir),
        Default::default(),
    ));
    let stdin_now = std::fs::read_to_string(dir.path().join("stdin.log")).unwrap_or_default();
    tokio::time::timeout(Duration::from_secs(30), turn).await.unwrap_or_else(|_| panic!("turn hung; stdin so far: {stdin_now}")).unwrap();

    let stdin = std::fs::read_to_string(dir.path().join("stdin.log")).unwrap();
    let prompt: serde_json::Value = serde_json::from_str(stdin.trim()).unwrap();
    assert_eq!(
        prompt["message"]["content"],
        "[mahcode: the model for this session is now antigravity/gemini-new]\n\ncontinue",
        "marker prefixes the first stdin message"
    );
    assert!(!stdin.contains("You are running inside a mahcode session"), "no identity note on resume");
    assert!(stdin.contains("[mahcode: the model for this session is now antigravity/gemini-new]"), "model-change marker must reach the engine: {stdin}");
    // The effort suffix never reaches the engine.
    assert!(!stdin.contains("gemini-new-high"));

    let binding = state.db.engine_binding(&session_id, "antigravity").unwrap().unwrap();
    assert_eq!(binding.model.as_deref(), Some("antigravity/gemini-new#high"), "identity stamped under the requested id");

    // After the stamp, the same model produces no catch-up (so the NEXT turn
    // gets no duplicate marker) while a different model still does.
    assert!(
        crate::external_turn::resume_model_catch_up(&state, session_id, ExternalEngineKind::Antigravity, Some("antigravity/gemini-new#high")).is_none(),
        "same model must not catch up again"
    );
    assert!(
        crate::external_turn::resume_model_catch_up(&state, session_id, ExternalEngineKind::Antigravity, Some("antigravity/gemini-old")).is_some(),
        "a different model still announces itself"
    );
}

/// Resuming under the same model (effort suffix and case ignored) adds no
/// marker: the engine receives exactly what the user typed.
#[tokio::test]
async fn resumed_conversation_with_the_same_model_gets_no_marker() {
    let dir = TempDir::new().unwrap();
    let (state, _bus) = test_state(&dir);
    state
        .db
        .insert_project(&ProjectRecord { id: "p".into(), path: dir.path().display().to_string(), name: "p".into(), created_at: Utc::now() })
        .unwrap();
    let session_id = state.db.insert_session(&Session::new("antigravity", "p", None)).unwrap();
    state.db.bind_engine_conversation(&session_id, "antigravity", PARENT_CONV).unwrap();
    state.db.establish_engine_identity(&session_id, "antigravity", "antigravity/Gemini-Pro").unwrap();
    let record = state.db.get_session(&session_id).unwrap().unwrap();

    let turn = run_external_turn(
        state.clone(),
        session_id,
        record,
        dir.path().to_path_buf(),
        "continue".into(),
        Some("antigravity/gemini-pro#high".into()),
        ExternalEngineKind::Antigravity,
        fake_agy_single(&dir),
        Default::default(),
    );
    tokio::time::timeout(Duration::from_secs(30), turn).await.expect("turn finishes");

    let stdin = std::fs::read_to_string(dir.path().join("stdin.log")).unwrap();
    let prompt: serde_json::Value = serde_json::from_str(stdin.trim()).unwrap();
    assert_eq!(prompt["message"]["content"], "continue");
    assert_eq!(
        state
            .db
            .engine_binding(&session_id, "antigravity")
            .unwrap()
            .unwrap()
            .model
            .as_deref(),
        Some("antigravity/gemini-pro#high")
    );
}

/// A resumed `agy` session with a stored engine conversation and sync point:
/// returns the state, session id and the record to resume with, after
/// inserting `missed` (role, content) messages AFTER the sync point and the
/// current prompt (persisted by dispatch before the turn runs).
fn resumable_session(dir: &TempDir, stored_model: &str, missed: &[(mahcode_core::Role, &str)], prompt: &str) -> (AppState, SessionId, crate::db::SessionRecord) {
    let (state, _bus) = test_state(dir);
    state
        .db
        .insert_project(&ProjectRecord { id: "p".into(), path: dir.path().display().to_string(), name: "p".into(), created_at: Utc::now() })
        .unwrap();
    let session_id = state.db.insert_session(&Session::new("antigravity", "p", None)).unwrap();
    state.db.bind_engine_conversation(&session_id, "antigravity", PARENT_CONV).unwrap();
    state.db.insert_message(&mahcode_core::Message::user(session_id, "already seen by agy")).unwrap();
    std::thread::sleep(Duration::from_millis(2));
    state.db.establish_engine_identity(&session_id, "antigravity", stored_model).unwrap();
    std::thread::sleep(Duration::from_millis(2));
    for (role, content) in missed {
        let message = match role {
            mahcode_core::Role::User => mahcode_core::Message::user(session_id, *content),
            _ => mahcode_core::Message::assistant(session_id, *content),
        };
        state.db.insert_message(&message).unwrap();
        std::thread::sleep(Duration::from_millis(2));
    }
    state.db.insert_message(&mahcode_core::Message::user(session_id, prompt)).unwrap();
    let record = state.db.get_session(&session_id).unwrap().unwrap();
    (state, session_id, record)
}

async fn resume_agy(state: &AppState, session_id: SessionId, record: crate::db::SessionRecord, dir: &TempDir, prompt: &str, model: &str) -> String {
    let turn = run_external_turn(
        state.clone(),
        session_id,
        record,
        dir.path().to_path_buf(),
        prompt.into(),
        Some(model.into()),
        ExternalEngineKind::Antigravity,
        fake_agy_single(dir),
        Default::default(),
    );
    tokio::time::timeout(Duration::from_secs(30), turn).await.expect("turn finishes");
    let stdin = std::fs::read_to_string(dir.path().join("stdin.log")).unwrap();
    let prompt: serde_json::Value = serde_json::from_str(stdin.trim()).unwrap();
    prompt["message"]["content"].as_str().unwrap().to_string()
}

/// Native turns exchanged after the engine's sync point are replayed once,
/// in order, before the prompt; the prompt itself is not duplicated and
/// mahcode's persisted messages are unchanged.
#[tokio::test]
async fn resumed_agy_conversation_catches_up_on_missed_native_turns() {
    use mahcode_core::Role;
    let dir = TempDir::new().unwrap();
    let missed = [(Role::User, "native question"), (Role::Assistant, "native answer")];
    let (state, session_id, record) = resumable_session(&dir, "antigravity/gemini-pro", &missed, "continue");
    let before: Vec<_> = state.db.list_messages(&session_id).unwrap().into_iter().map(|m| (m.role, m.content)).collect();

    let content = resume_agy(&state, session_id, record, &dir, "continue", "antigravity/gemini-pro").await;
    assert_eq!(
        content,
        "[mahcode: messages exchanged while another model was active in this session]\n\nUser: native question\n\nAssistant: native answer\n\n[end of catch-up]\n\ncontinue"
    );
    assert!(!content.contains("already seen by agy"), "messages before the sync point are not replayed");

    let after: Vec<_> = state.db.list_messages(&session_id).unwrap().into_iter().filter(|m| m.role == Role::User).map(|m| m.content).collect();
    let before_users: Vec<_> = before.iter().filter(|(r, _)| *r == Role::User).map(|(_, c)| c.clone()).collect();
    assert_eq!(after, before_users, "persisted user messages are unchanged");
}

/// Nothing exchanged since the sync point: stdin is exactly the prompt.
#[tokio::test]
async fn resumed_agy_conversation_without_missed_turns_gets_only_the_prompt() {
    let dir = TempDir::new().unwrap();
    let (state, session_id, record) = resumable_session(&dir, "antigravity/gemini-pro", &[], "continue");
    assert_eq!(resume_agy(&state, session_id, record, &dir, "continue", "antigravity/gemini-pro").await, "continue");
}

/// Legacy rows without a sync point never get a catch-up.
#[tokio::test]
async fn resumed_agy_conversation_without_sync_point_gets_no_catch_up() {
    use mahcode_core::Role;
    let dir = TempDir::new().unwrap();
    let (state, _bus) = test_state(&dir);
    state
        .db
        .insert_project(&ProjectRecord { id: "p".into(), path: dir.path().display().to_string(), name: "p".into(), created_at: Utc::now() })
        .unwrap();
    let session_id = state.db.insert_session(&Session::new("antigravity", "p", None)).unwrap();
    state.db.bind_engine_conversation(&session_id, "antigravity", PARENT_CONV).unwrap();
    state.db.insert_message(&mahcode_core::Message::user(session_id, "native question")).unwrap();
    state.db.insert_message(&mahcode_core::Message::assistant(session_id, "native answer")).unwrap();
    state.db.insert_message(&mahcode_core::Message::user(session_id, "continue")).unwrap();
    let record = state.db.get_session(&session_id).unwrap().unwrap();
    let _ = Role::User;
    assert_eq!(resume_agy(&state, session_id, record, &dir, "continue", "antigravity/gemini-pro").await, "continue");
}

/// Catch-up block first, then the model-change marker, then the prompt.
#[tokio::test]
async fn resumed_agy_catch_up_precedes_the_model_change_marker() {
    use mahcode_core::Role;
    let dir = TempDir::new().unwrap();
    let missed = [(Role::User, "native question"), (Role::Assistant, "native answer")];
    let (state, session_id, record) = resumable_session(&dir, "antigravity/gemini-old", &missed, "continue");
    let content = resume_agy(&state, session_id, record, &dir, "continue", "antigravity/gemini-new").await;
    assert_eq!(
        content,
        "[mahcode: messages exchanged while another model was active in this session]\n\nUser: native question\n\nAssistant: native answer\n\n[end of catch-up]\n\n[mahcode: the model for this session is now antigravity/gemini-new]\n\ncontinue"
    );
}

async fn assert_engine_outcome(engine: ExternalEngineKind, script: &str, expected_error: Option<&str>) {
    let dir = TempDir::new().unwrap();
    let (state, _) = test_state(&dir);
    state.db.insert_project(&ProjectRecord {
        id: "p".into(), path: dir.path().display().to_string(), name: "p".into(), created_at: Utc::now(),
    }).unwrap();
    let session_id = state.db.insert_session(&Session::new("test", "p", None)).unwrap();
    let record = state.db.get_session(&session_id).unwrap().unwrap();
    let binary = dir.path().join("fake-engine");
    std::fs::write(&binary, format!("#!/bin/sh\n{script}\n")).unwrap();
    std::fs::set_permissions(&binary, std::fs::Permissions::from_mode(0o755)).unwrap();
    tokio::time::timeout(Duration::from_secs(10), run_external_turn(
        state.clone(), session_id, record, dir.path().to_path_buf(), "hello".into(), None, engine, binary,
        Default::default(),
    )).await.expect("engine exits");
    let record = state.db.get_session(&session_id).unwrap().unwrap();
    let error = state.db.get_session_last_error(&session_id).unwrap();
    if let Some(expected) = expected_error {
        assert_eq!(record.status, SessionStatus::Faulted);
        assert!(error.as_deref().unwrap().contains(expected), "{error:?}");
    } else {
        assert_eq!(record.status, SessionStatus::Idle);
        assert_eq!(error, None);
    }
}

#[tokio::test]
async fn external_quota_failures_and_empty_finals_are_persisted() {
    assert_engine_outcome(ExternalEngineKind::Codex,
        r#"printf '%s\n' '{"type":"turn.failed","error":{"message":"You have hit your usage limit"}}'"#,
        Some("You have hit your usage limit")).await;
    assert_engine_outcome(ExternalEngineKind::Antigravity,
        r#"printf '%s\n' 'AGY_ERROR RESOURCE_EXHAUSTED: Individual quota reached' >&2; printf '%s\n' '{"event":"result","result":{"status":"SUCCESS","response":"intermediate output"}}'"#,
        Some("AGY_ERROR RESOURCE_EXHAUSTED: Individual quota reached")).await;
    assert_engine_outcome(ExternalEngineKind::Antigravity,
        r#"sleep 3 >/dev/null & printf '%s\n' 'AGY_ERROR RESOURCE_EXHAUSTED: quota reached' >&2; printf '%s\n' '{"event":"result","result":{"status":"SUCCESS","response":""}}'"#,
        Some("AGY_ERROR RESOURCE_EXHAUSTED: quota reached")).await;
    assert_engine_outcome(ExternalEngineKind::Codex,
        r#"printf '%s\n' '{"type":"turn.completed"}'"#,
        Some("without a final message")).await;
    assert_engine_outcome(ExternalEngineKind::Antigravity,
        r#"printf '%s\n' '{"event":"result","result":{"status":"SUCCESS","response":""}}'"#,
        Some("without a final message")).await;
    assert_engine_outcome(ExternalEngineKind::Codex,
        r#"printf '%s\n' '{"type":"item.completed","item":{"id":"item_0","type":"agent_message","text":"Done"}}' '{"type":"turn.completed"}'"#,
        None).await;
    assert_engine_outcome(ExternalEngineKind::Codex,
        r#"printf '%s\n' 'HTTP 429 Too Many Requests' >&2; printf '%s\n' '{"type":"item.completed","item":{"id":"item_0","type":"agent_message","text":"Working"}}' '{"type":"turn.completed"}'"#,
        Some("HTTP 429 Too Many Requests")).await;
    assert_engine_outcome(ExternalEngineKind::Codex,
        r#"printf '%s\n' '{"type":"error","message":"RESOURCE_EXHAUSTED: Individual quota reached"}' '{"type":"item.completed","item":{"id":"item_0","type":"agent_message","text":"Working"}}' '{"type":"turn.completed"}'"#,
        Some("RESOURCE_EXHAUSTED: Individual quota reached")).await;
    assert_engine_outcome(ExternalEngineKind::Codex,
        r#"printf '%s\n' 'A prior HTTP 429 is documented here' >&2; printf '%s\n' '{"type":"item.completed","item":{"id":"item_0","type":"agent_message","text":"Done"}}' '{"type":"turn.completed"}'"#,
        None).await;
    assert_engine_outcome(ExternalEngineKind::Codex,
        r#"printf '%s\n' '{"type":"item.completed","item":{"id":"item_0","type":"agent_message","text":"A 429 means an API usage limit was reached."}}' '{"type":"turn.completed"}'"#,
        None).await;
    assert_engine_outcome(ExternalEngineKind::Codex,
        r#"printf '%s\n' '{"type":"item.completed","item":{"id":"item_0","type":"agent_message","text":"Working"}}' '{"type":"item.completed","item":{"id":"item_1","type":"command_execution","command":"true","exit_code":0}}' '{"type":"turn.completed"}'"#,
        Some("without a final message")).await;
}

#[tokio::test]
async fn external_migration_records_last_engine_before_turn_exits() {
    let dir = TempDir::new().unwrap();
    let (state, _) = test_state(&dir);
    state
        .db
        .insert_project(&ProjectRecord {
            id: "p".into(),
            path: dir.path().display().to_string(),
            name: "p".into(),
            created_at: Utc::now(),
        })
        .unwrap();
    let session_id = state.db.insert_session(&Session::new("test", "p", None)).unwrap();
    state.db.set_last_engine(&session_id, "claude_code").unwrap();
    state
        .db
        .insert_message(&mahcode_core::Message::user(session_id, "prior question"))
        .unwrap();
    state
        .db
        .insert_message(&mahcode_core::Message::assistant(session_id, "prior answer"))
        .unwrap();
    state
        .db
        .insert_message(&mahcode_core::Message::user(session_id, "migrate now"))
        .unwrap();
    let record = state.db.get_session(&session_id).unwrap().unwrap();
    let mut rx = state.event_bus.subscribe();

    let turn = tokio::spawn(run_external_turn(
        state.clone(),
        session_id,
        record,
        dir.path().to_path_buf(),
        "migrate now".into(),
        Some("antigravity/default".into()),
        ExternalEngineKind::Antigravity,
        fake_agy(&dir),
        Default::default(),
    ));

    next_matching(&mut rx, |e| matches!(e, SystemEvent::SubagentSpawned { .. })).await;

    let mid_turn = state.db.get_session(&session_id).unwrap().unwrap();
    assert_eq!(mid_turn.status, SessionStatus::Running);
    assert_eq!(
        mid_turn.last_engine.as_deref(),
        Some("antigravity"),
        "last_engine must flip as soon as migration completes so mid-turn follow-ups do not re-prompt"
    );

    // Cancel mid-turn and verify last_engine stays on the migrated engine.
    state
        .active_cancellations
        .read()
        .unwrap()
        .get(&session_id)
        .unwrap()
        .cancel();
    tokio::time::timeout(Duration::from_secs(10), turn)
        .await
        .expect("cancelled turn exits")
        .unwrap();

    let after_cancel = state.db.get_session(&session_id).unwrap().unwrap();
    assert_eq!(after_cancel.last_engine.as_deref(), Some("antigravity"));
}
