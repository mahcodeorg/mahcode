//! Tests for the Antigravity follow-up watcher.
//!
//! Lives in a sibling file per the project's mandatory test-separation rule.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use chrono::Utc;
use mahcode_core::{Message, ProcessEngine, ProcessStatus, Role, SessionId};
use serde_json::json;
use tokio::sync::broadcast::error::RecvError;

use super::*;
use crate::antigravity_followup::spawn_followup_watcher;
use crate::antigravity_followup::FollowupConfig;

const CONV: &str = "11111111-1111-4111-8111-111111111111";

/// Build an AppState with an in-memory DB and an in-memory process registry,
/// mirroring `crates/mahcode-server/src/routes_tests.rs`. Returns the state
/// and the session id inserted into it.
fn test_state() -> (AppState, SessionId) {
    let db = Arc::new(crate::Database::open_in_memory().expect("in-memory database opens"));
    db.insert_project(&crate::db::ProjectRecord {
        id: "test-proj".to_string(),
        path: "/tmp".to_string(),
        name: "test".to_string(),
        created_at: Utc::now(),
    })
    .expect("project insert");

    let session_id = SessionId::new();
    let mut session = mahcode_core::Session::new("antigravity", "test-proj", None);
    session.id = session_id;
    session.title = Some("followup session".to_string());
    db.insert_session(&session).expect("session insert");
    db.bind_engine_conversation(&session_id, "antigravity", CONV)
        .expect("bind antigravity conversation");
    // The watcher skips while a mahcode turn is running; set the session idle
    // so it will tail the transcript.
    db.update_session_status(&session_id, mahcode_core::SessionStatus::Idle)
        .expect("set idle");
    let user_msg = Message::user(session_id, "run a task");
    db.insert_message(&user_msg).expect("user message insert");

    let state = AppState {
        db: Arc::clone(&db),
        transcript_mgr: Arc::new(crate::TranscriptManager::new(std::env::temp_dir())),
        active_cancellations: Default::default(),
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
        event_bus: Default::default(),
        relay: Default::default(),
        web_provider: Arc::new(crate::web_provider::WebProvider::unavailable_for_tests()),
        antigravity_quota: crate::antigravity_quota::AntigravityQuotaCache::new(),
        opencode_quota: crate::opencode_quota::OpenCodeQuotaCache::new(),
        processes: crate::process_registry::ProcessRegistry::in_memory_for_tests(),
        terminals: std::sync::Arc::new(crate::terminals::TerminalRegistry::in_memory_for_tests()),
    };
    (state, session_id)
}

/// Register a running Antigravity background process for `session_id`.
fn register_ag_process(state: &AppState, session_id: SessionId) {
    let mut process = mahcode_core::BackgroundProcess::new(
        "agy-11111111-task-229".to_string(),
        session_id,
        ProcessEngine::Antigravity,
        "run a long command".to_string(),
    );
    process.status = ProcessStatus::Running;
    state.processes.register(process).expect("register AG process");
}

fn system_message_line(sender: &str, content: &str) -> String {
    json!({
        "step_index": 10,
        "type": "SYSTEM_MESSAGE",
        "status": "DONE",
        "created_at": "2026-11-16T20:09:45Z",
        "content": format!("[Message] timestamp=2026-11-16T20:09:45Z sender={sender} priority=MESSAGE_PRIORITY_HIGH content={content}"),
    })
    .to_string()
}

fn planner_response_line(content: &str) -> String {
    json!({
        "step_index": 11,
        "type": "PLANNER_RESPONSE",
        "status": "DONE",
        "created_at": "2026-11-16T20:09:46Z",
        "content": content,
    })
    .to_string()
}

/// Write `lines` to the AG transcript under a temp `HOME`, returning the
/// transcript path. Sets `HOME` for the duration of the test (caller must
/// restore it).
fn make_transcript(home: &std::path::Path, lines: &[String]) -> PathBuf {
    let logs = home
        .join(".gemini")
        .join("antigravity-cli")
        .join("brain")
        .join(CONV)
        .join(".system_generated")
        .join("logs");
    std::fs::create_dir_all(&logs).unwrap();
    let transcript = logs.join("transcript_full.jsonl");
    std::fs::write(&transcript, lines.join("\n") + "\n").unwrap();
    transcript
}

#[tokio::test]
async fn watcher_applies_completion_and_publishs_history_changed() {
    let (state, session_id) = test_state();
    register_ag_process(&state, session_id);
    // The engine turn that started the task ended and stamped its sync point.
    state
        .db
        .establish_engine_identity(&session_id, "antigravity", "antigravity/gemini-pro")
        .unwrap();

    let home = std::env::temp_dir().join(format!("followup-home-{}", session_id));
    let transcript = make_transcript(&home, &[]);
    // Start from a truly empty file so the watcher's initial byte offset is 0
    // and subsequent writes are read from the beginning.
    std::fs::write(&transcript, "").unwrap();

    let config = FollowupConfig {
        conv_id: CONV.to_string(),
        transcript: transcript.clone(),
        poll: Duration::from_millis(20),
        max_lifetime: Duration::from_secs(5),
    };

    let mut rx = state.event_bus.subscribe();
    assert!(crate::antigravity_followup::spawn_watcher(state.clone(), session_id, config));
    // Second call while active is a no-op.
    assert!(!spawn_followup_watcher(state.clone(), session_id, CONV.to_string()));

    // Yield once so the spawned watcher captures its initial byte offset
    // (empty file) before we append more content.
    tokio::time::sleep(Duration::from_millis(50)).await;

    // Append the SYSTEM_MESSAGE completion + a PLANNER_RESPONSE reply. Because
    // the watcher captured its offset at spawn (empty file), this write is
    // seen as growth.
    let line1 = system_message_line(
        &format!("{CONV}/task-229"),
        "Task id \"{CONV}/task-229\" finished with result:\\nCommand exited with code 0.\\n",
    );
    let line2 = planner_response_line("I'm back with the result.");
    std::fs::write(&transcript, format!("{line1}\n{line2}\n")).unwrap();

    // Wait for the history-changed event (sync wrote at least one assistant message).
    let mut seen = false;
    for _ in 0..300 {
        match tokio::time::timeout(Duration::from_millis(100), rx.recv()).await {
            Ok(Ok(SystemEvent::SessionHistoryChanged { session_id: sid })) if sid == session_id => {
                seen = true;
                break;
            }
            Ok(Ok(_)) => {}
            Ok(Err(RecvError::Lagged(_))) => {}
            Ok(Err(RecvError::Closed)) => break,
            Err(_) => {} // timeout on this iteration, keep trying
        }
    }
    assert!(seen, "expected a SessionHistoryChanged event");

    // The process should now be Exited with code 0.
    let processes = state.processes.list(session_id);
    let ag = processes
        .iter()
        .find(|p| p.engine == ProcessEngine::Antigravity)
        .expect("AG process present");
    assert_eq!(ag.status, ProcessStatus::Exited);
    assert_eq!(ag.exit_code, Some(0));

    // The self-woken reply moved the sync point, so it is never replayed to
    // the engine as catch-up.
    let synced = state
        .db
        .engine_binding(&session_id, "antigravity")
        .unwrap()
        .unwrap()
        .synced_at;
    assert!(synced.is_some(), "follow-up sync bumps binding synced_at");
    let messages = state.db.list_messages(&session_id).unwrap();
    let after: Vec<_> = messages.into_iter().filter(|m| Some(m.created_at) > synced).collect();
    assert!(crate::engine_catch_up::catch_up_block(&after, &Default::default(), "next", 50_000).is_none());

    // A new assistant message should be in the DB.
    let messages = state.db.list_messages(&session_id).unwrap();
    assert!(
        messages.iter().any(|m| m.role == Role::Assistant && m.content == "I'm back with the result.")
    );

    // Watcher exits after idle ticks (no AG running, no growth for 3 ticks).
    // Then re-spawning should succeed (set cleared).
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(crate::antigravity_followup::spawn_watcher(
        state.clone(),
        session_id,
        FollowupConfig {
            conv_id: CONV.to_string(),
            transcript: transcript.clone(),
            poll: Duration::from_millis(20),
            max_lifetime: Duration::from_secs(5),
        },
    ));

    let _ = std::fs::remove_dir_all(&home);
}

#[tokio::test]
async fn watcher_skips_while_session_running() {
    let (state, session_id) = test_state();
    state
        .db
        .update_session_status(&session_id, mahcode_core::SessionStatus::Running)
        .expect("set running");

    let home = std::env::temp_dir().join(format!("followup-home2-{}", session_id));
    let transcript = make_transcript(&home, &[]);
    let _ = transcript;

    let mut rx = state.event_bus.subscribe();
    let config = FollowupConfig {
        conv_id: CONV.to_string(),
        transcript: transcript.clone(),
        poll: Duration::from_millis(20),
        max_lifetime: Duration::from_secs(3),
    };
    assert!(crate::antigravity_followup::spawn_watcher(state.clone(), session_id, config));

    // Even with transcript growth, no history-changed event while running.
    let line = planner_response_line("should not be synced yet");
    make_transcript(&home, &[line]);
    tokio::time::sleep(Duration::from_millis(150)).await;

    assert!(rx.try_recv().is_err(), "no event while session is running");
    let _ = std::fs::remove_dir_all(&home);
}
