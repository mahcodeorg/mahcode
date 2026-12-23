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
        description: String::new(),
        icon: "bot".into(),
        color: "purple".into(),
        instructions: "Manage workers.".into(),
        compactor_model: None,
        compactor_prompt: None,
        auto_compact_tokens: Some(DEFAULT_AUTO_COMPACT_TOKENS),
        auto_compact_on_idle: false,
        keep_recent_turns: DEFAULT_KEEP_RECENT_TURNS,
        context_enabled: false,
        quota_resume_enabled: false,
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

#[tokio::test]
async fn loop_wakes_bot_when_worker_finishes_idle_completed() {
    let h = harness();
    let state = h.state.clone();
    let bot_sid = SessionId::new();
    let worker_sid = SessionId::new();
    insert_bot(&state, "bot-ag", bot_sid, "Manager");
    insert_test_session(
        &state,
        worker_sid,
        "Antigravity Worker",
        Some(bot_sid),
        None,
        SessionStatus::Running,
    );
    state
        .db
        .update_session_selected_model(&worker_sid, Some("antigravity/gemini-helium-medium"))
        .unwrap();
    state
        .db
        .insert_message(&Message {
            id: MessageId::new(),
            session_id: worker_sid,
            role: Role::Assistant,
            content: "All checks passed and PR ready.".into(),
            tool_calls: Vec::new(),
            tool_results: Vec::new(),
            thinking: None,
            token_usage: None,
            created_at: Utc::now(),
        })
        .unwrap();
    // External and native turns persist `status = Idle, last_outcome = "completed"`
    // before publishing `SessionStatusChanged { status: Idle }`.
    state
        .db
        .finish_session_run(&worker_sid, SessionStatus::Idle, "completed")
        .unwrap();

    let (deliver, mut rx) = collector();
    let events = state.event_bus.subscribe();
    let permissions = state.permission_service.subscribe();
    let handle = tokio::spawn(run_session_wake_loop(state.clone(), events, permissions, deliver));

    let _ = state.event_bus.publish(SystemEvent::SessionStatusChanged {
        session_id: worker_sid,
        status: SessionStatus::Idle,
    });
    // Re-emitting the same Idle completion transition must deduplicate.
    let _ = state.event_bus.publish(SystemEvent::SessionStatusChanged {
        session_id: worker_sid,
        status: SessionStatus::Idle,
    });

    let (to, msg) = next(&mut rx).await.expect("wake-up delivered for idle+completed worker");
    assert_eq!(to, bot_sid);
    let (header, body) = msg.split_once('\n').expect("header + excerpt");
    assert!(
        header.starts_with(&format!("[worker \"Antigravity Worker\" ({worker_sid}, workspace: "))
            && header.ends_with(") finished: completed]"),
        "unexpected header: {header}"
    );
    assert_eq!(body, "All checks passed and PR ready.");
    assert!(next(&mut rx).await.is_none(), "duplicate idle+completed event must not deliver twice");

    handle.abort();
}

#[tokio::test]
async fn loop_skips_idle_worker_when_not_completed() {
    let h = harness();
    let state = h.state.clone();
    let bot_sid = SessionId::new();
    insert_bot(&state, "bot-idle-skip", bot_sid, "Manager");

    let cancelled = SessionId::new();
    let input_required = SessionId::new();
    let fresh_idle = SessionId::new();
    insert_test_session(&state, cancelled, "Cancelled", Some(bot_sid), None, SessionStatus::Running);
    insert_test_session(&state, input_required, "Question", Some(bot_sid), None, SessionStatus::Running);
    insert_test_session(&state, fresh_idle, "Fresh", Some(bot_sid), None, SessionStatus::Idle);

    state
        .db
        .finish_session_run(&cancelled, SessionStatus::Idle, "cancelled")
        .unwrap();
    state
        .db
        .finish_session_run(&input_required, SessionStatus::Idle, "input_required")
        .unwrap();

    let (deliver, mut rx) = collector();
    let events = state.event_bus.subscribe();
    let permissions = state.permission_service.subscribe();
    let handle = tokio::spawn(run_session_wake_loop(state.clone(), events, permissions, deliver));

    for sid in [cancelled, input_required, fresh_idle] {
        let _ = state.event_bus.publish(SystemEvent::SessionStatusChanged {
            session_id: sid,
            status: SessionStatus::Idle,
        });
    }

    assert!(
        next(&mut rx).await.is_none(),
        "cancelled, input_required, and fresh idle workers must not emit completion wake-ups"
    );

    handle.abort();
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

#[test]
fn queued_worker_wake_sorts_after_running_turn_assistant_reply() {
    let h = harness();
    let state = &h.state;
    let bot_sid = SessionId::new();
    insert_bot(state, "bot-order", bot_sid, "Manager");

    let base = Utc::now() - chrono::Duration::seconds(10);
    let t0 = base;
    let t1 = base + chrono::Duration::milliseconds(100);
    let t2 = base + chrono::Duration::milliseconds(500);
    let t3 = base + chrono::Duration::milliseconds(900);

    let insert = |role: Role, content: &str, created_at| {
        let msg = Message {
            id: MessageId::new(),
            session_id: bot_sid,
            role,
            content: content.into(),
            tool_calls: Vec::new(),
            tool_results: Vec::new(),
            thinking: None,
            token_usage: None,
            created_at,
        };
        state.db.insert_message(&msg).unwrap();
        msg.id
    };

    // Turn 1 user message at T0.
    insert(Role::User, "User 1", t0);
    // Worker wake-up arrives while Turn 1 is still mid-turn (T1).
    let worker_wake_id = insert(Role::User, "[worker \"w\" finished: completed]", t1);
    // Turn 1 assistant reply persists later at T2 > T1.
    insert(Role::Assistant, "Assistant 1", t2);

    // Before bumping, the race puts the wake-up ahead of Assistant 1.
    let before: Vec<_> = state
        .db
        .list_messages(&bot_sid)
        .unwrap()
        .into_iter()
        .map(|m| m.content)
        .collect();
    assert_eq!(
        before,
        vec![
            "User 1",
            "[worker \"w\" finished: completed]",
            "Assistant 1",
        ]
    );

    // Turn 2 bumps the queued/deferred wake-up strictly after the latest message.
    let bumped = state
        .db
        .bump_message_after_latest(&bot_sid, &worker_wake_id)
        .unwrap()
        .expect("wake message exists");
    assert!(bumped > t2, "expected bumped timestamp > T2, got {bumped} vs {t2}");

    // Turn 2 assistant reply persists at T3 (or strictly after bumped).
    let assistant2_at = t3.max(bumped + chrono::Duration::microseconds(1));
    insert(Role::Assistant, "Assistant 2", assistant2_at);

    let after: Vec<_> = state
        .db
        .list_messages(&bot_sid)
        .unwrap()
        .into_iter()
        .map(|m| m.content)
        .collect();
    assert_eq!(
        after,
        vec![
            "User 1",
            "Assistant 1",
            "[worker \"w\" finished: completed]",
            "Assistant 2",
        ]
    );
}

#[test]
fn external_turn_accum_keeps_assistant_before_mid_turn_steer() {
    let h = harness();
    let state = &h.state;
    let bot_sid = SessionId::new();
    insert_bot(state, "bot-accum-order", bot_sid, "Manager");

    let t0 = Utc::now() - chrono::Duration::seconds(5);
    let user1 = Message {
        id: MessageId::new(),
        session_id: bot_sid,
        role: Role::User,
        content: "User 1".into(),
        tool_calls: Vec::new(),
        tool_results: Vec::new(),
        thinking: None,
        token_usage: None,
        created_at: t0,
    };
    state.db.insert_message(&user1).unwrap();

    // Assistant 1 begins streaming, then a steer is persisted at T1 before Result flushes it.
    let mut accum = crate::external_turn::TurnAccum::default();
    accum.mark_started();
    accum.content.push_str("Assistant 1");

    let steer_at = Utc::now();
    accum.clamp_started_before(steer_at);
    let steer = Message {
        id: MessageId::new(),
        session_id: bot_sid,
        role: Role::User,
        content: "[worker \"w\" finished: completed]".into(),
        tool_calls: Vec::new(),
        tool_results: Vec::new(),
        thinking: None,
        token_usage: None,
        created_at: steer_at,
    };
    state.db.insert_message(&steer).unwrap();

    // Result arrives later and flushes Assistant 1.
    accum.flush(state, bot_sid);

    let assistant2 = Message {
        id: MessageId::new(),
        session_id: bot_sid,
        role: Role::Assistant,
        content: "Assistant 2".into(),
        tool_calls: Vec::new(),
        tool_results: Vec::new(),
        thinking: None,
        token_usage: None,
        created_at: steer_at + chrono::Duration::milliseconds(10),
    };
    state.db.insert_message(&assistant2).unwrap();

    let ordered: Vec<_> = state
        .db
        .list_messages(&bot_sid)
        .unwrap()
        .into_iter()
        .map(|m| m.content)
        .collect();
    assert_eq!(
        ordered,
        vec![
            "User 1",
            "Assistant 1",
            "[worker \"w\" finished: completed]",
            "Assistant 2",
        ]
    );
}

/// The database stores microseconds: a start that is only nanoseconds before
/// the steer ties with it, and the steer (inserted first) would sort first.
#[test]
fn turn_accum_clamps_start_within_the_same_microsecond_as_a_steer() {
    let h = harness();
    let state = &h.state;
    let bot_sid = SessionId::new();
    insert_bot(state, "bot-accum-micro", bot_sid, "Manager");

    let at = |nanos| chrono::DateTime::from_timestamp(1_700_000_000, nanos).unwrap();
    let mut accum = crate::external_turn::TurnAccum::default();
    accum.content.push_str("Assistant");
    accum.created_at = Some(at(5_000_100));
    let steer_at = at(5_000_900);
    accum.clamp_started_before(steer_at);
    assert!(accum.created_at.unwrap().timestamp_micros() < steer_at.timestamp_micros());

    let mut steer = Message::user(bot_sid, "Steer");
    steer.created_at = steer_at;
    state.db.insert_message(&steer).unwrap();
    accum.flush(state, bot_sid);

    let ordered: Vec<_> = state
        .db
        .list_messages(&bot_sid)
        .unwrap()
        .into_iter()
        .map(|m| m.content)
        .collect();
    assert_eq!(ordered, vec!["Assistant", "Steer"]);
}

#[tokio::test]
async fn create_session_reports_parent_notification_only_for_bot_parents() {
    let h = harness();
    let state = &h.state;
    let bot_sid = SessionId::new();
    insert_bot(state, "bot-notify", bot_sid, "Chief");
    let plain_sid = SessionId::new();
    insert_test_session(state, plain_sid, "Plain", None, None, SessionStatus::Idle);

    for (parent, expected) in [(bot_sid, Some(true)), (plain_sid, None)] {
        let args = serde_json::json!({ "parent_session_id": parent.to_string() });
        let created = crate::mcp_tools::handle_create_session(state, args.as_object().unwrap())
            .await
            .unwrap();
        assert_eq!(created["parent_notified"].as_bool(), expected);
    }
}

#[test]
fn wait_tool_texts_exempt_bot_parents_from_waiting() {
    let catalog = crate::mcp_tools::tools_catalog();
    for name in ["wait_for_session", "wait_idle", "get_session_status", "send_message"] {
        let tool = catalog.iter().find(|t| t["name"] == name).unwrap();
        let description = tool["description"].as_str().unwrap();
        assert!(description.contains("Project Bot"), "{name}");
        assert!(description.contains("parents"), "{name}");
    }
}
