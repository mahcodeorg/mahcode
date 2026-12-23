//! The update of a busy chat ahead of its size-triggered compaction.

use std::sync::Arc;
use std::sync::atomic::Ordering;

use chrono::{Duration, Utc};
use mahcode_core::{Message, SessionStatus, SystemEvent, TokenUsage};
use tokio::sync::Semaphore;
use tokio::sync::broadcast::Receiver;

use crate::bot_compactor::{compact_bot_session, spawn_bot_auto_compact, sweep_idle_bot_compactions};
use crate::bot_context_test_support::{Fixture, drain, fixture, wait_for};
use crate::bot_context_trigger::update_before_compaction;
use crate::bot_context_update::is_updating;
use crate::db_bots::{BotPatch, BotRecord};

const LIMIT: i64 = 1_000;

fn limited(fx: &Fixture, bot: BotRecord) -> BotRecord {
    let patch = BotPatch {
        auto_compact_tokens: Some(Some(LIMIT)),
        ..Default::default()
    };
    fx.state.db.update_bot(&bot.id, &patch).unwrap();
    fx.state.db.get_bot(&bot.id).unwrap().unwrap()
}

/// One completed turn whose answer reports `tokens` of context.
fn turn(fx: &Fixture, bot: &BotRecord, user: &str, tokens: u64) {
    let mut reply = Message::assistant(bot.session_id, "noted");
    reply.token_usage = Some(TokenUsage {
        input_tokens: tokens,
        context_tokens: Some(tokens),
        ..Default::default()
    });
    for message in [Message::user(bot.session_id, user), reply] {
        fx.state.db.insert_message(&message).unwrap();
    }
}

async fn settle(fx: &Fixture, bot: &BotRecord) {
    while is_updating(&fx.state, &bot.id) {
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    }
}

fn started(events: &mut Receiver<SystemEvent>) -> Vec<String> {
    drain(events)
        .into_iter()
        .filter_map(|e| match e {
            SystemEvent::BotContextUpdateStarted { trigger, .. } => Some(trigger),
            _ => None,
        })
        .collect()
}

/// What a finished turn starts, after it finished.
async fn turn_ended(
    fx: &Fixture,
    bot: &BotRecord,
    events: &mut Receiver<SystemEvent>,
) -> Vec<String> {
    update_before_compaction(fx.state.clone(), bot.id.clone()).await;
    settle(fx, bot).await;
    started(events)
}

/// What a sweep `after` minutes from now starts, after it finished.
async fn swept(
    fx: &Fixture,
    bot: &BotRecord,
    events: &mut Receiver<SystemEvent>,
    after: i64,
) -> Vec<String> {
    sweep_idle_bot_compactions(&fx.state, Utc::now() + Duration::minutes(after)).await;
    settle(fx, bot).await;
    started(events)
}

#[tokio::test]
async fn a_busy_chat_is_read_once_per_cycle_when_it_nears_the_limit() {
    let fx = fixture();
    let bot = limited(&fx, fx.bot("b1", true));
    let mut events = fx.state.event_bus.subscribe();
    for tokens in [100, 500, 849] {
        turn(&fx, &bot, "FACT: focus | First", tokens);
        assert!(turn_ended(&fx, &bot, &mut events).await.is_empty());
        assert!(swept(&fx, &bot, &mut events, 20).await.is_empty());
    }

    turn(&fx, &bot, "FACT: decisions | Deploy from release/7", 850);
    assert_eq!(turn_ended(&fx, &bot, &mut events).await, ["limit"]);
    turn(&fx, &bot, "more", 900);
    assert!(turn_ended(&fx, &bot, &mut events).await.is_empty());
    assert!(swept(&fx, &bot, &mut events, 20).await.is_empty());

    compact_bot_session(&fx.state, &bot.id).await.unwrap();
    turn(&fx, &bot, "FACT: focus | After compaction", 300);
    assert!(turn_ended(&fx, &bot, &mut events).await.is_empty());
    turn(&fx, &bot, "more again", 870);
    assert_eq!(turn_ended(&fx, &bot, &mut events).await, ["limit"]);
}

#[tokio::test]
async fn nothing_starts_with_everything_read() {
    let fx = fixture();
    let bot = limited(&fx, fx.bot("b1", true));
    turn(&fx, &bot, "FACT: focus | First", 900);
    fx.update(&bot).await;
    let mut events = fx.state.event_bus.subscribe();
    assert!(turn_ended(&fx, &bot, &mut events).await.is_empty());
}

#[tokio::test]
async fn nothing_starts_at_the_limit_or_without_one() {
    let fx = fixture();
    let mut events = fx.state.event_bus.subscribe();
    let bot = limited(&fx, fx.bot("b1", true));
    turn(&fx, &bot, "FACT: focus | First", LIMIT as u64);
    assert!(turn_ended(&fx, &bot, &mut events).await.is_empty());

    for (id, limit) in [("b2", None), ("b3", Some(0))] {
        let bot = fx.bot(id, true);
        let patch = BotPatch {
            auto_compact_tokens: Some(limit),
            ..Default::default()
        };
        fx.state.db.update_bot(id, &patch).unwrap();
        turn(&fx, &bot, "FACT: focus | First", 900);
        assert!(turn_ended(&fx, &bot, &mut events).await.is_empty());
    }
}

#[tokio::test]
async fn a_failed_update_near_the_limit_is_retried_after_ten_minutes() {
    let fx = fixture();
    let bot = limited(&fx, fx.bot("b1", true));
    let mut events = fx.state.event_bus.subscribe();
    fx.model.fail_extract.store(true, Ordering::SeqCst);
    turn(&fx, &bot, "FACT: focus | First", 900);
    assert_eq!(turn_ended(&fx, &bot, &mut events).await, ["limit"]);
    assert!(turn_ended(&fx, &bot, &mut events).await.is_empty());
    assert!(swept(&fx, &bot, &mut events, 8).await.is_empty());
    assert_eq!(swept(&fx, &bot, &mut events, 11).await, ["limit"]);

    // Not once the chat is over the limit.
    turn(&fx, &bot, "more", LIMIT as u64);
    assert!(swept(&fx, &bot, &mut events, 11).await.is_empty());
}

#[tokio::test]
async fn an_unfinished_first_reading_waits_for_quiet_or_the_limit() {
    let fx = fixture();
    let bot = limited(&fx, fx.unbuilt_bot("b1"));
    let mut events = fx.state.event_bus.subscribe();
    turn(&fx, &bot, "FACT: focus | First", 100);
    assert!(turn_ended(&fx, &bot, &mut events).await.is_empty());
    assert!(swept(&fx, &bot, &mut events, 20).await.is_empty());
    assert_eq!(swept(&fx, &bot, &mut events, 31).await, ["idle"]);
}

#[tokio::test]
async fn a_new_bot_with_nothing_to_read_is_marked_built() {
    let fx = fixture();
    let bot = fx.unbuilt_bot("b1");
    let mut events = fx.state.event_bus.subscribe();
    assert_eq!(swept(&fx, &bot, &mut events, 0).await, ["idle"]);
    assert!(fx.state.db.context_state(&bot.id).unwrap().built);
    assert!(swept(&fx, &bot, &mut events, 20).await.is_empty());
}

#[tokio::test]
async fn compaction_over_the_limit_does_not_wait_for_the_update() {
    let fx = fixture();
    let bot = limited(&fx, fx.bot("b1", true));
    turn(&fx, &bot, "FACT: focus | First", 100);
    turn(&fx, &bot, "go on", 900);
    *fx.model.gate.lock().unwrap() = Some(Arc::new(Semaphore::new(0)));
    let mut events = fx.state.event_bus.subscribe();
    let listener = spawn_bot_auto_compact(fx.state.clone());
    let idle = SystemEvent::SessionStatusChanged {
        session_id: bot.session_id,
        status: SessionStatus::Idle,
    };
    fx.state.event_bus.publish(idle.clone()).unwrap();
    wait_for(&mut events, |e| {
        matches!(e, SystemEvent::BotContextUpdateStarted { trigger, .. } if trigger == "limit")
    })
    .await;

    turn(&fx, &bot, "big", LIMIT as u64 + 1);
    fx.state.event_bus.publish(idle).unwrap();
    wait_for(&mut events, |e| {
        matches!(e, SystemEvent::CompactionCompleted { .. })
    })
    .await;
    assert!(is_updating(&fx.state, &bot.id), "still going");
    listener.abort();
}
