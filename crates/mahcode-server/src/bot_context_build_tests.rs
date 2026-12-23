//! The first reading of a bot's history: nothing reaches the bot until it is
//! complete, and it never holds a chat.

use std::sync::Arc;

use chrono::{Duration as ChronoDuration, Utc};
use mahcode_core::SystemEvent;
use tokio::sync::Semaphore;

use crate::bot_compactor::{compact_bot_session, sweep_idle_bot_compactions};
use crate::bot_context_edit::{Editor, ItemFields};
use crate::bot_context_test_support::{Fixture, Kind, drain, finished, fixture, wait_for};
use crate::db_bots::{BotPatch, BotRecord};

fn view(fx: &Fixture, bot: &BotRecord) -> serde_json::Value {
    serde_json::to_value(crate::bot_context_edit::view(&fx.state, bot).unwrap()).unwrap()
}

fn built(fx: &Fixture, bot: &BotRecord) -> bool {
    fx.state.db.context_state(&bot.id).unwrap().built
}

fn add_item(fx: &Fixture, bot: &BotRecord, text: &str) {
    let fields = ItemFields {
        section: Some("decisions".into()),
        text: Some(text.into()),
        status: None,
        pinned: None,
    };
    crate::bot_context_edit::add(&fx.state, bot, Editor::User, &fields).unwrap();
}

fn snapshot(fx: &Fixture, bot: &BotRecord) -> Option<String> {
    let cp = fx
        .state
        .db
        .latest_bot_checkpoint(&bot.session_id)
        .unwrap()?;
    fx.state.db.checkpoint_context_snapshot(&cp.id).unwrap()
}

fn enable(fx: &Fixture, bot: &BotRecord, on: bool) {
    let patch = BotPatch {
        context_enabled: Some(on),
        ..Default::default()
    };
    fx.state.db.update_bot(&bot.id, &patch).unwrap();
}

/// Three turns that do not fit in one first-build chunk together.
fn long_history(fx: &Fixture, bot: &BotRecord) {
    for n in 1..=3 {
        let filler = "lorem ipsum ".repeat(1_900);
        fx.turn(
            bot,
            &format!("FACT: key_facts | Fact {n}\n{filler}\nmarker-{n}"),
            &filler,
        );
    }
}

#[tokio::test]
async fn a_compaction_neither_waits_for_nor_shows_an_unbuilt_page() {
    let fx = fixture();
    let bot = fx.unbuilt_bot("b1");
    fx.turn(&bot, "FACT: decisions | Deploy from release/7", "noted");
    fx.turn(&bot, "next?", "tests");
    add_item(&fx, &bot, "Use SQLite");
    let gate = Arc::new(Semaphore::new(0));
    *fx.model.gate.lock().unwrap() = Some(gate.clone());
    let mut events = fx.state.event_bus.subscribe();

    compact_bot_session(&fx.state, &bot.id).await.unwrap();
    assert_eq!(snapshot(&fx, &bot), None);
    assert!(
        fx.state
            .db
            .context_pending_notes(&bot.id)
            .unwrap()
            .is_empty()
    );
    assert!(!fx.native(&bot)[0].1.contains("<bot-context>"));
    let now = view(&fx, &bot);
    assert_eq!(now["building"], true);
    assert!(now["rendered"].as_str().unwrap().contains("Use SQLite"));

    gate.add_permits(8);
    let mut seen = drain(&mut events);
    if !seen.iter().any(finished) {
        seen.extend(wait_for(&mut events, finished).await);
    }
    let runs: Vec<bool> = seen
        .iter()
        .filter_map(|e| match e {
            SystemEvent::BotContextUpdateStarted {
                trigger,
                holds_chat,
                ..
            }
            | SystemEvent::BotContextUpdateFinished {
                trigger,
                holds_chat,
                ..
            } if trigger == "compaction" => Some(*holds_chat),
            _ => None,
        })
        .collect();
    assert_eq!(runs, [false, false]);
    assert!(built(&fx, &bot));
    assert_eq!(view(&fx, &bot)["building"], false);

    // Built: the next compaction gives the bot the page.
    fx.turn(&bot, "more", "ok");
    fx.turn(&bot, "and more", "ok");
    compact_bot_session(&fx.state, &bot.id).await.unwrap();
    let page = snapshot(&fx, &bot).unwrap();
    assert!(
        page.contains("release/7") && page.contains("Use SQLite"),
        "{page}"
    );
}

#[tokio::test]
async fn the_build_is_complete_only_after_its_last_chunk_and_retries_sooner() {
    let fx = fixture();
    let bot = fx.unbuilt_bot("b1");
    long_history(&fx, &bot);
    *fx.model.fail_on.lock().unwrap() = Some("marker-3".into());
    let now = Utc::now();
    let mut events = fx.state.event_bus.subscribe();

    sweep_idle_bot_compactions(&fx.state, now).await;
    wait_for(&mut events, finished).await;
    assert!(
        !built(&fx, &bot),
        "a committed chunk is not the whole build"
    );
    assert!(!fx.texts(&bot).is_empty());
    assert!(
        fx.state
            .db
            .context_state(&bot.id)
            .unwrap()
            .last_error
            .is_some()
    );

    *fx.model.fail_on.lock().unwrap() = None;
    sweep_idle_bot_compactions(&fx.state, now + ChronoDuration::minutes(5)).await;
    assert!(drain(&mut events).is_empty());
    sweep_idle_bot_compactions(&fx.state, now + ChronoDuration::minutes(11)).await;
    wait_for(&mut events, finished).await;
    assert!(built(&fx, &bot));
    assert_eq!(fx.texts(&bot), ["Fact 1", "Fact 2", "Fact 3"]);

    // Later messages do not undo it.
    fx.turn(&bot, "new", "ok");
    assert!(built(&fx, &bot));
    assert_eq!(view(&fx, &bot)["building"], false);
}

#[tokio::test]
async fn the_build_reads_in_larger_chunks_than_later_updates() {
    let calls = |unbuilt: bool| async move {
        let fx = fixture();
        let bot = if unbuilt {
            fx.unbuilt_bot("b1")
        } else {
            fx.bot("b1", true)
        };
        long_history(&fx, &bot);
        fx.update(&bot).await;
        fx.calls(Kind::Extract).len()
    };
    assert!(calls(true).await < calls(false).await);
}

#[tokio::test]
async fn a_bot_without_history_is_built_without_a_model_call() {
    let fx = fixture();
    let bot = fx.unbuilt_bot("b1");
    let mut events = fx.state.event_bus.subscribe();
    sweep_idle_bot_compactions(&fx.state, Utc::now()).await;
    wait_for(&mut events, finished).await;
    assert!(built(&fx, &bot));
    assert!(fx.calls(Kind::Extract).is_empty());
}

#[tokio::test]
async fn switching_back_on_after_little_history_keeps_the_page() {
    let fx = fixture();
    let bot = fx.bot("b1", true);
    fx.turn(&bot, "FACT: decisions | Use SQLite", "ok");
    fx.update(&bot).await;
    enable(&fx, &bot, false);
    fx.turn(&bot, "a short one", "ok");
    enable(&fx, &bot, true);
    assert!(built(&fx, &bot));
    assert_eq!(
        fx.state.db.context_state(&bot.id).unwrap().last_attempt_at,
        None
    );
}

#[tokio::test]
async fn switching_back_on_after_much_history_builds_again_from_the_bookmark() {
    let fx = fixture();
    let bot = fx.bot("b1", true);
    fx.turn(&bot, "FACT: decisions | Use SQLite", "ok");
    fx.update(&bot).await;
    fx.turn(&bot, "next", "ok");
    compact_bot_session(&fx.state, &bot.id).await.unwrap();
    assert!(snapshot(&fx, &bot).is_some());
    let bookmark = fx
        .state
        .db
        .context_state(&bot.id)
        .unwrap()
        .bookmark_message_id;

    enable(&fx, &bot, false);
    long_history(&fx, &bot);
    enable(&fx, &bot, true);
    assert!(!built(&fx, &bot));
    assert_eq!(snapshot(&fx, &bot), None, "the old page must not come back");
    add_item(&fx, &bot, "Ship Monday");
    assert!(
        fx.state
            .db
            .context_pending_notes(&bot.id)
            .unwrap()
            .is_empty()
    );
    let kept = fx
        .state
        .db
        .context_state(&bot.id)
        .unwrap()
        .bookmark_message_id;
    assert_eq!(kept, bookmark);

    fx.update(&bot).await;
    assert!(built(&fx, &bot));
}

#[tokio::test]
async fn the_judge_sees_the_reply_to_a_quoted_request() {
    let fx = fixture();
    let bot = fx.bot("b1", true);
    fx.turn(
        &bot,
        "FACT: active_work | Fixing the retry bug",
        "Taking it on now.",
    );
    fx.update(&bot).await;
    let judged = fx.calls(Kind::Verify)[0].last().unwrap().content.clone();
    assert!(judged.contains("reply: "), "{judged}");
    assert!(judged.contains("Taking it on now."), "{judged}");
}

#[tokio::test]
async fn the_first_reading_reports_how_far_it_got() {
    let fx = fixture();
    let bot = fx.unbuilt_bot("b1");
    long_history(&fx, &bot);
    assert_eq!(view(&fx, &bot)["read_messages"], 0);
    *fx.model.fail_on.lock().unwrap() = Some("marker-3".into());
    fx.update(&bot).await;
    let shown = view(&fx, &bot);
    assert_eq!(shown["total_messages"], 6);
    let read = shown["read_messages"].as_u64().unwrap();
    assert!((1..6).contains(&read), "{shown}");
}
