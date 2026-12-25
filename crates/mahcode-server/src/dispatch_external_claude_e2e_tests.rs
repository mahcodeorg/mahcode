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
    state.db.insert_message(&mahcode_core::Message::user(session_id, "launch an agent")).unwrap();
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
        Default::default(),
    );
    tokio::time::timeout(Duration::from_secs(10), turn).await.expect("turn ends once the agent reported back");

    let argv = std::fs::read_to_string(dir.path().join("argv.log")).unwrap();
    for flag in ["--input-format stream-json", "--output-format stream-json", "--model haiku", "--effort low", "-p --verbose --include-partial-messages"] {
        assert!(argv.contains(flag), "missing `{flag}` in {argv}");
    }
    // The mahcode identity note travels as a launch flag and names the
    // session, engine and model label.
    assert!(argv.contains("--append-system-prompt"), "identity note flag missing in {argv}");
    assert!(argv.contains(&format!("mahcode session id: {session_id}")), "session id missing in {argv}");
    assert!(argv.contains("You are running inside a mahcode session through the Claude Code CLI."), "identity preamble missing in {argv}");
    assert!(argv.contains("Model: claude-code/haiku"), "model label missing in {argv}");
    let prompt: serde_json::Value = serde_json::from_str(std::fs::read_to_string(dir.path().join("stdin.log")).unwrap().trim()).unwrap();
    assert_eq!(prompt["type"], "user");
    // The note lives only in the launch flag, never in Claude's own history.
    assert!(!prompt.to_string().contains("You are running inside a mahcode session"), "note leaked into stdin: {prompt}");
    assert_eq!(
        state
            .db
            .engine_binding(&session_id, "claude_code")
            .unwrap()
            .unwrap()
            .model
            .as_deref(),
        Some("claude-code/haiku#low")
    );
    let users: Vec<_> = state.db.list_messages(&session_id).unwrap().into_iter().filter(|m| m.role == Role::User).map(|m| m.content).collect();
    assert_eq!(users, vec!["launch an agent".to_string()]);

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
    assert!(
        parent
            .inference_session_id
            .as_deref()
            .is_some_and(|id| id.starts_with("ses_"))
    );
    assert_eq!(
        state
            .db
            .engine_binding(&session_id, "claude_code")
            .unwrap()
            .unwrap()
            .conversation_id,
        CLAUDE_SESSION
    );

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

/// Claude Code never gets a model-change marker on resume: its launch flag
/// already names the current model. The new model is still recorded.
#[tokio::test]
async fn resumed_claude_conversation_gets_no_model_change_marker() {
    let dir = TempDir::new().unwrap();
    let (state, _bus) = test_state(&dir);
    state
        .db
        .insert_project(&ProjectRecord { id: "p".into(), path: dir.path().display().to_string(), name: "p".into(), created_at: Utc::now() })
        .unwrap();
    let session_id = state.db.insert_session(&Session::new("claude-code", "p", None)).unwrap();
    state.db.bind_engine_conversation(&session_id, "claude_code", CLAUDE_SESSION).unwrap();
    state.db.establish_engine_identity(&session_id, "claude_code", "claude-code/opus").unwrap();
    let record = state.db.get_session(&session_id).unwrap().unwrap();

    let turn = run_external_turn(
        state.clone(),
        session_id,
        record,
        dir.path().to_path_buf(),
        "continue".into(),
        Some("claude-code/haiku".into()),
        ExternalEngineKind::ClaudeCode,
        fake_claude(&dir),
        Default::default(),
    );
    tokio::time::timeout(Duration::from_secs(10), turn).await.expect("turn finishes");

    let prompt: serde_json::Value = serde_json::from_str(std::fs::read_to_string(dir.path().join("stdin.log")).unwrap().trim()).unwrap();
    let text = prompt.to_string();
    assert!(!text.contains("[mahcode:"), "no marker for Claude: {text}");
    assert!(!text.contains("You are running inside a mahcode session"), "{text}");
    assert_eq!(
        state
            .db
            .engine_binding(&session_id, "claude_code")
            .unwrap()
            .unwrap()
            .model
            .as_deref(),
        Some("claude-code/haiku")
    );
}

/// Claude resumed after native turns receives the missed messages before the
/// prompt, and the prompt only once.
#[tokio::test]
async fn resumed_claude_conversation_catches_up_on_missed_native_turns() {
    let dir = TempDir::new().unwrap();
    let (state, _bus) = test_state(&dir);
    state
        .db
        .insert_project(&ProjectRecord { id: "p".into(), path: dir.path().display().to_string(), name: "p".into(), created_at: Utc::now() })
        .unwrap();
    let session_id = state.db.insert_session(&Session::new("claude-code", "p", None)).unwrap();
    state.db.bind_engine_conversation(&session_id, "claude_code", CLAUDE_SESSION).unwrap();
    state.db.establish_engine_identity(&session_id, "claude_code", "claude-code/opus").unwrap();
    std::thread::sleep(std::time::Duration::from_millis(2));
    state.db.insert_message(&mahcode_core::Message::user(session_id, "native question")).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(2));
    state.db.insert_message(&mahcode_core::Message::assistant(session_id, "native answer")).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(2));
    state.db.insert_message(&mahcode_core::Message::user(session_id, "continue please")).unwrap();
    let record = state.db.get_session(&session_id).unwrap().unwrap();

    let turn = run_external_turn(
        state.clone(),
        session_id,
        record,
        dir.path().to_path_buf(),
        "continue please".into(),
        Some("claude-code/opus".into()),
        ExternalEngineKind::ClaudeCode,
        fake_claude(&dir),
        Default::default(),
    );
    tokio::time::timeout(Duration::from_secs(10), turn).await.expect("turn finishes");

    let text = std::fs::read_to_string(dir.path().join("stdin.log")).unwrap();
    let expected = "[mahcode: messages exchanged while another model was active in this session]\n\nUser: native question\n\nAssistant: native answer\n\n[end of catch-up]\n\ncontinue please";
    let encoded = serde_json::to_string(expected).unwrap();
    assert!(text.contains(&encoded), "catch-up block then prompt: {text}");
    assert_eq!(text.matches("continue please").count(), 1, "prompt not duplicated: {text}");
}

/// Fake `claude` answering one prompt per process: logs it, replies, then
/// waits for stdin EOF and for the test's `go` file before exiting, so steers
/// can arrive after stdin closed but while the process still runs.
fn fake_claude_single(dir: &TempDir) -> std::path::PathBuf {
    let d = dir.path().display();
    let init = format!(r#"{{"type":"system","subtype":"init","session_id":"{CLAUDE_SESSION}"}}"#);
    let result = r#"{"type":"result","subtype":"success","is_error":false,"result":"ok"}"#;
    let script = format!(
        "#!/bin/sh\nread -r p1\nprintf '%s\\n' \"$p1\" >> '{d}/stdin.log'\nprintf '%s\\n' '{init}'\nprintf '%s\\n' '{result}'\nwhile read -r rest; do :; done\nwhile [ ! -f '{d}/go' ]; do sleep 0.02; done\nexit 0\n"
    );
    let path = dir.path().join("claude-single");
    std::fs::write(&path, script).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    path
}

async fn eventually(what: &str, check: impl Fn() -> bool) {
    tokio::time::timeout(Duration::from_secs(10), async {
        while !check() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("timed out waiting for {what}"));
}

/// Two steers arriving after stdin closed both reach the engine, joined in
/// order in ONE follow-up prompt, and are persisted exactly once.
#[tokio::test]
async fn deferred_steers_all_reach_the_follow_up_prompt() {
    let dir = TempDir::new().unwrap();
    let (state, bus) = test_state(&dir);
    state
        .db
        .insert_project(&ProjectRecord { id: "p".into(), path: dir.path().display().to_string(), name: "p".into(), created_at: Utc::now() })
        .unwrap();
    let session_id = state.db.insert_session(&Session::new("claude-code", "p", None)).unwrap();
    state.db.insert_message(&mahcode_core::Message::user(session_id, "start")).unwrap();
    let record = state.db.get_session(&session_id).unwrap().unwrap();
    let mut rx = bus.subscribe();
    let bin = fake_claude_single(&dir);

    let turn = tokio::spawn(run_external_turn(
        state.clone(),
        session_id,
        record,
        dir.path().to_path_buf(),
        "start".into(),
        Some("claude-code/haiku".into()),
        ExternalEngineKind::ClaudeCode,
        bin,
        Default::default(),
    ));
    tokio::time::timeout(Duration::from_secs(10), async {
        while !matches!(rx.recv().await.unwrap(), SystemEvent::TurnCompleted { .. }) {}
    })
    .await
    .expect("first prompt answered");

    let mut pending = Vec::new();
    for text in ["first steer", "second steer"] {
        match crate::session_steer::begin_steer(&state, session_id, mahcode_core::MessageId::new(), text.into(), false) {
            crate::session_steer::SteerStart::Pending(steer) => pending.push(tokio::spawn(steer.finish())),
            crate::session_steer::SteerStart::Done(outcome) => panic!("steer not taken by the turn: {outcome:?}"),
        }
    }
    let user_count = || state.db.list_messages(&session_id).unwrap().iter().filter(|m| m.role == Role::User).count();
    eventually("both steers persisted", || user_count() == 3).await;
    std::fs::write(dir.path().join("go"), "").unwrap();

    tokio::time::timeout(Duration::from_secs(10), turn).await.expect("first turn ends").unwrap();
    for steer in pending {
        assert_eq!(steer.await.unwrap(), crate::session_steer::SteerOutcome::Accepted);
    }
    let log = dir.path().join("stdin.log");
    eventually("follow-up prompt", || std::fs::read_to_string(&log).is_ok_and(|s| s.lines().count() == 2)).await;
    eventually("follow-up turn ends", || {
        !state.active_steers.read().unwrap().contains_key(&session_id)
            && state.db.get_session(&session_id).unwrap().unwrap().status == SessionStatus::Idle
    })
    .await;

    let prompts: Vec<serde_json::Value> =
        std::fs::read_to_string(&log).unwrap().lines().map(|l| serde_json::from_str(l).unwrap()).collect();
    assert_eq!(prompts[1]["message"]["content"], "first steer\n\nsecond steer");
    let users: Vec<String> =
        state.db.list_messages(&session_id).unwrap().into_iter().filter(|m| m.role == Role::User).map(|m| m.content).collect();
    assert_eq!(users, ["start", "first steer", "second steer"], "steers persisted once, never re-inserted");
}

/// Fake `claude` blocked in a polling loop on a log file: it only moves on
/// once it reads the interrupt, then answers the steer, as the real CLI does.
fn fake_claude_interruptible(dir: &TempDir) -> std::path::PathBuf {
    let d = dir.path().display();
    let init = format!(r#"{{"type":"system","subtype":"init","session_id":"{CLAUDE_SESSION}"}}"#);
    let tool = r#"{"type":"assistant","message":{"content":[{"type":"tool_use","id":"toolu_long","name":"Bash","input":{"command":"until grep -q done run.log; do sleep 10; done; tail run.log"}}]}}"#;
    let rejected = r#"{"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"toolu_long","is_error":true,"content":"Tool use rejected: request interrupted by user."}]}}"#;
    let stopped = r#"{"type":"result","subtype":"error_during_execution","is_error":true,"result":""}"#;
    let text = r#"{"type":"assistant","message":{"content":[{"type":"text","text":"4"}]}}"#;
    let answer = r#"{"type":"result","subtype":"success","is_error":false,"result":"4"}"#;
    let script = format!(
        "#!/bin/sh\nlog='{d}/stdin.log'\nread -r p1\nprintf '%s\\n' \"$p1\" >> \"$log\"\nprintf '%s\\n' '{init}' '{tool}'\n\
         read -r ctl\nprintf '%s\\n' \"$ctl\" >> \"$log\"\nprintf '%s\\n' '{rejected}' '{stopped}'\n\
         read -r steer\nprintf '%s\\n' \"$steer\" >> \"$log\"\nprintf '%s\\n' '{text}' '{answer}'\n\
         while read -r rest; do :; done\nexit 0\n"
    );
    let path = dir.path().join("claude-interruptible");
    std::fs::write(&path, script).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    path
}

/// A person's steer interrupts a call that only waits instead of waiting for
/// it: the interrupt precedes the message, the stopped turn is not a failure
/// and the session ends idle once the steer is answered.
#[tokio::test]
async fn user_steer_interrupts_a_polling_wait() {
    let dir = TempDir::new().unwrap();
    let (state, bus) = test_state(&dir);
    state
        .db
        .insert_project(&ProjectRecord { id: "p".into(), path: dir.path().display().to_string(), name: "p".into(), created_at: Utc::now() })
        .unwrap();
    let session_id = state.db.insert_session(&Session::new("claude-code", "p", None)).unwrap();
    state.db.insert_message(&mahcode_core::Message::user(session_id, "run the tests")).unwrap();
    let record = state.db.get_session(&session_id).unwrap().unwrap();
    let bin = fake_claude_interruptible(&dir);
    let mut rx = bus.subscribe();

    let turn = tokio::spawn(run_external_turn(
        state.clone(),
        session_id,
        record,
        dir.path().to_path_buf(),
        "run the tests".into(),
        Some("claude-code/haiku".into()),
        ExternalEngineKind::ClaudeCode,
        bin,
        Default::default(),
    ));
    let log = dir.path().join("stdin.log");
    tokio::time::timeout(Duration::from_secs(10), async {
        while !matches!(rx.recv().await.unwrap(), SystemEvent::ToolStarted { .. }) {}
    })
    .await
    .expect("the polling call is running");

    let steer_id = mahcode_core::MessageId::new();
    let outcome = match crate::session_steer::begin_steer(&state, session_id, steer_id, "what is 2+2?".into(), true) {
        crate::session_steer::SteerStart::Pending(steer) => steer.finish().await,
        crate::session_steer::SteerStart::Done(outcome) => panic!("steer not taken by the turn: {outcome:?}"),
    };
    assert_eq!(outcome, crate::session_steer::SteerOutcome::Accepted);
    tokio::time::timeout(Duration::from_secs(10), turn).await.expect("turn ends after the steer is answered").unwrap();

    let lines: Vec<serde_json::Value> =
        std::fs::read_to_string(&log).unwrap().lines().map(|l| serde_json::from_str(l).unwrap()).collect();
    assert_eq!(lines.len(), 3);
    assert_eq!(lines[1]["type"], "control_request");
    assert_eq!(lines[1]["request"]["subtype"], "interrupt");
    assert_eq!(lines[1]["request_id"], format!("mahcode-steer-{steer_id}"));
    assert_eq!(lines[2]["message"]["content"], "what is 2+2?");
    let session = state.db.get_session(&session_id).unwrap().unwrap();
    assert_eq!(session.status, SessionStatus::Idle, "a stopped step is not a failed turn");
    let messages = state.db.list_messages(&session_id).unwrap();
    assert!(messages.iter().any(|m| m.role == Role::Assistant && m.content == "4"), "the steer is answered");
}

/// Fake `claude` whose turn ended while a background shell still runs: it
/// answers a message at once, then reports the shell done and wakes.
fn fake_claude_background_shell(dir: &TempDir) -> std::path::PathBuf {
    let d = dir.path().display();
    let init = format!(r#"{{"type":"system","subtype":"init","session_id":"{CLAUDE_SESSION}"}}"#);
    let tool = r#"{"type":"assistant","message":{"content":[{"type":"tool_use","id":"toolu_bg","name":"Bash","input":{"command":"./backtest","run_in_background":true}}]}}"#;
    let started = r#"{"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"toolu_bg","content":"Command running in background with ID: bshell1. Output is being written to: /tmp/x/bshell1.output"}]}}"#;
    let tasks = r#"{"type":"system","subtype":"background_tasks_changed","tasks":[{"task_id":"bshell1","task_type":"local_bash"}]}"#;
    let ended = r#"{"type":"result","subtype":"success","is_error":false,"result":"started"}"#;
    let answer = r#"{"type":"result","subtype":"success","is_error":false,"result":"4"}"#;
    let done = r#"{"type":"system","subtype":"task_notification","task_id":"bshell1","tool_use_id":"toolu_bg","status":"completed","summary":"completed (exit code 0)"}"#;
    let none = r#"{"type":"system","subtype":"background_tasks_changed","tasks":[]}"#;
    let woke = r#"{"type":"result","subtype":"success","is_error":false,"result":"backtest finished"}"#;
    let script = format!(
        "#!/bin/sh\nlog='{d}/stdin.log'\nread -r p1\nprintf '%s\\n' \"$p1\" >> \"$log\"\n\
         printf '%s\\n' '{init}' '{tool}' '{started}' '{tasks}' '{ended}'\n\
         read -r steer\nprintf '%s\\n' \"$steer\" >> \"$log\"\nprintf '%s\\n' '{answer}'\n\
         while [ ! -f '{d}/go' ]; do sleep 0.02; done\nprintf '%s\\n' '{done}' '{none}' '{init}' '{woke}'\n\
         while read -r rest; do :; done\nexit 0\n"
    );
    let path = dir.path().join("claude-background");
    std::fs::write(&path, script).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    path
}

/// While a background shell runs, Claude's stdin stays open: a message is
/// answered by the live process right away (not deferred until the shell
/// ends), without an interrupt, and the turn closes after the wake.
#[tokio::test]
async fn message_during_a_background_shell_is_answered_right_away() {
    let dir = TempDir::new().unwrap();
    let (state, bus) = test_state(&dir);
    state
        .db
        .insert_project(&ProjectRecord { id: "p".into(), path: dir.path().display().to_string(), name: "p".into(), created_at: Utc::now() })
        .unwrap();
    let session_id = state.db.insert_session(&Session::new("claude-code", "p", None)).unwrap();
    state.db.insert_message(&mahcode_core::Message::user(session_id, "run the backtest")).unwrap();
    let record = state.db.get_session(&session_id).unwrap().unwrap();
    let bin = fake_claude_background_shell(&dir);
    let mut rx = bus.subscribe();

    let turn = tokio::spawn(run_external_turn(
        state.clone(),
        session_id,
        record,
        dir.path().to_path_buf(),
        "run the backtest".into(),
        Some("claude-code/haiku".into()),
        ExternalEngineKind::ClaudeCode,
        bin,
        Default::default(),
    ));
    let assistant_says = |text: &str| {
        state.db.list_messages(&session_id).unwrap().iter().any(|m| m.role == Role::Assistant && m.content == text)
    };
    tokio::time::timeout(Duration::from_secs(10), async {
        while !matches!(rx.recv().await.unwrap(), SystemEvent::TurnCompleted { .. }) {}
    })
    .await
    .expect("first turn ends");

    let outcome = match crate::session_steer::begin_steer(&state, session_id, mahcode_core::MessageId::new(), "what is 2+2?".into(), true) {
        crate::session_steer::SteerStart::Pending(steer) => steer.finish().await,
        crate::session_steer::SteerStart::Done(outcome) => panic!("steer not taken by the live process: {outcome:?}"),
    };
    assert_eq!(outcome, crate::session_steer::SteerOutcome::Accepted);
    eventually("answered while the shell runs", || assistant_says("4")).await;
    let log = dir.path().join("stdin.log");
    let lines: Vec<serde_json::Value> =
        std::fs::read_to_string(&log).unwrap().lines().map(|l| serde_json::from_str(l).unwrap()).collect();
    assert_eq!(lines.len(), 2);
    assert_eq!(lines[1]["type"], "user", "Claude was idle: no interrupt");
    assert!(!turn.is_finished(), "stdin stays open until the shell ends");

    std::fs::write(dir.path().join("go"), "").unwrap();
    tokio::time::timeout(Duration::from_secs(10), turn).await.expect("turn ends after the wake").unwrap();
    assert_eq!(state.db.get_session(&session_id).unwrap().unwrap().status, SessionStatus::Idle);
}

#[path = "external_force_e2e_tests.rs"]
mod force;
