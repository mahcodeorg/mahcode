//! Regression tests for bot compaction failures, context-length fallbacks,
//! held-message delivery, and daemon-restart recovery.

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use mahcode_core::{Message, MessageId, SessionId, SessionStatus, SystemEvent, TokenUsage};
use tokio::sync::Semaphore;

use crate::bot_compactor::{compact_bot_session, is_compacting, spawn_bot_auto_compact};
use crate::bot_context_test_support::{Fixture, Kind, fixture};
use crate::db_bots::BotPatch;
use crate::db_held_messages::HeldMessage;
use crate::held_messages::{HOLD_COMPACTION, resume, waiting_list};

fn seed_large_history(fx: &Fixture, session_id: SessionId, turns: usize, context_tokens: u64) {
    for i in 0..turns {
        fx.state
            .db
            .insert_message(&Message::user(
                session_id,
                format!("user turn {i}: {}", "x".repeat(120)),
            ))
            .unwrap();
        let mut reply = Message::assistant(
            session_id,
            format!("assistant turn {i}: {}", "y".repeat(120)),
        );
        if i + 1 == turns {
            reply.token_usage = Some(TokenUsage {
                input_tokens: context_tokens,
                context_tokens: Some(context_tokens),
                ..Default::default()
            });
        }
        fx.state.db.insert_message(&reply).unwrap();
    }
}

fn summary_requests(fx: &Fixture) -> usize {
    fx.model
        .requests
        .lock()
        .unwrap()
        .iter()
        .filter(|(k, _)| *k == Kind::Summary)
        .count()
}

async fn until(what: &str, done: impl Fn() -> bool) {
    for _ in 0..1000 {
        if done() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    panic!("timed out waiting for: {what}");
}

#[tokio::test]
async fn context_length_error_chunks_older_history_and_completes() {
    let fx = fixture();
    let bot = fx.bot("chunk-ok", false);
    let sid = bot.session_id;
    seed_large_history(&fx, sid, 6, 1_000);

    // Reject the full prompt (~1700+ chars), accept smaller chunked prompts.
    fx.model
        .fail_summary_over_chars
        .store(1_500, Ordering::SeqCst);

    let outcome = compact_bot_session(&fx.state, &bot.id)
        .await
        .expect("chunked compaction should succeed");
    assert!(!outcome.noop);
    assert!(!is_compacting(&sid));
    assert!(fx.state.event_bus.summary_progress(&sid).is_none());
    assert_eq!(
        fx.state.db.get_session(&sid).unwrap().unwrap().status,
        SessionStatus::Idle
    );
    assert!(
        summary_requests(&fx) > 1,
        "expected chunked fallback to issue multiple summary requests"
    );
}

#[tokio::test]
async fn unrecoverable_context_length_error_clears_flag_delivers_held_and_does_not_loop() {
    let fx = fixture();
    let bot = fx.bot("ctx-fail-auto", false);
    let sid = bot.session_id;
    fx.state
        .db
        .update_bot(
            &bot.id,
            &BotPatch {
                auto_compact_tokens: Some(Some(500)),
                ..Default::default()
            },
        )
        .unwrap();
    seed_large_history(&fx, sid, 4, 2_000);

    let gate = Arc::new(Semaphore::new(0));
    *fx.model.summary_gate.lock().unwrap() = Some(gate.clone());
    fx.model
        .fail_summary_with_context_error
        .store(true, Ordering::SeqCst);

    let listener = spawn_bot_auto_compact(fx.state.clone());
    fx.state
        .event_bus
        .publish(SystemEvent::SessionStatusChanged {
            session_id: sid,
            status: SessionStatus::Idle,
        })
        .unwrap();

    // Wait until auto-compaction has started and is holding the lock.
    until("compaction started", || is_compacting(&sid)).await;

    // Send a message while compacting -> must be held with hold_reason = 'compaction'.
    let msg_id = MessageId::new();
    let messages = vec![("follow up after failure".to_string(), Some(msg_id))];
    let mut ticket = crate::turn_queue::QueuedTurn::enter(&fx.state.db, sid);
    ticket.hold(&fx.state, &messages, None, None, None);
    assert_eq!(waiting_list(&fx.state, sid).len(), 1);
    let state = fx.state.clone();
    let turn = tokio::spawn(async move {
        crate::turn_queue::dispatch_turn_queued(state, sid, messages, None, None, None, ticket)
            .await;
    });

    // Unblock all summary attempts (initial + chunked/trimmed fallbacks).
    gate.add_permits(32);

    // Held message must be delivered and answered once compaction fails.
    turn.await.unwrap();
    until("compacting cleared", || !is_compacting(&sid)).await;
    assert!(fx.state.event_bus.summary_progress(&sid).is_none());
    assert_eq!(
        fx.state.db.get_session(&sid).unwrap().unwrap().status,
        SessionStatus::Idle
    );
    assert!(waiting_list(&fx.state, sid).is_empty());
    let transcript = fx.state.db.list_messages(&sid).unwrap();
    assert!(
        transcript.iter().any(|m| m.content == "follow up after failure"),
        "held user message must be persisted"
    );
    assert!(
        transcript.iter().any(|m| m.content == "Understood."),
        "held message turn must be answered"
    );

    // Give the listener time to process any events and verify it does not loop.
    let count_after_turn = summary_requests(&fx);
    tokio::time::sleep(Duration::from_millis(80)).await;
    assert_eq!(
        summary_requests(&fx),
        count_after_turn,
        "auto-compaction must not loop after failing"
    );
    assert!(!is_compacting(&sid));
    assert_eq!(
        fx.state.db.get_session(&sid).unwrap().unwrap().status,
        SessionStatus::Idle
    );

    listener.abort();
}

#[tokio::test]
async fn daemon_restart_recovers_running_session_and_releases_held_messages() {
    let fx = fixture();
    let bot = fx.bot("restart-running", false);
    let sid = bot.session_id;
    seed_large_history(&fx, sid, 2, 100);

    // Simulate a daemon crash mid-compaction: session left `running` in SQLite
    // and a compaction-held message waiting in `held_messages`.
    fx.state
        .db
        .update_session_status(&sid, SessionStatus::Running)
        .unwrap();
    let id = MessageId::new();
    fx.state
        .db
        .hold_message(
            sid,
            &HeldMessage {
                id,
                group: id,
                content: "after crash".into(),
                model: None,
                origin: None,
                via: None,
                hold_reason: HOLD_COMPACTION.into(),
                resume_at: None,
            },
        )
        .unwrap();

    // Daemon startup sequence: recover interrupted sessions, then resume held messages.
    let recovered = crate::recover_interrupted_sessions(&fx.state.db).unwrap();
    assert_eq!(recovered, 1);
    resume(&fx.state);

    until("held message answered after restart", || {
        fx.state
            .db
            .list_messages(&sid)
            .unwrap()
            .iter()
            .any(|m| m.content == "Understood.")
    })
    .await;

    assert!(!is_compacting(&sid));
    assert!(waiting_list(&fx.state, sid).is_empty());
    assert_eq!(
        fx.state.db.get_session(&sid).unwrap().unwrap().status,
        SessionStatus::Idle
    );
}

#[tokio::test]
async fn compaction_deadline_aborts_hung_summary_and_returns_error() {
    let fx = fixture();
    let bot = fx.bot("deadline-timeout", false);
    let sid = bot.session_id;
    seed_large_history(&fx, sid, 4, 1_000);

    // Gate the summary call indefinitely so it exceeds the compaction deadline.
    let gate = Arc::new(Semaphore::new(0));
    *fx.model.summary_gate.lock().unwrap() = Some(gate);

    let older = crate::dispatch::load_session_history(&fx.state.db, &sid).unwrap();
    let err = crate::bot_compactor_summary::summarize_older_with_deadline(
        &fx.state,
        sid,
        "mock/model",
        "Summarize.",
        None,
        &older,
        Duration::from_millis(50),
    )
    .await
    .expect_err("hung summary must fail at overall compaction deadline");
    assert!(
        err.to_string().contains("timed out"),
        "expected timeout error, got: {err}"
    );
}

/// The queue of this test server with its only slot taken.
async fn busy_queue(fx: &Fixture) -> mahcode_agent::utility_queue::Permit {
    let queue = crate::utility_model::queue(&fx.state);
    queue.set_limit(1);
    queue
        .acquire(SessionId::new(), mahcode_agent::utility_queue::Urgency::waiting())
        .await
        .unwrap()
}

async fn summarize_within(
    fx: &Fixture,
    session_id: SessionId,
    deadline: Duration,
) -> Result<String, crate::ServerError> {
    let older = crate::dispatch::load_session_history(&fx.state.db, &session_id).unwrap();
    crate::bot_compactor_summary::summarize_older_with_deadline(
        &fx.state,
        session_id,
        "mock/model",
        "Summarize.",
        None,
        &older,
        deadline,
    )
    .await
}

#[tokio::test(start_paused = true)]
async fn waiting_in_the_queue_does_not_use_up_the_compaction_deadline() {
    let fx = fixture();
    let sid = fx.bot("queued-summary", false).session_id;
    seed_large_history(&fx, sid, 4, 1_000);
    let slot = busy_queue(&fx).await;
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_secs(15)).await;
        drop(slot);
    });
    summarize_within(&fx, sid, Duration::from_secs(10))
        .await
        .expect("15 s in the queue is not work");
}

#[tokio::test(start_paused = true)]
async fn a_compaction_that_never_leaves_the_queue_still_ends() {
    let fx = fixture();
    let sid = fx.bot("starved-summary", false).session_id;
    seed_large_history(&fx, sid, 4, 1_000);
    let _slot = busy_queue(&fx).await;
    let started = tokio::time::Instant::now();
    let err = summarize_within(&fx, sid, Duration::from_secs(10)).await.unwrap_err();
    assert!(err.to_string().contains("timed out"), "{err}");
    assert_eq!(started.elapsed().as_secs(), 20);
}

#[tokio::test]
async fn a_bot_can_compact_again_after_a_failed_compaction() {
    let fx = fixture();
    let bot = fx.bot("retry-later", false);
    seed_large_history(&fx, bot.session_id, 4, 1_000);
    fx.model.fail_summary.store(true, Ordering::SeqCst);
    compact_bot_session(&fx.state, &bot.id).await.unwrap_err();
    assert!(!is_compacting(&bot.session_id));
    fx.model.fail_summary.store(false, Ordering::SeqCst);
    let outcome = compact_bot_session(&fx.state, &bot.id).await.unwrap();
    assert!(!outcome.noop);
}

#[tokio::test]
async fn auto_compact_waits_for_finishing_turn_lock_instead_of_dropping_event() {
    let fx = fixture();
    let bot = fx.bot("turn-lock-race", false);
    let sid = bot.session_id;
    fx.state
        .db
        .update_bot(
            &bot.id,
            &BotPatch {
                auto_compact_tokens: Some(Some(500)),
                ..Default::default()
            },
        )
        .unwrap();
    seed_large_history(&fx, sid, 4, 2_000);

    let listener = spawn_bot_auto_compact(fx.state.clone());

    // Simulate a finishing turn that publishes Idle while still holding turn_lock.
    let lock = fx.state.db.turn_lock(sid);
    let guard = lock.lock().await;
    fx.state
        .event_bus
        .publish(SystemEvent::SessionStatusChanged {
            session_id: sid,
            status: SessionStatus::Idle,
        })
        .unwrap();

    // Must NOT compact while turn_lock is still held.
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert!(!is_compacting(&sid));
    assert_eq!(summary_requests(&fx), 0);

    // Once the finishing turn drops turn_lock, the deferred event must compact.
    drop(guard);
    until("auto-compaction completed after lock release", || {
        fx.state.db.latest_bot_checkpoint(&sid).unwrap().is_some()
    })
    .await;
    assert!(summary_requests(&fx) >= 1);
    until("compacting cleared", || !is_compacting(&sid)).await;

    listener.abort();
}
