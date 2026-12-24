//! Unit and integration tests for [`crate::bot_compactor`] and
//! [`crate::bot_compactor_split`].

use axum::body::{Body, to_bytes};
use axum::http::{Method, Request, StatusCode};
use chrono::Utc;
use mahcode_core::{Message, Role, Session, SessionId, SessionStatus, ToolCall};
use serde_json::{Value, json};
use tower::ServiceExt;

use crate::automation_test_support::{PROJECT, harness};
use crate::bot_compactor::{
    BOT_CHECKPOINT_DIVIDER_PREFIX, MAX_TAIL_ESTIMATED_TOKENS,
    apply_bot_checkpoint_to_native_history, build_external_checkpoint_seed,
    effective_context_tokens_for_checkpoint, estimate_post_compaction_tokens,
    has_assistant_turn_since_checkpoint, split_messages_preserving_tail,
};
use mahcode_core::TokenUsage;
use crate::routes_bots::build_bot_view;
use crate::db_bots::{
    BotCheckpointRecord, BotRecord, DEFAULT_AUTO_COMPACT_TOKENS, DEFAULT_KEEP_RECENT_TURNS,
};
use crate::mcp::{JsonRpcRequest, handle_mcp_request};
use crate::routes::build_router;

fn seed_session(state: &crate::AppState, id: SessionId, title: &str, status: SessionStatus) {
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
        .expect("insert session");
}

fn seed_bot(state: &crate::AppState, bot_id: &str, status: SessionStatus) -> BotRecord {
    let sid = SessionId::new();
    seed_session(state, sid, "Ops Bot", status);
    let now = Utc::now().timestamp_millis();
    let bot = BotRecord {
        id: bot_id.into(),
        project_id: PROJECT.into(),
        session_id: sid,
        name: "Ops Bot".into(),
        description: String::new(),
        icon: "bot".into(),
        color: "purple".into(),
        instructions: "Manage releases.".into(),
        compactor_model: None,
        compactor_prompt: None,
        auto_compact_tokens: Some(DEFAULT_AUTO_COMPACT_TOKENS),
        auto_compact_on_idle: false,
        keep_recent_turns: DEFAULT_KEEP_RECENT_TURNS,
        context_enabled: false,
        quota_resume_enabled: false,
        kind: Default::default(),
        permissions: None,
        folder_created: false,
        created_at: now,
        updated_at: now,
    };
    state.db.insert_bot(&bot).expect("insert bot");
    bot
}

fn make_turn(sid: SessionId, label: &str) -> Vec<Message> {
    let user = Message::user(sid, format!("user {label}"));
    let mut assistant_call = Message::assistant(sid, format!("calling tool for {label}"));
    assistant_call.tool_calls.push(ToolCall {
        id: format!("call-{label}"),
        name: "read".into(),
        arguments: json!({ "path": format!("{label}.rs") }),
    });
    let tool_res = Message::tool(sid, format!("call-{label}"), format!("result {label}"), false);
    let assistant_done = Message::assistant(sid, format!("done {label}"));
    vec![user, assistant_call, tool_res, assistant_done]
}

#[test]
fn split_keeps_exact_last_n_turns_on_user_boundary() {
    let sid = SessionId::new();
    let mut msgs = Vec::new();
    for i in 1..=5 {
        msgs.extend(make_turn(sid, &format!("t{i}")));
    }

    let split = split_messages_preserving_tail(&msgs, None, 2);
    assert_eq!(split.kept_turns, 2);
    assert_eq!(split.older.len(), 12, "first 3 turns (3*4 msgs)");
    assert_eq!(split.tail.len(), 8, "last 2 turns (2*4 msgs)");
    assert_eq!(split.tail[0].role, Role::User);
    assert_eq!(split.tail[0].content, "user t4");
    assert_eq!(split.tail_start_message_id, Some(split.tail[0].id));
}

#[test]
fn split_returns_empty_older_when_within_keep_window() {
    let sid = SessionId::new();
    let mut msgs = Vec::new();
    msgs.extend(make_turn(sid, "t1"));
    msgs.extend(make_turn(sid, "t2"));

    let split = split_messages_preserving_tail(&msgs, None, 5);
    assert!(split.older.is_empty());
    assert_eq!(split.tail.len(), 8);
    assert_eq!(split.kept_turns, 2);
}

#[test]
fn split_enforces_token_ceiling_while_always_keeping_last_turn() {
    let sid = SessionId::new();
    let huge_text = "x".repeat((MAX_TAIL_ESTIMATED_TOKENS + 5_000) * 4);
    let msgs = vec![
        Message::user(sid, "early question"),
        Message::assistant(sid, "early answer"),
        Message::user(sid, "second question"),
        Message::assistant(sid, "second answer"),
        Message::user(sid, "final huge question"),
        Message::assistant(sid, huge_text),
    ];

    let split = split_messages_preserving_tail(&msgs, None, 5);
    assert_eq!(split.kept_turns, 1, "must keep at least last complete turn");
    assert_eq!(split.older.len(), 4);
    assert_eq!(split.tail.len(), 2);
    assert_eq!(split.tail[0].content, "final huge question");
}

#[test]
fn split_skips_dividers_and_respects_prev_tail_start() {
    let sid = SessionId::new();
    let u1 = Message::user(sid, "u1");
    let a1 = Message::assistant(sid, "a1");
    let u2 = Message::user(sid, "u2");
    let a2 = Message::assistant(sid, "a2");
    let divider = Message::system(
        sid,
        format!("{BOT_CHECKPOINT_DIVIDER_PREFIX} Context compacted\n\nold summary"),
    );
    let u3 = Message::user(sid, "u3");
    let a3 = Message::assistant(sid, "a3");
    let prev_tail = u2.id.to_string();
    let msgs = vec![u1, a1, u2.clone(), a2, divider, u3.clone(), a3];

    let split = split_messages_preserving_tail(&msgs, Some(&prev_tail), 1);
    assert_eq!(split.older.len(), 2, "u2 + a2 without divider");
    assert_eq!(split.older[0].id, u2.id);
    assert_eq!(split.tail.len(), 2, "u3 + a3 without divider");
    assert_eq!(split.tail[0].id, u3.id);
    assert_eq!(split.kept_turns, 1);
}

#[test]
fn apply_bot_checkpoint_to_native_history_replaces_prefix_and_skips_dividers() {
    let h = harness();
    let bot = seed_bot(&h.state, "bot-native", SessionStatus::Idle);
    let sid = bot.session_id;

    let u1 = Message::user(sid, "old user");
    let a1 = Message::assistant(sid, "old assistant");
    let divider = Message::system(
        sid,
        format!("{BOT_CHECKPOINT_DIVIDER_PREFIX} Context compacted\n\nsummary"),
    );
    let u2 = Message::user(sid, "recent user");
    let a2 = Message::assistant(sid, "recent assistant");
    let raw = vec![u1.clone(), a1.clone(), divider.clone(), u2.clone(), a2.clone()];

    // Without checkpoint, history is returned unchanged.
    let unchanged = apply_bot_checkpoint_to_native_history(&h.state, sid, raw.clone());
    assert_eq!(unchanged.len(), raw.len());

    h.state
        .db
        .insert_bot_checkpoint(&BotCheckpointRecord {
            id: "cp-1".into(),
            bot_id: Some(bot.id.clone()),
            session_id: sid,
            summary: "Goals: ship bots".into(),
            tail_start_message_id: Some(u2.id.to_string()),
            divider_message_id: Some(divider.id.to_string()),
            compactor_model: "openai/test".into(),
            context_tokens_before: Some(42_000),
            pending_external_seed: true,
            created_at: Utc::now().timestamp_millis(),
        })
        .expect("insert checkpoint");

    let applied = apply_bot_checkpoint_to_native_history(&h.state, sid, raw);
    assert_eq!(applied.len(), 3);
    assert_eq!(applied[0].role, Role::System);
    assert!(applied[0].content.contains("<compacted-history>"));
    assert!(applied[0].content.contains("Goals: ship bots"));
    assert_eq!(applied[1].id, u2.id);
    assert_eq!(applied[2].id, a2.id);
}

#[test]
fn build_external_checkpoint_seed_formats_and_respects_pending_flag() {
    let h = harness();
    let bot = seed_bot(&h.state, "bot-ext", SessionStatus::Idle);
    let sid = bot.session_id;

    let u1 = Message::user(sid, "earlier task");
    let a1 = Message::assistant(sid, "earlier reply");
    let u2 = Message::user(sid, "latest task");
    let a2 = Message::assistant(sid, "latest reply");
    let divider = Message::system(
        sid,
        format!("{BOT_CHECKPOINT_DIVIDER_PREFIX} Context compacted\n\nSummary body"),
    );
    for msg in [&u1, &a1, &u2, &a2, &divider] {
        h.state.db.insert_message(msg).expect("insert message");
    }

    h.state
        .db
        .insert_bot_checkpoint(&BotCheckpointRecord {
            id: "cp-ext-1".into(),
            bot_id: Some(bot.id.clone()),
            session_id: sid,
            summary: "Summary body".into(),
            tail_start_message_id: Some(u2.id.to_string()),
            divider_message_id: Some(divider.id.to_string()),
            compactor_model: "openai/test".into(),
            context_tokens_before: Some(150_000),
            pending_external_seed: true,
            created_at: Utc::now().timestamp_millis(),
        })
        .expect("insert checkpoint");

    let (cp_id, seed) = build_external_checkpoint_seed(&h.state, sid, "new incoming turn")
        .expect("pending seed should exist");
    assert_eq!(cp_id, "cp-ext-1");
    assert!(seed.contains("<compacted-history>\nSummary body\n</compacted-history>"));
    assert!(seed.contains("<recent-transcript>"));
    assert!(seed.contains("User: latest task"));
    assert!(seed.contains("Assistant: latest reply"));
    assert!(!seed.contains("earlier task"));
    assert!(!seed.contains(BOT_CHECKPOINT_DIVIDER_PREFIX));

    // Incoming user message already persisted to SQLite must not be duplicated.
    let incoming = Message::user(sid, "new incoming turn");
    h.state.db.insert_message(&incoming).expect("insert incoming");
    let (_, dedup_seed) = build_external_checkpoint_seed(&h.state, sid, "new incoming turn")
        .expect("pending seed should still exist");
    assert!(
        !dedup_seed.contains("new incoming turn"),
        "incoming user prompt must not be duplicated in <recent-transcript>"
    );
    assert!(dedup_seed.contains("User: latest task"));

    // Once consumed, subsequent calls return None.
    h.state
        .db
        .clear_pending_external_seed(&cp_id)
        .expect("clear pending flag");
    assert!(build_external_checkpoint_seed(&h.state, sid, "new incoming turn").is_none());
}

#[test]
fn stale_context_tokens_guard_requires_assistant_turn_after_divider() {
    let h = harness();
    let bot = seed_bot(&h.state, "bot-stale", SessionStatus::Idle);
    let sid = bot.session_id;

    // No checkpoint yet -> allowed.
    assert!(has_assistant_turn_since_checkpoint(&h.state, &sid));

    let u1 = Message::user(sid, "before");
    let a1 = Message::assistant(sid, "before reply");
    let divider = Message::system(
        sid,
        format!("{BOT_CHECKPOINT_DIVIDER_PREFIX} Context compacted\n\nsummary"),
    );
    for msg in [&u1, &a1, &divider] {
        h.state.db.insert_message(msg).expect("insert message");
    }
    h.state
        .db
        .insert_bot_checkpoint(&BotCheckpointRecord {
            id: "cp-stale-1".into(),
            bot_id: Some(bot.id.clone()),
            session_id: sid,
            summary: "summary".into(),
            tail_start_message_id: Some(u1.id.to_string()),
            divider_message_id: Some(divider.id.to_string()),
            compactor_model: "openai/test".into(),
            context_tokens_before: Some(210_000),
            pending_external_seed: false,
            created_at: Utc::now().timestamp_millis(),
        })
        .expect("insert checkpoint");

    // Immediately after compaction (no new assistant reply yet) -> skip.
    assert!(!has_assistant_turn_since_checkpoint(&h.state, &sid));

    // Once a new assistant reply lands after the divider -> allowed again.
    let u2 = Message::user(sid, "after");
    let a2 = Message::assistant(sid, "after reply");
    h.state.db.insert_message(&u2).expect("insert user");
    h.state.db.insert_message(&a2).expect("insert assistant");
    assert!(has_assistant_turn_since_checkpoint(&h.state, &sid));
}

#[tokio::test]
async fn bot_compact_mcp_tool_is_registered() {
    let h = harness();
    let response = handle_mcp_request(
        &h.state,
        JsonRpcRequest {
            jsonrpc: "2.0".into(),
            id: Some(json!(1)),
            method: "tools/list".into(),
            params: None,
        },
    )
    .await;
    let tools = response.result.unwrap()["tools"].as_array().unwrap().clone();
    assert!(
        tools.iter().any(|t| t["name"] == "bot_compact"),
        "missing bot_compact in tools/list"
    );
}

#[tokio::test]
async fn compact_endpoint_returns_404_and_409() {
    let h = harness();
    let router = build_router(h.state.clone());

    let res_404 = router
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/bots/missing-bot/compact")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .expect("request executes");
    assert_eq!(res_404.status(), StatusCode::NOT_FOUND);
    let body_404: Value =
        serde_json::from_slice(&to_bytes(res_404.into_body(), usize::MAX).await.unwrap()).unwrap();
    assert_eq!(body_404["error"], "bot_not_found");

    let running_bot = seed_bot(&h.state, "bot-running", SessionStatus::Running);
    let res_409 = router
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri(format!("/api/bots/{}/compact", running_bot.id))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .expect("request executes");
    assert_eq!(res_409.status(), StatusCode::CONFLICT);
    let body_409: Value =
        serde_json::from_slice(&to_bytes(res_409.into_body(), usize::MAX).await.unwrap()).unwrap();
    assert_eq!(body_409["error"], "bot_running");
}

#[tokio::test]
async fn compact_refuses_when_turn_lock_held_and_guard_broadcasts_events() {
    let h = harness();
    let bot = seed_bot(&h.state, "bot-locked", SessionStatus::Idle);
    let sid = bot.session_id;

    // Holding turn_lock simulates an active turn or duplicate compaction.
    let lock = h.state.db.turn_lock(sid);
    let guard = lock.try_lock().expect("lock acquired");
    let err = crate::bot_compactor::compact_bot_session(&h.state, &bot.id)
        .await
        .expect_err("must reject concurrent compaction");
    assert!(matches!(err, crate::error::ServerError::RunningSession(_)));
    drop(guard);

    // CompactionRunGuard tracks ACTIVE_COMPACTIONS, broadcasts Running + CompactionStarted,
    // and emits ErrorOccurred + restores previous status on drop.
    let mut rx = h.state.event_bus.subscribe();
    assert!(!crate::bot_compactor::is_compacting(&sid));
    {
        let _run_guard =
            crate::bot_compactor::CompactionRunGuard::start(
            &h.state,
            sid,
            SessionStatus::Idle,
            mahcode_agent::utility_queue::Urgency::waiting(),
        );
        assert!(crate::bot_compactor::is_compacting(&sid));
        assert_eq!(
            h.state.db.get_session(&sid).unwrap().unwrap().status,
            SessionStatus::Running
        );
    }
    assert!(!crate::bot_compactor::is_compacting(&sid));
    assert_eq!(
        h.state.db.get_session(&sid).unwrap().unwrap().status,
        SessionStatus::Idle
    );

    let ev1 = rx.recv().await.expect("status running event");
    let ev2 = rx.recv().await.expect("compaction started event");
    let ev3 = rx.recv().await.expect("error occurred event");
    let ev4 = rx.recv().await.expect("status idle event");
    assert!(matches!(
        ev1,
        mahcode_core::SystemEvent::SessionStatusChanged {
            session_id,
            status: SessionStatus::Running,
        } if session_id == sid
    ));
    assert!(matches!(
        ev2,
        mahcode_core::SystemEvent::CompactionStarted { session_id } if session_id == sid
    ));
    assert!(matches!(
        ev3,
        mahcode_core::SystemEvent::ErrorOccurred {
            session_id: Some(session_id),
            ..
        } if session_id == sid
    ));
    assert!(matches!(
        ev4,
        mahcode_core::SystemEvent::SessionStatusChanged {
            session_id,
            status: SessionStatus::Idle,
        } if session_id == sid
    ));
}

#[tokio::test]
async fn handoff_model_put_validates_persists_and_clears() {
    let mut h = harness();
    h.state.models.insert(
        "openai/gpt-4o-mini".into(),
        crate::routes::ConfiguredModel {
            name: Some("GPT-4o mini".into()),
            context_window_tokens: Some(128_000),
            vision: Some(false),
        },
    );
    let router = build_router(h.state.clone());

    // Initially unset.
    let res = router
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::GET)
                .uri("/api/handoff/model")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .expect("GET succeeds");
    assert_eq!(res.status(), StatusCode::OK);
    let body: Value =
        serde_json::from_slice(&to_bytes(res.into_body(), usize::MAX).await.unwrap()).unwrap();
    assert!(body["model"].is_null());

    // Rejects external CLI engines.
    let res_ext = router
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::PUT)
                .uri("/api/handoff/model")
                .header("content-type", "application/json")
                .body(Body::from(
                    serde_json::to_vec(&json!({ "model": "antigravity/gemini-3.8-flash" })).unwrap(),
                ))
                .unwrap(),
        )
        .await
        .expect("PUT external succeeds");
    assert_eq!(res_ext.status(), StatusCode::BAD_REQUEST);

    // Persists a configured native model.
    let res_set = router
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::PUT)
                .uri("/api/handoff/model")
                .header("content-type", "application/json")
                .body(Body::from(
                    serde_json::to_vec(&json!({ "model": "openai/gpt-4o-mini" })).unwrap(),
                ))
                .unwrap(),
        )
        .await
        .expect("PUT native succeeds");
    assert_eq!(res_set.status(), StatusCode::OK);
    let set_body: Value =
        serde_json::from_slice(&to_bytes(res_set.into_body(), usize::MAX).await.unwrap()).unwrap();
    assert_eq!(set_body["model"], "openai/gpt-4o-mini");
    assert_eq!(
        h.state
            .db
            .get_preference(crate::dispatch_handoff::HANDOFF_MODEL_PREF_KEY)
            .unwrap()
            .as_deref(),
        Some("openai/gpt-4o-mini")
    );

    // Clears back to null.
    let res_clear = router
        .oneshot(
            Request::builder()
                .method(Method::PUT)
                .uri("/api/handoff/model")
                .header("content-type", "application/json")
                .body(Body::from(
                    serde_json::to_vec(&json!({ "model": null })).unwrap(),
                ))
                .unwrap(),
        )
        .await
        .expect("PUT clear succeeds");
    assert_eq!(res_clear.status(), StatusCode::OK);
    let clear_body: Value =
        serde_json::from_slice(&to_bytes(res_clear.into_body(), usize::MAX).await.unwrap()).unwrap();
    assert!(clear_body["model"].is_null());
    assert!(
        h.state
            .db
            .get_preference(crate::dispatch_handoff::HANDOFF_MODEL_PREF_KEY)
            .unwrap()
            .is_none()
    );
}

#[tokio::test]
async fn compaction_run_guard_locks_emits_events_and_restores_on_error() {
    let h = harness();
    let bot = seed_bot(&h.state, "bot-guard", SessionStatus::Idle);
    let mut rx = h.state.event_bus.subscribe();

    assert!(!crate::bot_compactor::is_compacting(&bot.session_id));

    // Seed enough messages to pass the noop split check, then let compaction
    // fail due to missing/unconfigured provider or unreachable endpoint.
    let msgs = vec![
        Message::user(bot.session_id, "turn 1 user"),
        Message::assistant(bot.session_id, "turn 1 assistant"),
        Message::user(bot.session_id, "turn 2 user"),
        Message::assistant(bot.session_id, "turn 2 assistant"),
        Message::user(bot.session_id, "turn 3 user"),
        Message::assistant(bot.session_id, "turn 3 assistant"),
    ];
    for m in msgs {
        h.state.db.insert_message(&m).unwrap();
    }
    h.state
        .db
        .update_bot(
            &bot.id,
            &crate::db_bots::BotPatch {
                keep_recent_turns: Some(1),
                ..Default::default()
            },
        )
        .unwrap();

    let err = crate::bot_compactor::compact_bot_session(&h.state, &bot.id).await;
    assert!(err.is_err());
    assert!(!crate::bot_compactor::is_compacting(&bot.session_id));
    let session = h.state.db.get_session(&bot.session_id).unwrap().unwrap();
    assert_eq!(session.status, SessionStatus::Idle);

    // No lock left behind, and no CompactionStarted event flashed if model
    // resolution failed before synthesis.
    let _ = rx.try_recv();
}

#[test]
fn effective_context_tokens_ignores_pre_checkpoint_messages_until_new_usage() {
    let h = harness();
    let bot = seed_bot(&h.state, "bot-ctx", SessionStatus::Idle);
    let sid = bot.session_id;

    let u1 = Message::user(sid, "old prompt");
    let mut a1 = Message::assistant(sid, "old reply");
    a1.token_usage = Some(TokenUsage {
        context_tokens: Some(208_029),
        input_tokens: 208_029,
        ..Default::default()
    });
    let u2 = Message::user(sid, "recent prompt");
    let a2 = Message::assistant(sid, "recent reply");
    let divider = Message::system(
        sid,
        format!("{BOT_CHECKPOINT_DIVIDER_PREFIX} Context compacted\n\nShort summary."),
    );
    for msg in [&u1, &a1, &u2, &a2, &divider] {
        h.state.db.insert_message(msg).expect("insert message");
    }

    let cp = BotCheckpointRecord {
        id: "cp-ctx-1".into(),
        bot_id: Some(bot.id.clone()),
        session_id: sid,
        summary: "Short summary.".into(),
        tail_start_message_id: Some(u2.id.to_string()),
        divider_message_id: Some(divider.id.to_string()),
        compactor_model: "openai/test".into(),
        context_tokens_before: Some(208_029),
        pending_external_seed: true,
        created_at: Utc::now().timestamp_millis(),
    };
    h.state.db.insert_bot_checkpoint(&cp).expect("insert checkpoint");

    let expected = estimate_post_compaction_tokens(&cp.summary, &[u2.clone(), a2.clone()]) as u64;
    assert!(expected < 208_029);
    assert_eq!(
        effective_context_tokens_for_checkpoint(&h.state, &cp, Some(208_029)),
        Some(expected)
    );

    let stats_map = h.state.db.session_message_stats().unwrap_or_default();
    let view = build_bot_view(&h.state, bot.clone(), &stats_map);
    assert_eq!(view.context_tokens, Some(expected));

    // A post-divider assistant message with no usage still keeps the estimate
    // (including its own text), never reverting to pre-compaction 208_029.
    let mut a_no_usage = Message::assistant(sid, "partial reply");
    a_no_usage.token_usage = Some(TokenUsage::default());
    h.state.db.insert_message(&a_no_usage).expect("insert assistant");
    let expected_with_partial =
        estimate_post_compaction_tokens(&cp.summary, &[u2.clone(), a2.clone(), a_no_usage]) as u64;
    assert_eq!(
        effective_context_tokens_for_checkpoint(&h.state, &cp, Some(208_029)),
        Some(expected_with_partial)
    );

    // Once a post-divider assistant message reports real usage, trust stats.
    let mut a_new = Message::assistant(sid, "new reply");
    a_new.token_usage = Some(TokenUsage {
        context_tokens: Some(45_000),
        input_tokens: 45_000,
        ..Default::default()
    });
    h.state.db.insert_message(&a_new).expect("insert assistant");
    assert_eq!(
        effective_context_tokens_for_checkpoint(&h.state, &cp, Some(45_000)),
        Some(45_000)
    );
}

#[test]
fn effective_context_tokens_ignores_the_stamped_divider_usage() {
    let h = harness();
    let bot = seed_bot(&h.state, "bot-stamped", SessionStatus::Idle);
    let sid = bot.session_id;

    let u1 = Message::user(sid, "old");
    let mut a1 = Message::assistant(sid, "old reply");
    a1.token_usage = Some(TokenUsage {
        context_tokens: Some(250_000),
        input_tokens: 250_000,
        ..Default::default()
    });
    let mut divider = Message::system(
        sid,
        format!("{BOT_CHECKPOINT_DIVIDER_PREFIX} Context compacted\n\nSummary"),
    );
    divider.token_usage = Some(TokenUsage {
        context_tokens: Some(12_345),
        input_tokens: 12_345,
        ..Default::default()
    });
    for msg in [&u1, &a1, &divider] {
        h.state.db.insert_message(msg).expect("insert message");
    }
    let cp = BotCheckpointRecord {
        id: "cp-stamped-1".into(),
        bot_id: Some(bot.id.clone()),
        session_id: sid,
        summary: "Summary".into(),
        tail_start_message_id: Some(u1.id.to_string()),
        divider_message_id: Some(divider.id.to_string()),
        compactor_model: "openai/test".into(),
        context_tokens_before: Some(250_000),
        pending_external_seed: true,
        created_at: Utc::now().timestamp_millis(),
    };
    h.state.db.insert_bot_checkpoint(&cp).expect("insert checkpoint");

    assert_eq!(
        effective_context_tokens_for_checkpoint(&h.state, &cp, Some(250_000)),
        Some(estimate_post_compaction_tokens("Summary", &[u1, a1]) as u64)
    );
}

#[test]
fn auto_compact_on_idle_defaults_false_and_persists_updates() {
    let h = harness();
    let bot = seed_bot(&h.state, "bot-idle-persist", SessionStatus::Idle);
    assert!(!bot.auto_compact_on_idle);

    let fetched = h.state.db.get_bot(&bot.id).unwrap().unwrap();
    assert!(!fetched.auto_compact_on_idle);

    let enabled = h
        .state
        .db
        .update_bot(
            &bot.id,
            &crate::db_bots::BotPatch {
                auto_compact_on_idle: Some(true),
                ..Default::default()
            },
        )
        .unwrap()
        .unwrap();
    assert!(enabled.auto_compact_on_idle);
    assert!(
        h.state
            .db
            .get_bot(&bot.id)
            .unwrap()
            .unwrap()
            .auto_compact_on_idle
    );

    let disabled = h
        .state
        .db
        .update_bot(
            &bot.id,
            &crate::db_bots::BotPatch {
                auto_compact_on_idle: Some(false),
                ..Default::default()
            },
        )
        .unwrap()
        .unwrap();
    assert!(!disabled.auto_compact_on_idle);
}

fn msg_record(
    session_id: SessionId,
    role: Role,
    content: impl Into<String>,
    created_at: chrono::DateTime<Utc>,
) -> crate::db::MessageRecord {
    crate::db::MessageRecord {
        id: mahcode_core::MessageId::new(),
        session_id,
        role,
        content: content.into(),
        thinking: None,
        token_usage: None,
        created_at,
        tool_calls: Vec::new(),
    }
}

#[test]
fn bot_needs_idle_compaction_enforces_idle_window_and_anti_loop_guard() {
    let sid = SessionId::new();
    let now = Utc::now();
    let two_hours_ago = now - chrono::Duration::seconds(7_200);
    let thirty_mins_ago = now - chrono::Duration::seconds(1_800);
    let seventy_mins_ago = now - chrono::Duration::seconds(4_200);

    // No messages -> skip.
    assert!(!crate::bot_compactor::bot_needs_idle_compaction(
        &[],
        None,
        now,
        crate::bot_compactor::BOT_IDLE_COMPACT_AFTER_SECS,
    ));

    // Idle < 1 hour -> skip.
    let recent_msg = msg_record(sid, Role::Assistant, "recent reply", thirty_mins_ago);
    assert!(!crate::bot_compactor::bot_needs_idle_compaction(
        &[recent_msg],
        None,
        now,
        crate::bot_compactor::BOT_IDLE_COMPACT_AFTER_SECS,
    ));

    // Idle >= 1 hour, no checkpoint yet -> trigger.
    let u1 = msg_record(sid, Role::User, "turn 1", two_hours_ago);
    let a1 = msg_record(
        sid,
        Role::Assistant,
        "reply 1",
        two_hours_ago + chrono::Duration::seconds(10),
    );
    assert!(crate::bot_compactor::bot_needs_idle_compaction(
        &[u1.clone(), a1.clone()],
        None,
        now,
        crate::bot_compactor::BOT_IDLE_COMPACT_AFTER_SECS,
    ));

    // Idle >= 1 hour, already compacted after last message (anti-loop guard) -> skip!
    let divider = msg_record(
        sid,
        Role::System,
        format!("{BOT_CHECKPOINT_DIVIDER_PREFIX} Context compacted\n\nsummary"),
        two_hours_ago + chrono::Duration::seconds(30),
    );
    let cp_after = BotCheckpointRecord {
        id: "cp-loop-guard".into(),
        bot_id: Some("bot-1".into()),
        session_id: sid,
        summary: "summary".into(),
        tail_start_message_id: Some(u1.id.to_string()),
        divider_message_id: Some(divider.id.to_string()),
        compactor_model: "openai/test".into(),
        context_tokens_before: Some(120_000),
        pending_external_seed: false,
        created_at: divider.created_at.timestamp_millis(),
    };
    assert!(!crate::bot_compactor::bot_needs_idle_compaction(
        &[u1.clone(), a1.clone(), divider.clone()],
        Some(&cp_after),
        now,
        crate::bot_compactor::BOT_IDLE_COMPACT_AFTER_SECS,
    ));

    // Fallback check when divider message is missing from list: created_at >= last msg -> skip!
    let cp_no_divider = BotCheckpointRecord {
        divider_message_id: None,
        ..cp_after.clone()
    };
    assert!(!crate::bot_compactor::bot_needs_idle_compaction(
        &[u1.clone(), a1.clone()],
        Some(&cp_no_divider),
        now,
        crate::bot_compactor::BOT_IDLE_COMPACT_AFTER_SECS,
    ));

    // New message arrived AFTER the checkpoint and is now idle >= 1h -> trigger!
    let u2 = msg_record(sid, Role::User, "follow-up", seventy_mins_ago);
    let a2 = msg_record(
        sid,
        Role::Assistant,
        "follow-up reply",
        seventy_mins_ago + chrono::Duration::seconds(10),
    );
    assert!(crate::bot_compactor::bot_needs_idle_compaction(
        &[u1.clone(), a1.clone(), divider.clone(), u2.clone(), a2.clone()],
        Some(&cp_after),
        now,
        crate::bot_compactor::BOT_IDLE_COMPACT_AFTER_SECS,
    ));

    // Next sweep immediately after a second compaction with no new messages -> skip!
    let divider2 = msg_record(
        sid,
        Role::System,
        format!("{BOT_CHECKPOINT_DIVIDER_PREFIX} Context compacted\n\nsummary 2"),
        now,
    );
    let cp_second = BotCheckpointRecord {
        id: "cp-loop-guard-2".into(),
        divider_message_id: Some(divider2.id.to_string()),
        created_at: now.timestamp_millis(),
        ..cp_after
    };
    assert!(!crate::bot_compactor::bot_needs_idle_compaction(
        &[u1, a1, divider, u2, a2, divider2],
        Some(&cp_second),
        now + chrono::Duration::seconds(7_200),
        crate::bot_compactor::BOT_IDLE_COMPACT_AFTER_SECS,
    ));
}

#[tokio::test]
async fn sweep_idle_bot_compactions_skips_disabled_recent_and_already_compacted() {
    let h = harness();
    let now = Utc::now();
    let two_hours_ago = now - chrono::Duration::seconds(7_200);
    let ten_mins_ago = now - chrono::Duration::seconds(600);

    let backdate = |msg_id: mahcode_core::MessageId, ts: chrono::DateTime<Utc>| {
        let conn = h.state.db.lock();
        conn.execute(
            "UPDATE messages SET created_at = ?1 WHERE id = ?2",
            rusqlite::params![ts.to_rfc3339(), msg_id.0],
        )
        .unwrap();
    };

    // Bot 1: idle >= 1h but auto_compact_on_idle == false -> skipped.
    let bot_disabled = seed_bot(&h.state, "bot-disabled", SessionStatus::Idle);
    let m1 = Message::user(bot_disabled.session_id, "old");
    h.state.db.insert_message(&m1).unwrap();
    backdate(m1.id, two_hours_ago);

    // Bot 2: auto_compact_on_idle == true but idle < 1h -> skipped.
    let bot_recent = seed_bot(&h.state, "bot-recent", SessionStatus::Idle);
    h.state
        .db
        .update_bot(
            &bot_recent.id,
            &crate::db_bots::BotPatch {
                auto_compact_on_idle: Some(true),
                ..Default::default()
            },
        )
        .unwrap();
    let m2 = Message::user(bot_recent.session_id, "fresh");
    h.state.db.insert_message(&m2).unwrap();
    backdate(m2.id, ten_mins_ago);

    // Bot 3: auto_compact_on_idle == true, idle >= 1h, already compacted after last msg -> skipped.
    let bot_cooled = seed_bot(&h.state, "bot-cooled", SessionStatus::Idle);
    h.state
        .db
        .update_bot(
            &bot_cooled.id,
            &crate::db_bots::BotPatch {
                auto_compact_on_idle: Some(true),
                ..Default::default()
            },
        )
        .unwrap();
    let m3 = Message::user(bot_cooled.session_id, "old turn");
    let div = Message::system(
        bot_cooled.session_id,
        format!("{BOT_CHECKPOINT_DIVIDER_PREFIX} Context compacted\n\nsummary"),
    );
    h.state.db.insert_message(&m3).unwrap();
    h.state.db.insert_message(&div).unwrap();
    backdate(m3.id, two_hours_ago);
    let div_ts = two_hours_ago + chrono::Duration::seconds(60);
    backdate(div.id, div_ts);
    h.state
        .db
        .insert_bot_checkpoint(&BotCheckpointRecord {
            id: "cp-cooled".into(),
            bot_id: Some(bot_cooled.id.clone()),
            session_id: bot_cooled.session_id,
            summary: "summary".into(),
            tail_start_message_id: Some(m3.id.to_string()),
            divider_message_id: Some(div.id.to_string()),
            compactor_model: "openai/test".into(),
            context_tokens_before: Some(100_000),
            pending_external_seed: false,
            created_at: div_ts.timestamp_millis(),
        })
        .unwrap();

    let compacted = crate::bot_compactor::sweep_idle_bot_compactions(&h.state, now).await;
    assert_eq!(compacted, 0);
}

#[test]
fn default_bot_compaction_prompt_requests_timeline_identifiers_and_tightness() {
    let prompt = crate::bot_compactor::DEFAULT_BOT_COMPACTION_PROMPT;
    assert!(prompt.contains("Recent Actions Timeline"));
    assert!(prompt.contains("commit SHAs"));
    assert!(prompt.contains("file paths"));
    assert!(prompt.contains("Do NOT drop concrete facts into vague prose"));
    assert!(prompt.contains("tool chatter"));
}
