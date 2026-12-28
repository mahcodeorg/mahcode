//! Age as evidence: the guards on it, what the history says and how the age is
//! measured. Aliases follow the order items were added: `i1`, `i2`, …

use chrono::{Duration, Utc};
use mahcode_core::Message;
use serde_json::{Value, json};

use super::{STALE_MIN_AGE_MS, SaidTimes, added_at, said_times, span_words, stated_at};
use crate::bot_context::{ContextItem, Mutation};
use crate::bot_context_test_support::{Fixture, Kind, fixture};
use crate::db_bot_context::WriteMeta;
use crate::db_bots::BotRecord;

const HOUR: i64 = 3_600_000;

fn item(id: &str, section: &str, text: &str, hours_ago: i64) -> ContextItem {
    let at = Utc::now().timestamp_millis() - hours_ago * HOUR;
    ContextItem {
        id: id.into(),
        section: section.into(),
        text: text.into(),
        status: "active".into(),
        pinned: false,
        edited_by: "bot".into(),
        source_message_id: None,
        source_quote: None,
        created_at: at,
        updated_at: at,
        confirmed_at: None,
    }
}

fn write(fx: &Fixture, bot: &BotRecord, item: ContextItem) {
    let meta = WriteMeta {
        actor: "bot",
        trigger: "idle",
        bookmark: None,
        note: false,
        undoes: None,
        completes_build: false,
        skip_budget_archive: false,
    };
    fx.state
        .db
        .context_write(&bot.id, meta, |_| {
            Ok(vec![Mutation {
                action: "add",
                before: None,
                after: Some(item.clone()),
                quote: None,
            }])
        })
        .unwrap();
}

/// Items `(section, text, hours since said)`.
fn seed(fx: &Fixture, bot: &BotRecord, items: &[(&str, &str, i64)]) {
    for (index, (section, text, hours)) in items.iter().enumerate() {
        let id = format!("seed-{}-{index}", bot.id);
        write(fx, bot, item(&id, section, text, *hours));
    }
}

fn stale(item: &str) -> Value {
    json!({"item": item, "op": "outdated", "reason": "No longer matters", "stale": true})
}

async fn update(fx: &Fixture, bot: &BotRecord, changes: Value) {
    let reply = json!({ "changes": changes }).to_string();
    fx.model.review_replies.lock().unwrap().push(reply);
    fx.turn(bot, "thanks", "You are welcome.");
    fx.update(bot).await;
}

fn active(fx: &Fixture, bot: &BotRecord) -> Vec<bool> {
    let items = fx.state.db.context_items(&bot.id).unwrap();
    items.iter().map(|i| i.status == "active").collect()
}

#[tokio::test]
async fn an_old_item_goes_by_age_and_the_history_says_why() {
    let fx = fixture();
    let bot = fx.bot("b1", true);
    seed(
        &fx,
        &bot,
        &[
            ("preferences", "Add a dark mode toggle", 73),
            ("open_questions", "Should the logo be blue?", 73),
            ("key_facts", "Port 4040", 73),
            ("key_facts", "a", 73),
            ("key_facts", "b", 73),
            ("key_facts", "c", 73),
        ],
    );
    update(&fx, &bot, json!([stale("i1"), stale("i2")])).await;
    assert_eq!(active(&fx, &bot)[..3], [false, false, true]);
    let change = fx.state.db.context_changes(&bot.id, 1).unwrap().remove(0);
    assert_eq!(
        change.quote.as_deref(),
        Some("Clean-up: No longer matters — not mentioned for 3 days")
    );
    let judged = fx.calls(Kind::Verify)[0].last().unwrap().content.clone();
    assert!(
        judged.contains("evidence: age; last said 3d ago"),
        "{judged}"
    );
    crate::bot_context_edit::undo(&fx.state, &bot, &change.id).unwrap();
    assert_eq!(active(&fx, &bot).iter().filter(|a| !**a).count(), 1);
}

#[tokio::test]
async fn a_recent_item_does_not_go_by_age() {
    let fx = fixture();
    let bot = fx.bot("b1", true);
    let young = STALE_MIN_AGE_MS / HOUR - 1;
    seed(
        &fx,
        &bot,
        &[
            ("open_questions", "Blue or green?", young),
            ("active_work", "Draft the page", 1),
            ("key_facts", "Restated since", 200),
        ],
    );
    let mut restated = fx.state.db.context_items(&bot.id).unwrap()[0].clone();
    assert_eq!(restated.text, "Restated since");
    restated.confirmed_at = Some(Utc::now().timestamp_millis() - HOUR);
    write(&fx, &bot, restated);
    update(&fx, &bot, json!([stale("i1"), stale("i2"), stale("i3")])).await;
    assert_eq!(active(&fx, &bot), [true, true, true]);
    assert!(fx.calls(Kind::Verify).is_empty());
}

#[tokio::test]
async fn age_alone_never_retires_what_is_protected_ruled_or_still_open() {
    let fx = fixture();
    let bot = fx.bot("b1", true);
    let old = 500;
    seed(
        &fx,
        &bot,
        &[
            ("key_facts", "Pinned", old),
            ("key_facts", "Edited by hand", old),
            ("active_work", "Change the admin password", old),
            (
                "preferences",
                "User does not want web app tests added to CI",
                old,
            ),
            ("preferences", "Whenever a worker finishes, merge it", old),
            ("open_questions", "Remind me about the domain name", old),
            (
                "open_questions",
                "Which plan, decide after the launch?",
                old,
            ),
            (
                "active_work",
                "Migration waiting for the vendor's reply",
                old,
            ),
            ("focus", "Keep the old API until March", old),
        ],
    );
    let mut items = fx.state.db.context_items(&bot.id).unwrap();
    for item in &mut items {
        match item.text.as_str() {
            "Pinned" => item.pinned = true,
            "Edited by hand" => item.edited_by = "user".into(),
            _ => continue,
        }
        write(&fx, &bot, item.clone());
    }
    let proposed: Vec<Value> = (1..=9).map(|n| stale(&format!("i{n}"))).collect();
    update(&fx, &bot, json!(proposed)).await;
    assert!(
        active(&fx, &bot).iter().all(|a| *a),
        "{:?}",
        active(&fx, &bot)
    );
    assert!(
        fx.calls(Kind::Verify).is_empty(),
        "nothing reached the judge"
    );
}

#[tokio::test]
async fn rule_worded_allows_stale_decisions_while_protecting_standing_preferences() {
    let fx = fixture();
    let bot = fx.bot("b1", true);
    let old = 500;
    seed(
        &fx,
        &bot,
        &[
            ("decisions", "Only the modal shows a spinner on save", old),
            ("decisions", "Every card must show its status badge", old),
            ("decisions", "The header does not wrap on mobile", old),
            ("preferences", "Always keep commits small", old),
            ("preferences", "Only use cargo nextest locally", old),
            ("key_facts", "a", old),
            ("key_facts", "b", old),
            ("key_facts", "c", old),
            ("key_facts", "d", old),
            ("key_facts", "e", old),
        ],
    );
    update(
        &fx,
        &bot,
        json!([
            stale("i1"),
            stale("i2"),
            stale("i3"),
            stale("i4"),
            stale("i5"),
        ]),
    )
    .await;
    assert_eq!(active(&fx, &bot)[..5], [false, false, false, true, true]);
}

#[tokio::test]
async fn the_judge_can_refuse_a_removal_by_age() {
    let fx = fixture();
    let bot = fx.bot("b1", true);
    seed(&fx, &bot, &[("open_questions", "Which database?", 90)]);
    let change = json!({"item": "i1", "op": "outdated", "reason": "UNSUPPORTED", "stale": true});
    update(&fx, &bot, json!([change])).await;
    assert_eq!(active(&fx, &bot), [true]);
    assert_eq!(fx.calls(Kind::Verify).len(), 1);
}

#[tokio::test]
async fn evidenced_removals_take_the_cap_before_age() {
    let fx = fixture();
    let bot = fx.bot("b1", true);
    let items: Vec<(&str, &str, i64)> = ["a", "b", "c", "d", "e", "f"]
        .map(|t| ("focus", t, 90))
        .into();
    seed(&fx, &bot, &items);
    let momentary =
        |item: &str| json!({"item": item, "op": "done", "reason": "over", "momentary": true});
    let proposed = json!([stale("i1"), stale("i2"), momentary("i3"), momentary("i4")]);
    update(&fx, &bot, proposed).await;
    assert_eq!(active(&fx, &bot), [true, true, false, false, true, true]);
}

#[tokio::test]
async fn age_counts_from_the_message_not_from_the_reading() {
    let fx = fixture();
    let bot = fx.bot("b1", true);
    let mut message = Message::user(bot.session_id, "Make the header sticky");
    message.created_at = Utc::now() - Duration::hours(121);
    fx.state.db.insert_message(&message).unwrap();
    let mut read_late = item("late", "preferences", "Make the header sticky", 1);
    read_late.source_message_id = Some(message.id.to_string());
    read_late.confirmed_at = Some(read_late.created_at);
    write(&fx, &bot, read_late);
    update(&fx, &bot, json!([stale("i1")])).await;
    assert_eq!(active(&fx, &bot), [false]);
    let asked = fx.calls(Kind::Review)[0].last().unwrap().content.clone();
    assert!(
        asked.contains("chars, added 5d ago, last said 5d ago)"),
        "{asked}"
    );
}

#[tokio::test]
async fn an_extracted_fact_is_confirmed_as_of_its_message() {
    let fx = fixture();
    let bot = fx.bot("b1", true);
    let mut message = Message::user(bot.session_id, "FACT: key_facts | The port is 4040");
    message.created_at = Utc::now() - Duration::hours(100);
    fx.state.db.insert_message(&message).unwrap();
    fx.update(&bot).await;
    let stored = fx.state.db.context_items(&bot.id).unwrap().remove(0);
    assert_eq!(
        stored.confirmed_at,
        Some(message.created_at.timestamp_millis())
    );
    let said = said_times(&[message]);
    assert_eq!(stated_at(&stored, &said), added_at(&stored, &said));
}

#[test]
fn a_rewrite_is_not_a_restatement_but_a_confirmation_is() {
    let said: SaidTimes = [("m".to_string(), 1_000)].into();
    let mut fact = item("x", "key_facts", "x", 0);
    fact.source_message_id = Some("m".into());
    (fact.created_at, fact.updated_at, fact.confirmed_at) = (5_000, 9_000, Some(5_000));
    assert_eq!(
        (added_at(&fact, &said), stated_at(&fact, &said)),
        (1_000, 1_000)
    );
    fact.confirmed_at = Some(7_000);
    assert_eq!(stated_at(&fact, &said), 7_000);
    fact.source_message_id = None;
    assert_eq!(
        (added_at(&fact, &said), stated_at(&fact, &said)),
        (5_000, 7_000)
    );
}

#[test]
fn spans_read_in_hours_then_days() {
    assert_eq!(span_words(HOUR), "1 hour");
    assert_eq!(span_words(47 * HOUR), "47 hours");
    assert_eq!(span_words(75 * HOUR), "3 days");
}
