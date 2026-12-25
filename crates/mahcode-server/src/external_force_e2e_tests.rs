//! "Interrupt and send now" on external engines, against fake CLIs.

use std::time::Duration;

use super::*;
use crate::session_steer::{SteerOutcome, SteerStart, begin_steer, force_steer};
use mahcode_core::{MessageId, SessionId};

fn session(state: &AppState, dir: &TempDir, agent: &str) -> SessionId {
    let project = ProjectRecord { id: "p".into(), path: dir.path().display().to_string(), name: "p".into(), created_at: Utc::now() };
    state.db.insert_project(&project).unwrap();
    let id = state.db.insert_session(&Session::new(agent, "p", None)).unwrap();
    state.db.insert_message(&mahcode_core::Message::user(id, "start")).unwrap();
    id
}

fn script(dir: &TempDir, name: &str, body: &str) -> std::path::PathBuf {
    let path = dir.path().join(name);
    std::fs::write(&path, format!("#!/bin/sh\nlog='{}/stdin.log'\n{body}", dir.path().display())).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    path
}

fn waiting(state: &AppState, id: SessionId) -> Vec<mahcode_core::event::WaitingMessage> {
    state.active_steers.read().unwrap().get(&id).map(|a| a.waiting.list()).unwrap_or_default()
}

/// A message sent while a tool runs waits in Claude Code until it is forced:
/// then only an interrupt is written (the CLI already holds the message).
#[tokio::test]
async fn claude_message_waits_for_the_running_tool_until_forced() {
    let dir = TempDir::new().unwrap();
    let (state, bus) = test_state(&dir);
    let session_id = session(&state, &dir, "claude-code");
    let init = format!(r#"{{"type":"system","subtype":"init","session_id":"{CLAUDE_SESSION}"}}"#);
    let tool = r#"{"type":"assistant","message":{"content":[{"type":"tool_use","id":"toolu_build","name":"Bash","input":{"command":"cargo build"}}]}}"#;
    let rejected = r#"{"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"toolu_build","is_error":true,"content":"The user does not want to proceed with this tool use."}]}}"#;
    let stopped = r#"{"type":"result","subtype":"error_during_execution","is_error":true,"result":""}"#;
    let text = r#"{"type":"assistant","message":{"content":[{"type":"text","text":"4"}]}}"#;
    let answer = r#"{"type":"result","subtype":"success","is_error":false,"result":"4"}"#;
    let bin = script(&dir, "claude", &format!(
        "read -r p\nprintf '%s\\n' \"$p\" >> \"$log\"\nprintf '%s\\n' '{init}' '{tool}'\n\
         read -r msg\nprintf '%s\\n' \"$msg\" >> \"$log\"\nread -r ctl\nprintf '%s\\n' \"$ctl\" >> \"$log\"\n\
         printf '%s\\n' '{rejected}' '{stopped}' '{text}' '{answer}'\nwhile read -r rest; do :; done\n"
    ));
    let mut rx = bus.subscribe();
    let record = state.db.get_session(&session_id).unwrap().unwrap();
    let turn = tokio::spawn(run_external_turn(state.clone(), session_id, record, dir.path().to_path_buf(),
        "start".into(), Some("claude-code/haiku".into()), ExternalEngineKind::ClaudeCode, bin, Default::default()));
    tokio::time::timeout(Duration::from_secs(10), async {
        while !matches!(rx.recv().await.unwrap(), SystemEvent::ToolStarted { .. }) {}
    })
    .await
    .expect("the build is running");

    let steer_id = MessageId::new();
    let SteerStart::Pending(steer) = begin_steer(&state, session_id, steer_id, "what is 2+2?".into(), true) else {
        panic!("steer not taken");
    };
    assert_eq!(steer.finish().await, SteerOutcome::Accepted);
    assert!(waiting(&state, session_id).iter().any(|m| m.id == steer_id && m.can_force));

    assert!(force_steer(&state, session_id, steer_id));
    tokio::time::timeout(Duration::from_secs(10), turn).await.expect("turn ends").unwrap();

    let lines: Vec<serde_json::Value> = std::fs::read_to_string(dir.path().join("stdin.log"))
        .unwrap().lines().map(|l| serde_json::from_str(l).unwrap()).collect();
    assert_eq!(lines.len(), 3, "the message is written once");
    assert_eq!(lines[2]["request"]["subtype"], "interrupt");
    let messages = state.db.list_messages(&session_id).unwrap();
    let call = messages.iter().flat_map(|m| &m.tool_calls).find(|c| c.tool_name == "Bash").unwrap();
    assert_eq!(call.result.as_deref(), Some("interrupted by the user's message"));
    assert_eq!(state.db.get_session(&session_id).unwrap().unwrap().status, SessionStatus::Idle);
    assert!(!force_steer(&state, session_id, steer_id));
}

/// Codex cannot take a second prompt: forcing ends the process and the
/// waiting messages run in the resumed conversation.
#[tokio::test]
async fn codex_force_resumes_the_conversation_with_every_waiting_message() {
    let dir = TempDir::new().unwrap();
    let (state, bus) = test_state(&dir);
    let session_id = session(&state, &dir, "codex");
    let started = r#"{"type":"thread.started","thread_id":"thread-1"}"#;
    let command = r#"{"type":"item.started","item":{"id":"item_0","type":"command_execution","command":"sleep 60"}}"#;
    let done = r#"{"type":"item.completed","item":{"id":"item_1","type":"agent_message","text":"Both seen"}}"#;
    let bin = script(&dir, "codex", &format!(
        "p=$(cat)\nprintf '%s\\n---\\n' \"$p\" >> \"$log\"\nprintf '%s\\n' \"$*\" >> \"$log.argv\"\n\
         printf '%s\\n' '{started}'\n\
         if [ ! -f \"$log.second\" ]; then : > \"$log.second\"; printf '%s\\n' '{command}'; exec sleep 60; fi\n\
         printf '%s\\n' '{done}' '{{\"type\":\"turn.completed\"}}'\n"
    ));
    let mut rx = bus.subscribe();
    let record = state.db.get_session(&session_id).unwrap().unwrap();
    let turn = tokio::spawn(run_external_turn(state.clone(), session_id, record, dir.path().to_path_buf(),
        "start".into(), Some("codex/gpt".into()), ExternalEngineKind::Codex, bin, Default::default()));
    tokio::time::timeout(Duration::from_secs(10), async {
        while !matches!(rx.recv().await.unwrap(), SystemEvent::ToolStarted { .. }) {}
    })
    .await
    .expect("the command is running");

    let ids = [MessageId::new(), MessageId::new()];
    let mut pending = Vec::new();
    for (id, text) in ids.iter().zip(["first", "second"]) {
        let SteerStart::Pending(steer) = begin_steer(&state, session_id, *id, text.into(), true) else {
            panic!("steer not taken");
        };
        pending.push(tokio::spawn(steer.finish()));
    }
    let forceable = || waiting(&state, session_id).iter().filter(|m| m.can_force).count() == 2;
    tokio::time::timeout(Duration::from_secs(10), async {
        while !forceable() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("both wait");

    assert!(force_steer(&state, session_id, ids[0]));
    tokio::time::timeout(Duration::from_secs(10), turn).await.expect("process ended").unwrap();
    for steer in pending {
        assert_eq!(steer.await.unwrap(), SteerOutcome::Accepted);
    }
    let log = dir.path().join("stdin.log");
    tokio::time::timeout(Duration::from_secs(10), async {
        while !(std::fs::read_to_string(&log).is_ok_and(|s| s.contains("first\n\nsecond"))
            && !state.active_steers.read().unwrap().contains_key(&session_id))
        {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("follow-up turn");

    let argv = std::fs::read_to_string(dir.path().join("stdin.log.argv")).unwrap();
    assert!(argv.lines().nth(1).unwrap().contains("thread-1"), "resumed: {argv}");
    let session = state.db.get_session(&session_id).unwrap().unwrap();
    assert_eq!(session.status, SessionStatus::Idle);
}
