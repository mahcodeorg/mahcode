//! When the background sweep updates the Bot Context, and how idle compaction
//! waits for it. Messages are backdated and `now` is injected.

use std::sync::Arc;
use std::sync::atomic::Ordering;

use chrono::{DateTime, Duration, Utc};
use mahcode_core::{Message, SessionStatus, SystemEvent, TokenUsage};
use tokio::sync::Semaphore;
use tokio::sync::broadcast::Receiver;

use crate::bot_compactor::{
    compact_bot_session, compact_session, compact_session_locked, spawn_bot_auto_compact,
    sweep_idle_bot_compactions,
};
use crate::bot_context_test_support::{Fixture, Kind, drain, fixture, wait_for};
use crate::bot_context_update::{is_updating, pending_messages, try_spawn_update};
use crate::db_bots::{BotPatch, BotRecord};

fn minutes(n: i64) -> Duration {
    Duration::minutes(n)
}

/// One completed turn at `at`.
fn turn_at(fx: &Fixture, bot: &BotRecord, at: DateTime<Utc>, user: &str) {
    for (index, mut message) in [
        Message::user(bot.session_id, user),
        Message::assistant(bot.session_id, "noted"),
    ]
    .into_iter()
    .enumerate()
    {
        message.created_at = at + Duration::milliseconds(index as i64);
        fx.state.db.insert_message(&message).unwrap();
    }
}

/// Two turns, the last one `age` minutes before `now`.
fn history(fx: &Fixture, bot: &BotRecord, now: DateTime<Utc>, age: i64) {
    turn_at(
        fx,
        bot,
        now - minutes(age + 1),
        "FACT: decisions | Deploy from release/7",
    );
    turn_at(fx, bot, now - minutes(age), "what is next?");
}

fn idle_compacting(fx: &Fixture, id: &str) -> BotRecord {
    let bot = fx.bot(id, true);
    let patch = BotPatch {
        auto_compact_on_idle: Some(true),
        ..Default::default()
    };
    fx.state.db.update_bot(&bot.id, &patch).unwrap();
    bot
}

fn started(events: &[SystemEvent]) -> Vec<String> {
    events
        .iter()
        .filter_map(|e| match e {
            SystemEvent::BotContextUpdateStarted { trigger, .. } => Some(trigger.clone()),
            _ => None,
        })
        .collect()
}

/// Sweep and report the triggers it started, after they finished.
async fn sweep(
    fx: &Fixture,
    events: &mut Receiver<SystemEvent>,
    now: DateTime<Utc>,
) -> Vec<String> {
    sweep_idle_bot_compactions(&fx.state, now).await;
    settle(fx).await;
    started(&drain(events))
}

/// Wait until no bot is updating.
async fn settle(fx: &Fixture) {
    let bots = fx.state.db.list_bots(None).unwrap();
    while bots.iter().any(|b| is_updating(&fx.state, &b.id)) {
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    }
}

fn snapshot(fx: &Fixture, bot: &BotRecord) -> Option<String> {
    let cp = fx
        .state
        .db
        .latest_bot_checkpoint(&bot.session_id)
        .unwrap()?;
    fx.state.db.checkpoint_context_snapshot(&cp.id).unwrap()
}

fn compacted(fx: &Fixture, bot: &BotRecord) -> bool {
    fx.state
        .db
        .latest_bot_checkpoint(&bot.session_id)
        .unwrap()
        .is_some()
}

#[tokio::test]
async fn a_quiet_chat_is_read_after_thirty_minutes_whatever_the_last_attempt() {
    let fx = fixture();
    let bot = fx.bot("b1", true);
    let mut events = fx.state.event_bus.subscribe();
    let now = Utc::now();
    history(&fx, &bot, now, 29);
    fx.state
        .db
        .context_attempt_finished(&bot.id, now.timestamp_millis(), None)
        .unwrap();

    assert!(sweep(&fx, &mut events, now).await.is_empty());
    assert_eq!(sweep(&fx, &mut events, now + minutes(2)).await, ["idle"]);
    assert_eq!(fx.texts(&bot), ["Deploy from release/7"]);
    assert!(!compacted(&fx, &bot), "idle compaction is off");

    // Nothing new, however long it has been.
    assert!(sweep(&fx, &mut events, now + minutes(600)).await.is_empty());

    // A new message is due again once it is 30 minutes old, not before.
    turn_at(&fx, &bot, now, "FACT: focus | Second");
    assert!(sweep(&fx, &mut events, now + minutes(29)).await.is_empty());
    assert_eq!(sweep(&fx, &mut events, now + minutes(31)).await, ["idle"]);
    assert_eq!(fx.texts(&bot), ["Deploy from release/7", "Second"]);
}

#[tokio::test]
async fn a_running_turn_holds_back_the_idle_update() {
    let fx = fixture();
    let bot = fx.bot("b1", true);
    let mut events = fx.state.event_bus.subscribe();
    let now = Utc::now();
    history(&fx, &bot, now, 35);
    fx.state
        .db
        .context_attempt_finished(&bot.id, now.timestamp_millis(), None)
        .unwrap();
    let lock = fx.state.db.turn_lock(bot.session_id);
    let guard = lock.try_lock().unwrap();
    assert!(sweep(&fx, &mut events, now).await.is_empty());
    drop(guard);
    fx.state
        .db
        .update_session_status(&bot.session_id, SessionStatus::Running)
        .unwrap();
    assert!(sweep(&fx, &mut events, now).await.is_empty());
    fx.state
        .db
        .update_session_status(&bot.session_id, SessionStatus::Idle)
        .unwrap();
    assert_eq!(sweep(&fx, &mut events, now).await, ["idle"]);
}

#[tokio::test]
async fn a_chat_that_never_goes_quiet_is_read_hourly() {
    let fx = fixture();
    let bot = fx.bot("b1", true);
    let mut events = fx.state.event_bus.subscribe();
    let now = Utc::now();
    turn_at(&fx, &bot, now, "FACT: focus | First");
    assert_eq!(sweep(&fx, &mut events, now).await, ["hourly"]);

    turn_at(&fx, &bot, now + minutes(50), "FACT: focus | Second");
    assert!(sweep(&fx, &mut events, now + minutes(55)).await.is_empty());
    turn_at(&fx, &bot, now + minutes(60), "and more");
    assert_eq!(sweep(&fx, &mut events, now + minutes(62)).await, ["hourly"]);
    assert_eq!(fx.texts(&bot), ["First", "Second"]);
    let second = fx.calls(Kind::Extract)[1].last().unwrap().content.clone();
    assert!(!second.contains("FACT: focus | First\n"), "{second}");
}

#[tokio::test]
async fn a_failed_attempt_is_retried_after_ten_minutes() {
    let fx = fixture();
    let bot = fx.bot("b1", true);
    let mut events = fx.state.event_bus.subscribe();
    let now = Utc::now();
    history(&fx, &bot, now, 35);
    fx.model.fail_extract.store(true, Ordering::SeqCst);

    assert_eq!(sweep(&fx, &mut events, now).await, ["idle"]);
    for wait in [2, 8] {
        assert!(sweep(&fx, &mut events, now + minutes(wait)).await.is_empty());
    }
    assert_eq!(sweep(&fx, &mut events, now + minutes(11)).await, ["idle"]);

    // The same while the chat stays busy.
    turn_at(&fx, &bot, now + minutes(11), "still talking");
    assert!(sweep(&fx, &mut events, now + minutes(5)).await.is_empty());
    fx.model.fail_extract.store(false, Ordering::SeqCst);
    assert_eq!(sweep(&fx, &mut events, now + minutes(12)).await, ["hourly"]);
    assert_eq!(fx.texts(&bot), ["Deploy from release/7"]);
}

#[tokio::test]
async fn idle_compaction_gets_the_page_updated_before_it() {
    let fx = fixture();
    let bot = idle_compacting(&fx, "b1");
    let mut events = fx.state.event_bus.subscribe();
    let now = Utc::now();
    history(&fx, &bot, now, 31);

    assert_eq!(sweep(&fx, &mut events, now).await, ["idle"]);
    assert!(!compacted(&fx, &bot));
    assert!(sweep(&fx, &mut events, now + minutes(30)).await.is_empty());
    assert!(snapshot(&fx, &bot).unwrap().contains("release/7"));
}

#[tokio::test]
async fn unread_messages_at_one_hour_are_read_before_compacting() {
    let fx = fixture();
    let bot = idle_compacting(&fx, "b1");
    let mut events = fx.state.event_bus.subscribe();
    let now = Utc::now();
    // As after a daemon that was down at 30 minutes.
    history(&fx, &bot, now, 61);

    assert_eq!(sweep(&fx, &mut events, now).await, ["idle"]);
    assert!(!compacted(&fx, &bot));
    sweep_idle_bot_compactions(&fx.state, now + minutes(2)).await;
    assert!(snapshot(&fx, &bot).unwrap().contains("release/7"));
}

#[tokio::test]
async fn a_running_update_delays_idle_compaction_only_until_seventy_five_minutes() {
    let fx = fixture();
    let bot = idle_compacting(&fx, "b1");
    let now = Utc::now();
    history(&fx, &bot, now, 61);
    *fx.model.gate.lock().unwrap() = Some(Arc::new(Semaphore::new(0)));

    for wait in [0, 2, 13] {
        assert_eq!(
            sweep_idle_bot_compactions(&fx.state, now + minutes(wait)).await,
            0
        );
        assert!(is_updating(&fx.state, &bot.id));
    }
    assert_eq!(
        sweep_idle_bot_compactions(&fx.state, now + minutes(15)).await,
        1
    );
    assert!(is_updating(&fx.state, &bot.id), "still going");
}

#[tokio::test]
async fn a_failing_update_delays_idle_compaction_only_until_seventy_five_minutes() {
    let fx = fixture();
    let bot = idle_compacting(&fx, "b1");
    let mut events = fx.state.event_bus.subscribe();
    let now = Utc::now();
    history(&fx, &bot, now, 61);
    fx.model.fail_extract.store(true, Ordering::SeqCst);

    assert_eq!(sweep(&fx, &mut events, now).await, ["idle"]);
    assert!(sweep(&fx, &mut events, now + minutes(5)).await.is_empty());
    assert_eq!(sweep(&fx, &mut events, now + minutes(11)).await, ["idle"]);
    assert!(!compacted(&fx, &bot));
    sweep_idle_bot_compactions(&fx.state, now + minutes(15)).await;
    assert!(compacted(&fx, &bot));
}

#[tokio::test]
async fn messages_compacted_before_being_read_are_read_later() {
    let fx = fixture();
    let bot = fx.bot("b1", true);
    let mut events = fx.state.event_bus.subscribe();
    turn_at(&fx, &bot, Utc::now(), "FACT: decisions | Deploy from release/7");
    turn_at(&fx, &bot, Utc::now(), "FACT: focus | Kept in the tail");
    compact_bot_session(&fx.state, &bot.id).await.unwrap();
    turn_at(&fx, &bot, Utc::now(), "more");
    compact_bot_session(&fx.state, &bot.id).await.unwrap();
    assert!(!fx.native(&bot).iter().any(|m| m.1.contains("FACT: decisions")));
    assert_eq!(pending_messages(&fx.state, &bot), 6);

    let later = Utc::now() + minutes(31);
    assert_eq!(sweep(&fx, &mut events, later).await, ["idle"]);
    assert_eq!(
        fx.texts(&bot),
        ["Deploy from release/7", "Kept in the tail"]
    );
    assert_eq!(pending_messages(&fx.state, &bot), 0);
}

#[tokio::test]
async fn requested_compactions_start_no_update() {
    let fx = fixture();
    let bot = fx.bot("b1", true);
    let mut events = fx.state.event_bus.subscribe();
    turn_at(&fx, &bot, Utc::now(), "FACT: focus | Only one turn");
    // Nothing to summarize.
    assert!(compact_bot_session(&fx.state, &bot.id).await.unwrap().noop);
    for round in 0..3 {
        turn_at(&fx, &bot, Utc::now(), "more");
        let outcome = match round {
            0 => compact_bot_session(&fx.state, &bot.id).await,
            1 => compact_session(&fx.state, bot.session_id, None).await,
            // Queued `/compact` and the watchdog.
            _ => compact_session_locked(&fx.state, bot.session_id, None).await,
        };
        assert!(!outcome.unwrap().noop);
    }
    assert!(started(&drain(&mut events)).is_empty());
    assert!(!is_updating(&fx.state, &bot.id));
    assert!(fx.calls(Kind::Extract).is_empty());
}

#[tokio::test]
async fn a_token_threshold_compaction_is_not_delayed_and_starts_no_update() {
    let fx = fixture();
    let bot = idle_compacting(&fx, "b1");
    let patch = BotPatch {
        auto_compact_tokens: Some(Some(10)),
        ..Default::default()
    };
    fx.state.db.update_bot(&bot.id, &patch).unwrap();
    turn_at(&fx, &bot, Utc::now(), "FACT: focus | First");
    let mut reply = Message::assistant(bot.session_id, "large");
    reply.token_usage = Some(TokenUsage {
        input_tokens: 1_000,
        context_tokens: Some(1_000),
        ..Default::default()
    });
    fx.state
        .db
        .insert_message(&Message::user(bot.session_id, "go on"))
        .unwrap();
    fx.state.db.insert_message(&reply).unwrap();
    // An update that never ends must not matter.
    *fx.model.gate.lock().unwrap() = Some(Arc::new(Semaphore::new(0)));
    try_spawn_update(&fx.state, &bot.id, "idle").unwrap();

    let mut events = fx.state.event_bus.subscribe();
    let listener = spawn_bot_auto_compact(fx.state.clone());
    fx.state
        .event_bus
        .publish(SystemEvent::SessionStatusChanged {
            session_id: bot.session_id,
            status: SessionStatus::Idle,
        })
        .unwrap();
    let seen = wait_for(&mut events, |e| {
        matches!(e, SystemEvent::CompactionCompleted { .. })
    })
    .await;
    assert!(started(&seen).iter().all(|t| t == "idle"));
    assert!(started(&drain(&mut events)).is_empty());
    listener.abort();
}

#[tokio::test]
async fn a_client_opening_midway_sees_the_running_stage() {
    let fx = fixture();
    let bot = fx.bot("b1", true);
    turn_at(&fx, &bot, Utc::now(), "FACT: focus | First");
    let gate = Arc::new(Semaphore::new(0));
    *fx.model.gate.lock().unwrap() = Some(gate.clone());
    let mut events = fx.state.event_bus.subscribe();
    let update = try_spawn_update(&fx.state, &bot.id, "manual").unwrap();
    wait_for(&mut events, |e| {
        matches!(e, SystemEvent::BotContextProgress { stage, .. } if stage == "extracting")
    })
    .await;
    let view = |fx: &Fixture| {
        serde_json::to_value(crate::bot_context_edit::view(&fx.state, &bot).unwrap()).unwrap()
    };
    assert_eq!(view(&fx)["progress"]["stage"], "extracting");
    assert_eq!(view(&fx)["progress"]["chunks"], 1);
    gate.add_permits(1);
    update.await.unwrap();
    assert!(view(&fx)["progress"].is_null());
}
