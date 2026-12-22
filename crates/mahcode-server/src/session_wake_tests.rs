//! Tests for the Project Bot worker wake-up subscriber.

use std::sync::Arc;
use std::time::Duration;

use chrono::Utc;
use mahcode_core::{Message, MessageId, Role, Session, SessionId, SessionStatus, SystemEvent};
use tokio::sync::mpsc;

use super::*;
use crate::automation_test_support::{PROJECT, harness};
use crate::db_bots::{BotRecord, DEFAULT_AUTO_COMPACT_TOKENS, DEFAULT_KEEP_RECENT_TURNS};
use crate::db::SessionStopSource;
use crate::db_workspaces::{NewWorkspace, WorkspaceKind, WorkspaceSetupState};

fn insert_test_session(
    state: &AppState,
    id: SessionId,
    title: &str,
    owner: Option<SessionId>,
    workspace_id: Option<&str>,
    status: SessionStatus,
) {
    let now = Utc::now();
    state
        .db
        .insert_session(&Session {
            id,
            project_id: PROJECT.into(),
            parent_session_id: None,
            agent: "Code".into(),
            title: Some(title.into()),
            status,
            messages: Vec::new(),
            created_at: now,
            updated_at: now,
        })
        .unwrap();
    if let Some(owner_id) = owner {
        state.db.set_session_owner(&id, Some(&owner_id)).unwrap();
    }
    if let Some(ws_id) = workspace_id {
        state.db.assign_session_to_workspace(&id, ws_id).unwrap();
    }
}

fn insert_bot(state: &AppState, bot_id: &str, session_id: SessionId, name: &str) -> BotRecord {
    insert_test_session(state, session_id, name, None, None, SessionStatus::Idle);
    let now = Utc::now().timestamp_millis();
    let bot = BotRecord {
        id: bot_id.into(),
        project_id: PROJECT.into(),
        session_id,
        name: name.into(),
        icon: "bot".into(),
        color: "purple".into(),
        instructions: "Manage workers.".into(),
        compactor_model: None,
        compactor_prompt: None,
        auto_compact_tokens: Some(DEFAULT_AUTO_COMPACT_TOKENS),
        keep_recent_turns: DEFAULT_KEEP_RECENT_TURNS,
        created_at: now,
        updated_at: now,
    };
    state.db.insert_bot(&bot).unwrap();
    bot
}

fn collector() -> (Deliver, mpsc::UnboundedReceiver<(SessionId, String)>) {
    let (tx, rx) = mpsc::unbounded_channel();
    let deliver: Deliver = Arc::new(move |session_id, text| {
        let tx = tx.clone();
        Box::pin(async move {
            let _ = tx.send((session_id, text));
        })
    });
    (deliver, rx)
}

async fn next(
    rx: &mut mpsc::UnboundedReceiver<(SessionId, String)>,
) -> Option<(SessionId, String)> {
    tokio::time::timeout(Duration::from_millis(250), rx.recv())
        .await
        .ok()
        .flatten()
}

#[tokio::test]
async fn wakes_bot_on_worker_completion_and_deduplicates() {
    let h = harness();
    let state = &h.state;
    let bot_sid = SessionId::new();
    let worker_sid = SessionId::new();
    insert_bot(state, "bot-1", bot_sid, "Chief");

    let ws = state
        .db
        .insert_workspace(&NewWorkspace {
            project_id: PROJECT,
            path: "/tmp/ws-feat",
            kind: WorkspaceKind::Managed,
            name: "feat-auth",
            display_name: None,
            base_ref: Some("main"),
            parent_workspace_id: None,
            created_by_session_id: None,
            note: "",
            setup_state: WorkspaceSetupState::Ok,
            sort_order: None,
        })
        .unwrap();

    insert_test_session(
        state,
        worker_sid,
        "Implement OAuth",
        Some(bot_sid),
        Some(&ws.id),
        SessionStatus::Completed,
    );

    // Long multi-byte assistant output to verify UTF-8 safe truncation <= 1200 chars.
    let long_output = "é".repeat(1500);
    state
        .db
        .insert_message(&Message {
            id: MessageId::new(),
            session_id: worker_sid,
            role: Role::Assistant,
            content: long_output,
            tool_calls: Vec::new(),
            tool_results: Vec::new(),
            thinking: None,
            token_usage: None,
            created_at: Utc::now(),
        })
        .unwrap();

    let (deliver, mut rx) = collector();
    let mut delivered = BoundedDedup::new(MAX_DEDUP_ENTRIES);

    handle_wake_event(
        state,
        WorkerWakeEvent::StatusChanged {
            session_id: worker_sid,
            status: SessionStatus::Completed,
        },
        &mut delivered,
        &deliver,
    );
    // Duplicate event with the same status_changed_at must not wake twice.
    handle_wake_event(
        state,
        WorkerWakeEvent::StatusChanged {
            session_id: worker_sid,
            status: SessionStatus::Completed,
        },
        &mut delivered,
        &deliver,
    );

    let (to, text) = next(&mut rx).await.expect("wake-up delivered");
    assert_eq!(to, bot_sid);
    let (header, body) = text.split_once('\n').expect("header + excerpt");
    assert_eq!(
        header,
        format!("[worker \"Implement OAuth\" ({worker_sid}, workspace: feat-auth) finished: completed]")
    );
    assert!(body.ends_with('…'));
    assert!(body.chars().count() <= WORKER_EXCERPT_MAX_CHARS + 1);
    assert!(next(&mut rx).await.is_none(), "duplicate event must not deliver twice");
}

#[tokio::test]
async fn wakes_bot_on_worker_fault_and_attention_events() {
    let h = harness();
    let state = &h.state;
    let bot_sid = SessionId::new();
    let worker_sid = SessionId::new();
    insert_bot(state, "bot-2", bot_sid, "Ops");
    insert_test_session(
        state,
        worker_sid,
        "Deploy Check",
        Some(bot_sid),
        None,
        SessionStatus::Faulted,
    );

    let (deliver, mut rx) = collector();
    let mut delivered = BoundedDedup::new(MAX_DEDUP_ENTRIES);

    handle_wake_event(
        state,
        WorkerWakeEvent::StatusChanged {
            session_id: worker_sid,
            status: SessionStatus::Faulted,
        },
        &mut delivered,
        &deliver,
    );
    let (_, fault_msg) = next(&mut rx).await.expect("fault wake-up");
    assert!(fault_msg.contains("finished: faulted"), "{fault_msg}");
    assert!(fault_msg.contains("workspace: "), "{fault_msg}");

    handle_wake_event(
        state,
        WorkerWakeEvent::Attention {
            session_id: worker_sid,
            reason: "question",
            summary: "Which branch should I merge?".into(),
            event_key: format!("question:{worker_sid}:call-1"),
        },
        &mut delivered,
        &deliver,
    );
    let (_, attn_msg) = next(&mut rx).await.expect("attention wake-up");
    assert_eq!(
        attn_msg,
        format!("[worker \"Deploy Check\" ({worker_sid}) needs input (question): Which branch should I merge?]")
    );
}

#[tokio::test]
async fn skips_non_bot_owners_and_stopped_bots() {
    let h = harness();
    let state = &h.state;

    // Non-bot owner session
    let plain_owner = SessionId::new();
    let plain_worker = SessionId::new();
    insert_test_session(state, plain_owner, "User Chat", None, None, SessionStatus::Idle);
    insert_test_session(
        state,
        plain_worker,
        "Worker A",
        Some(plain_owner),
        None,
        SessionStatus::Completed,
    );

    // Stopped bot owner
    let stopped_bot_sid = SessionId::new();
    let stopped_worker_sid = SessionId::new();
    insert_bot(state, "bot-stopped", stopped_bot_sid, "Paused");
    state
        .db
        .set_stop_latch(&stopped_bot_sid, SessionStopSource::ManualUser)
        .unwrap();
    insert_test_session(
        state,
        stopped_worker_sid,
        "Worker B",
        Some(stopped_bot_sid),
        None,
        SessionStatus::Completed,
    );

    let (deliver, mut rx) = collector();
    let mut delivered = BoundedDedup::new(MAX_DEDUP_ENTRIES);

    handle_wake_event(
        state,
        WorkerWakeEvent::StatusChanged {
            session_id: plain_worker,
            status: SessionStatus::Completed,
        },
        &mut delivered,
        &deliver,
    );
    handle_wake_event(
        state,
        WorkerWakeEvent::StatusChanged {
            session_id: stopped_worker_sid,
            status: SessionStatus::Completed,
        },
        &mut delivered,
        &deliver,
    );

    assert!(next(&mut rx).await.is_none());
}

#[tokio::test]
async fn loop_delivers_question_event_from_event_bus() {
    let h = harness();
    let state = h.state.clone();
    let bot_sid = SessionId::new();
    let worker_sid = SessionId::new();
    insert_bot(&state, "bot-loop", bot_sid, "Watcher");
    insert_test_session(
        &state,
        worker_sid,
        "Subtask",
        Some(bot_sid),
        None,
        SessionStatus::Running,
    );

    let (deliver, mut rx) = collector();
    let events = state.event_bus.subscribe();
    let permissions = state.permission_service.subscribe();
    let handle = tokio::spawn(run_session_wake_loop(state.clone(), events, permissions, deliver));

    let _ = state.event_bus.publish(SystemEvent::QuestionRequested {
        session_id: worker_sid,
        message_id: MessageId::new(),
        call_id: "q-42".into(),
        question: "Proceed with migration?".into(),
        options: Vec::new(),
        multi: false,
    });

    let (to, msg) = next(&mut rx).await.expect("question wake-up via bus");
    assert_eq!(to, bot_sid);
    assert!(msg.contains("needs input (question): Proceed with migration?"), "{msg}");

    handle.abort();
}

#[tokio::test]
async fn skips_bot_as_worker_to_prevent_bounce() {
    let h = harness();
    let state = &h.state;
    let owner_bot_sid = SessionId::new();
    let child_bot_sid = SessionId::new();
    insert_bot(state, "bot-owner", owner_bot_sid, "Owner");
    insert_bot(state, "bot-child", child_bot_sid, "ChildBot");
    state
        .db
        .set_session_owner(&child_bot_sid, Some(&owner_bot_sid))
        .unwrap();

    let (deliver, mut rx) = collector();
    let mut delivered = BoundedDedup::new(MAX_DEDUP_ENTRIES);

    handle_wake_event(
        state,
        WorkerWakeEvent::StatusChanged {
            session_id: child_bot_sid,
            status: SessionStatus::Completed,
        },
        &mut delivered,
        &deliver,
    );

    assert!(next(&mut rx).await.is_none());
}

#[test]
fn bounded_dedup_evicts_oldest_keys() {
    let mut dedup = BoundedDedup::new(2);
    assert!(dedup.insert("a".into()));
    assert!(!dedup.insert("a".into()));
    assert!(dedup.insert("b".into()));
    assert!(dedup.insert("c".into()));
    assert!(dedup.insert("a".into()), "oldest key should have been evicted");
}
