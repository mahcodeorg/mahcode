//! The clean-up after an update, run through the whole job with a scripted
//! model. Aliases follow the order items were added: `i1`, `i2`, …

use std::sync::atomic::Ordering;

use chrono::Utc;
use serde_json::{Value, json};

use crate::bot_context::{ContextItem, Mutation};
use crate::bot_context_test_support::{Fixture, Kind, drain, fixture};
use crate::db_bot_context::WriteMeta;
use crate::db_bots::BotRecord;

/// Add items `(section, text)` as the bot's own, oldest first.
fn seed(fx: &Fixture, bot: &BotRecord, items: &[(&str, &str)]) {
    for (index, (section, text)) in items.iter().enumerate() {
        let at = Utc::now().timestamp_millis() - 100_000 + index as i64;
        let item = ContextItem {
            id: format!("seed-{}-{index}", bot.id),
            section: (*section).into(),
            text: (*text).into(),
            status: "active".into(),
            pinned: false,
            edited_by: "bot".into(),
            source_message_id: None,
            source_quote: None,
            created_at: at,
            updated_at: at,
            confirmed_at: None,
        };
        write(fx, bot, item);
    }
}

fn write(fx: &Fixture, bot: &BotRecord, item: ContextItem) {
    write_with(fx, bot, item, false);
}

fn write_with(fx: &Fixture, bot: &BotRecord, item: ContextItem, skip_budget_archive: bool) {
    let meta = WriteMeta {
        actor: "bot",
        trigger: "idle",
        bookmark: None,
        note: false,
        undoes: None,
        completes_build: false,
        skip_budget_archive,
    };
    fx.state
        .db
        .context_write(&bot.id, meta, |current| {
            Ok(vec![Mutation {
                action: "add",
                before: current.iter().find(|i| i.id == item.id).cloned(),
                after: Some(item.clone()),
                quote: None,
            }])
        })
        .unwrap();
}

fn script(fx: &Fixture, changes: Value) {
    let reply = json!({ "changes": changes }).to_string();
    fx.model.review_replies.lock().unwrap().push(reply);
}

/// A new turn, then a manual update.
async fn update(fx: &Fixture, bot: &BotRecord) {
    fx.turn(bot, "the build finished, thanks", "You are welcome.");
    fx.update(bot).await;
}

fn status(fx: &Fixture, bot: &BotRecord) -> Vec<String> {
    fx.state
        .db
        .context_items(&bot.id)
        .unwrap()
        .into_iter()
        .map(|i| i.status)
        .collect()
}

fn gone(item: &str) -> Value {
    json!({"item": item, "op": "done", "reason": "over", "momentary": true})
}

#[tokio::test]
async fn finished_state_is_closed_with_its_reason_and_can_be_undone() {
    let fx = fixture();
    let bot = fx.bot("b1", true);
    seed(
        &fx,
        &bot,
        &[("active_work", "Build in progress"), ("key_facts", "Port 4040"), ("focus", "Ship it")],
    );
    script(
        &fx,
        json!([{"item": "i1", "op": "done", "reason": "The build finished",
                "quote": "the build finished", "message": "m1"}]),
    );
    update(&fx, &bot).await;
    assert_eq!(status(&fx, &bot), ["done", "active", "active"]);
    let change = fx.state.db.context_changes(&bot.id, 1).unwrap().remove(0);
    assert_eq!(change.action, "done");
    assert_eq!(
        change.quote.as_deref(),
        Some("Clean-up: The build finished — “the build finished”")
    );
    assert_eq!(fx.calls(Kind::Verify).len(), 1);

    // Undone by the user, so the next clean-up leaves it.
    crate::bot_context_edit::undo(&fx.state, &bot, &change.id).unwrap();
    script(&fx, json!([gone("i1"), gone("i3")]));
    update(&fx, &bot).await;
    assert_eq!(status(&fx, &bot), ["active", "active", "done"]);
    let asked = fx.calls(Kind::Review)[1].last().unwrap().content.clone();
    assert!(asked.contains("i1 [active_work] (protected)"), "{asked}");
}

#[tokio::test]
async fn an_item_the_user_reopened_is_left_alone() {
    let fx = fixture();
    let bot = fx.bot("b1", true);
    seed(&fx, &bot, &[("focus", "Ship it")]);
    let id = fx.state.db.context_items(&bot.id).unwrap()[0].id.clone();
    for status in ["done", "active"] {
        let fields = crate::bot_context_edit::ItemFields {
            status: Some(status.into()),
            pinned: Some(false),
            ..Default::default()
        };
        crate::bot_context_edit::patch(
            &fx.state,
            &bot,
            crate::bot_context_edit::Editor::User,
            &id,
            &fields,
        )
        .unwrap();
    }
    script(&fx, json!([gone("i1")]));
    update(&fx, &bot).await;
    assert_eq!(status(&fx, &bot), ["active"]);
}

#[tokio::test]
async fn pinned_user_and_guarded_items_stay() {
    let fx = fixture();
    let bot = fx.bot("b1", true);
    seed(
        &fx,
        &bot,
        &[
            ("key_facts", "Pinned"),
            ("key_facts", "Edited by hand"),
            ("preferences", "Answer briefly"),
            ("decisions", "Use SQLite"),
            ("active_work", "Change the admin password"),
            ("key_facts", "Database at /srv/app.db"),
            ("key_facts", "Something else entirely"),
        ],
    );
    let mut items = fx.state.db.context_items(&bot.id).unwrap();
    items[0].pinned = true;
    items[1].edited_by = "user".into();
    write(&fx, &bot, items.remove(0));
    write(&fx, &bot, items.remove(0));
    script(
        &fx,
        json!([
            gone("i1"),
            gone("i2"),
            gone("i3"),
            {"item": "i3", "op": "outdated", "reason": "r", "quote": "You are welcome", "message": "m2"},
            gone("i4"),
            gone("i5"),
            {"item": "i5", "op": "done", "reason": "r", "by": "i7"},
            {"item": "i6", "op": "shorten", "text": "Database", "reason": "r"},
            {"item": "i6", "op": "merge", "into": "i7", "text": "Database elsewhere", "reason": "r"},
            {"item": "i7", "op": "done", "reason": "r", "quote": "nobody said this", "message": "m1"},
            {"item": "i7", "op": "outdated", "reason": "r"},
            {"item": "i9", "op": "done", "reason": "r", "momentary": true},
        ]),
    );
    update(&fx, &bot).await;
    assert!(status(&fx, &bot).iter().all(|s| s == "active"), "{:?}", status(&fx, &bot));
    assert!(fx.calls(Kind::Verify).is_empty(), "nothing reached the judge");
}

#[tokio::test]
async fn a_preference_goes_only_for_a_newer_one() {
    let fx = fixture();
    let bot = fx.bot("b1", true);
    seed(
        &fx,
        &bot,
        &[
            ("preferences", "Answer in English"),
            ("preferences", "Answer in Finnish"),
            ("key_facts", "a"),
            ("key_facts", "b"),
            ("key_facts", "c"),
            ("key_facts", "d"),
        ],
    );
    script(
        &fx,
        json!([
            {"item": "i2", "op": "outdated", "reason": "older wins?", "by": "i1"},
            {"item": "i1", "op": "outdated", "reason": "replaced", "by": "i2"},
        ]),
    );
    update(&fx, &bot).await;
    assert_eq!(status(&fx, &bot)[..2], ["outdated", "active"]);
}

#[tokio::test]
async fn a_standing_wish_is_never_done() {
    let fx = fixture();
    let bot = fx.bot("b1", true);
    seed(&fx, &bot, &[("preferences", "Whenever a worker finishes, merge it")]);
    script(
        &fx,
        json!([{"item": "i1", "op": "done", "reason": "merged",
                "quote": "the build finished", "message": "m1"}]),
    );
    update(&fx, &bot).await;
    assert_eq!(status(&fx, &bot), ["active"]);
}

#[tokio::test]
async fn a_decision_is_only_replaced_by_a_decision() {
    let fx = fixture();
    let bot = fx.bot("b1", true);
    seed(
        &fx,
        &bot,
        &[("decisions", "Keep the summarizer"), ("preferences", "Start after a while")],
    );
    script(
        &fx,
        json!([{"item": "i1", "op": "outdated", "reason": "replaced", "by": "i2"}]),
    );
    update(&fx, &bot).await;
    assert_eq!(status(&fx, &bot), ["active", "active"]);
}

#[tokio::test]
async fn merge_and_shorten_keep_values_and_rewrite_the_target() {
    let fx = fixture();
    let bot = fx.bot("b1", true);
    seed(
        &fx,
        &bot,
        &[
            ("key_facts", "The daemon listens on port 4040"),
            ("key_facts", "The daemon data lives in /data/mc"),
            ("focus", "Right now we are really working on the release of version 2.1"),
        ],
    );
    script(
        &fx,
        json!([
            {"item": "i1", "op": "merge", "into": "i2", "reason": "same daemon",
             "text": "Daemon: port 4040, data /data/mc"},
            {"item": "i3", "op": "shorten", "text": "Releasing 2.1", "reason": "wordy"},
        ]),
    );
    update(&fx, &bot).await;
    assert_eq!(status(&fx, &bot), ["outdated", "active", "active"]);
    assert_eq!(
        fx.texts(&bot)[1..],
        ["Daemon: port 4040, data /data/mc", "Releasing 2.1"]
    );
}

#[tokio::test]
async fn one_run_removes_at_most_a_third_of_the_page() {
    let fx = fixture();
    let bot = fx.bot("b1", true);
    let texts = ["a", "b", "c", "d", "e", "f"].map(|t| ("key_facts", t));
    seed(&fx, &bot, &texts);
    script(&fx, json!(["i1", "i2", "i3", "i4", "i5", "i6"].map(gone)));
    update(&fx, &bot).await;
    assert_eq!(
        status(&fx, &bot),
        ["done", "done", "active", "active", "active", "active"]
    );
}

#[tokio::test]
async fn a_failed_clean_up_keeps_the_page_and_the_update_succeeds() {
    let fx = fixture();
    let bot = fx.bot("b1", true);
    seed(&fx, &bot, &[("focus", "Ship it")]);
    fx.model.fail_review.store(true, Ordering::SeqCst);
    let mut events = fx.state.event_bus.subscribe();
    update(&fx, &bot).await;
    assert_eq!(status(&fx, &bot), ["active"]);
    let at = fx.state.db.context_state(&bot.id).unwrap();
    assert!(at.last_error.is_none() && at.bookmark_message_id.is_some());
    let stages: Vec<String> = drain(&mut events)
        .into_iter()
        .filter_map(|e| match e {
            mahcode_core::SystemEvent::BotContextProgress { stage, .. } => Some(stage),
            _ => None,
        })
        .collect();
    assert_eq!(stages.last().map(String::as_str), Some("cleaning"));
}

#[tokio::test]
async fn no_new_messages_means_no_clean_up() {
    let fx = fixture();
    let bot = fx.bot("b1", true);
    seed(&fx, &bot, &[("focus", "Ship it")]);
    fx.update(&bot).await;
    assert!(fx.calls(Kind::Review).is_empty());
}

#[tokio::test]
async fn a_page_over_its_target_is_condensed_harder() {
    let fx = fixture();
    let bot = fx.bot("b1", true);
    seed(&fx, &bot, &[("decisions", "Short")]);
    update(&fx, &bot).await;
    let long = "word ".repeat(90);
    seed(&fx, &fx.bot("b2", true), &[("decisions", long.as_str()); 15]);
    let big = fx.state.db.get_bot("b2").unwrap().unwrap();
    update(&fx, &big).await;
    let asked: Vec<bool> = fx
        .calls(Kind::Review)
        .iter()
        .map(|c| c.last().unwrap().content.contains("Condense harder"))
        .collect();
    assert_eq!(asked, [false, true]);
}

#[tokio::test]
async fn a_removal_the_judge_rejects_stays() {
    let fx = fixture();
    let bot = fx.bot("b1", true);
    seed(&fx, &bot, &[("focus", "Ship it")]);
    script(
        &fx,
        json!([{"item": "i1", "op": "done", "reason": "UNSUPPORTED", "momentary": true}]),
    );
    update(&fx, &bot).await;
    assert_eq!(status(&fx, &bot), ["active"]);
    assert_eq!(fx.calls(Kind::Verify).len(), 1);
}

fn seed_unarchived(fx: &Fixture, bot: &BotRecord, items: &[(&str, &str)]) {
    for (index, (section, text)) in items.iter().enumerate() {
        let at = Utc::now().timestamp_millis() - 100_000 + index as i64;
        let item = ContextItem {
            id: format!("seed-{}-{index}", bot.id),
            section: (*section).into(),
            text: (*text).into(),
            status: "active".into(),
            pinned: false,
            edited_by: "bot".into(),
            source_message_id: None,
            source_quote: None,
            created_at: at,
            updated_at: at,
            confirmed_at: None,
        };
        write_with(fx, bot, item, true);
    }
}

#[tokio::test]
async fn over_budget_page_runs_clean_up_with_zero_pending_messages() {
    let fx = fixture();
    let bot = fx.bot("b1", true);
    let long = "word ".repeat(90);
    let items: Vec<(&str, &str)> = (0..15).map(|_| ("decisions", long.as_str())).collect();
    seed_unarchived(&fx, &bot, &items);
    assert!(
        crate::bot_context::render(&fx.state.db.context_items(&bot.id).unwrap())
            .chars()
            .count()
            > crate::bot_context_review::SOFT_TARGET_CHARS
    );
    script(
        &fx,
        json!([{"item": "i1", "op": "outdated", "reason": "shipped spec", "over_budget": true}]),
    );
    // 0 pending messages, still triggers review because page > SOFT_TARGET_CHARS.
    fx.update(&bot).await;
    assert_eq!(fx.calls(Kind::Review).len(), 1);
    let asked = fx.calls(Kind::Review)[0].last().unwrap().content.clone();
    assert!(asked.contains("BUDGET PRESSURE:"), "{asked}");
    assert!(asked.contains("chars, added"), "{asked}");
    let judge = fx.calls(Kind::Verify)[0].last().unwrap().content.clone();
    assert!(judge.contains("BUDGET PRESSURE:"), "{judge}");
    assert_eq!(status(&fx, &bot)[0], "archived", "retired only for room");
}

#[tokio::test]
async fn new_active_work_survives_when_clean_up_retires_old_decisions_first() {
    let fx = fixture();
    let bot = fx.bot("b1", true);
    let long = "x".repeat(450);
    // 18 * 450 = 8,100 chars > BUDGET_CHARS, all in decisions.
    let items: Vec<(&str, &str)> = (0..18).map(|_| ("decisions", long.as_str())).collect();
    seed_unarchived(&fx, &bot, &items);
    script(
        &fx,
        json!([
            {"item": "i1", "op": "outdated", "reason": "old shipped spec", "over_budget": true},
            {"item": "i2", "op": "outdated", "reason": "old shipped spec", "over_budget": true},
            {"item": "i3", "op": "outdated", "reason": "old shipped spec", "over_budget": true},
        ]),
    );
    fx.turn(&bot, "FACT: active_work | Brand new active task", "ok");
    fx.update(&bot).await;
    let stored = fx.state.db.context_items(&bot.id).unwrap();
    let active_work = stored
        .iter()
        .find(|i| i.text == "Brand new active task")
        .expect("new active_work must exist");
    assert_eq!(
        active_work.status, "active",
        "new active_work must survive because clean_up retired old decisions before budget_archive"
    );
    assert!(
        crate::bot_context::render(&stored).chars().count() <= crate::bot_context::BUDGET_CHARS
    );
}

#[tokio::test]
async fn over_budget_relaxes_shorten_and_merge_while_protecting_security_and_pinned() {
    let fx = fixture();
    let bot = fx.bot("b1", true);
    let long = "x".repeat(420);
    let mut items: Vec<(&str, &str)> = (0..14).map(|_| ("decisions", long.as_str())).collect();
    items.push(("decisions", "Pinned item that must stay"));
    items.push(("active_work", "Rotate the leaked api key token-123"));
    items.push(("key_facts", "Service uses commit abc123def and port 8080"));
    items.push(("key_facts", "Service lives at /srv/svc and flag --verbose"));
    items.push(("key_facts", "Service config is /etc/svc.toml"));
    seed_unarchived(&fx, &bot, &items);
    let mut saved = fx.state.db.context_items(&bot.id).unwrap();
    saved[14].pinned = true;
    write_with(&fx, &bot, saved[14].clone(), true);

    script(
        &fx,
        json!([
            {"item": "i15", "op": "outdated", "reason": "try pinned", "over_budget": true},
            {"item": "i16", "op": "outdated", "reason": "try secret", "over_budget": true},
            {"item": "i16", "op": "shorten", "text": "Short", "reason": "drops reminder"},
            {"item": "i17", "op": "shorten", "text": "Service port 8080", "reason": "drop hash"},
            {"item": "i18", "op": "merge", "into": "i19", "text": "Service at /srv/svc, /etc/svc.toml", "reason": "merge"},
        ]),
    );
    fx.update(&bot).await;
    let stored = fx.state.db.context_items(&bot.id).unwrap();
    assert_eq!(stored[14].status, "active", "pinned stays");
    assert_eq!(stored[15].status, "active", "security reminder stays");
    assert_eq!(stored[15].text, "Rotate the leaked api key token-123");
    assert_eq!(stored[16].status, "active");
    assert_eq!(stored[16].text, "Service port 8080");
    assert_eq!(stored[17].status, "outdated", "merged even though --verbose dropped");
    assert_eq!(stored[18].status, "active");
    assert_eq!(stored[18].text, "Service at /srv/svc, /etc/svc.toml");
}

#[tokio::test]
async fn second_clean_up_pass_runs_when_still_over_budget_cap() {
    let fx = fixture();
    let bot = fx.bot("b1", true);
    let long = "x".repeat(450);
    // 20 * 450 = 9,000 chars > BUDGET_CHARS (8,000)
    let items: Vec<(&str, &str)> = (0..20).map(|_| ("decisions", long.as_str())).collect();
    seed_unarchived(&fx, &bot, &items);
    // First pass removes 1 item -> still ~8,550 > 8,000, so a second pass runs.
    script(
        &fx,
        json!([{"item": "i1", "op": "outdated", "reason": "old", "over_budget": true}]),
    );
    // Second pass removes 2 more -> <= 8,000 chars.
    script(
        &fx,
        json!([
            {"item": "i1", "op": "outdated", "reason": "old", "over_budget": true},
            {"item": "i2", "op": "outdated", "reason": "old", "over_budget": true},
        ]),
    );
    fx.update(&bot).await;
    assert_eq!(fx.calls(Kind::Review).len(), 2);
    assert!(
        crate::bot_context::render(&fx.state.db.context_items(&bot.id).unwrap())
            .chars()
            .count()
            <= crate::bot_context::BUDGET_CHARS
    );
}

#[tokio::test]
async fn mid_chunk_failure_runs_budget_backstop() {
    let fx = fixture();
    let bot = fx.bot("b1", true);
    let long = "x".repeat(450);
    // 18 * 450 = 8,100 chars > BUDGET_CHARS (8,000), all in decisions.
    let items: Vec<(&str, &str)> = (0..18).map(|_| ("decisions", long.as_str())).collect();
    seed_unarchived(&fx, &bot, &items);
    let filler = "word ".repeat(3_500);
    fx.turn(&bot, &format!("FACT: active_work | Chunk one\n{filler}"), "ok");
    fx.turn(&bot, &format!("FACT: active_work | Chunk two\n{filler}"), "ok");
    *fx.model.fail_on.lock().unwrap() = Some("Chunk two".into());
    fx.update(&bot).await;
    assert!(
        crate::bot_context::render(&fx.state.db.context_items(&bot.id).unwrap())
            .chars()
            .count()
            <= crate::bot_context::BUDGET_CHARS,
        "backstop must enforce BUDGET_CHARS even when chunk 2 fails"
    );
}

#[tokio::test]
async fn clean_up_pass_with_zero_reduction_skips_second_pass() {
    let fx = fixture();
    let bot = fx.bot("b1", true);
    let long = "x".repeat(450);
    let items: Vec<(&str, &str)> = (0..20).map(|_| ("decisions", long.as_str())).collect();
    seed_unarchived(&fx, &bot, &items);
    script(&fx, json!([]));
    script(
        &fx,
        json!([{"item": "i1", "op": "outdated", "reason": "should not run", "over_budget": true}]),
    );
    fx.update(&bot).await;
    assert_eq!(fx.calls(Kind::Review).len(), 1);
    assert!(
        crate::bot_context::render(&fx.state.db.context_items(&bot.id).unwrap())
            .chars()
            .count()
            <= crate::bot_context::BUDGET_CHARS,
        "backstop still runs after skipped follow-up pass"
    );
}

#[tokio::test]
async fn over_budget_never_retires_rule_worded_or_parked_items() {
    let fx = fixture();
    let bot = fx.bot("b1", true);
    let long = "x".repeat(450);
    let mut items: Vec<(&str, &str)> = (0..18).map(|_| ("decisions", long.as_str())).collect();
    items.push(("preferences", "Always keep commits small"));
    items.push(("open_questions", "Waiting for vendor reply on TLS"));
    items.push(("open_questions", "Remind me to renew the cert"));
    seed_unarchived(&fx, &bot, &items);
    script(
        &fx,
        json!([
            {"item": "i19", "op": "outdated", "reason": "over cap", "over_budget": true},
            {"item": "i20", "op": "outdated", "reason": "over cap", "over_budget": true},
            {"item": "i21", "op": "outdated", "reason": "over cap", "over_budget": true},
        ]),
    );
    fx.turn(&bot, "hello", "hi");
    fx.update(&bot).await;
    assert!(fx.calls(Kind::Verify).is_empty(), "none may reach the judge");
}

#[tokio::test]
async fn over_target_shorten_keeps_paths_and_urls_but_allows_dropping_symbols_and_numbers() {
    let fx = fixture();
    let bot = fx.bot("b1", true);
    let long = "x".repeat(420);
    let mut items: Vec<(&str, &str)> = (0..15).map(|_| ("decisions", long.as_str())).collect();
    items.push((
        "key_facts",
        "API https://example.com/api returns 409 after 30-second timeout in foo_bar::run (b297504e)",
    ));
    items.push((
        "key_facts",
        "Logs live in /var/log/mahcode/server.log with commit deadbeef",
    ));
    seed_unarchived(&fx, &bot, &items);
    script(
        &fx,
        json!([
            // Drops URL -> must be rejected.
            {"item": "i16", "op": "shorten", "text": "API returns 409", "reason": "drop url"},
            // Keeps URL, drops 409/30-second/foo_bar::run/b297504e -> allowed.
            {"item": "i16", "op": "shorten", "text": "API endpoint at https://example.com/api", "reason": "condense"},
            // Drops path -> must be rejected.
            {"item": "i17", "op": "shorten", "text": "Logs live on disk", "reason": "drop path"},
        ]),
    );
    fx.turn(&bot, "hello", "hi");
    fx.update(&bot).await;
    let stored = fx.state.db.context_items(&bot.id).unwrap();
    assert_eq!(stored[15].text, "API endpoint at https://example.com/api");
    assert_eq!(
        stored[16].text,
        "Logs live in /var/log/mahcode/server.log with commit deadbeef"
    );
}

#[tokio::test]
async fn cap_prioritizes_evidenced_over_stale_over_over_budget() {
    let fx = fixture();
    let bot = fx.bot("b1", true);
    let old = Utc::now().timestamp_millis() - 10 * 24 * 60 * 60 * 1000;
    let long = "x".repeat(420);
    // 15 decisions (~6,300 chars > SOFT_TARGET_CHARS, <= BUDGET_CHARS -> cap = active/3 = 5)
    let items: Vec<(&str, &str)> = (0..15).map(|_| ("decisions", long.as_str())).collect();
    seed_unarchived(&fx, &bot, &items);
    // Age them so stale is allowed.
    for mut item in fx.state.db.context_items(&bot.id).unwrap() {
        item.created_at = old;
        item.updated_at = old;
        item.confirmed_at = Some(old);
        write_with(&fx, &bot, item, true);
    }
    // Propose 3 over_budget, 3 stale, 2 evidenced (quote). Total 8; cap = 5.
    // Expected kept removals: 2 evidenced + 3 stale; 0 over_budget.
    script(
        &fx,
        json!([
            {"item": "i1", "op": "outdated", "reason": "budget", "over_budget": true},
            {"item": "i2", "op": "outdated", "reason": "budget", "over_budget": true},
            {"item": "i3", "op": "outdated", "reason": "budget", "over_budget": true},
            {"item": "i4", "op": "outdated", "reason": "old", "stale": true},
            {"item": "i5", "op": "outdated", "reason": "old", "stale": true},
            {"item": "i6", "op": "outdated", "reason": "old", "stale": true},
            {"item": "i7", "op": "outdated", "reason": "said", "quote": "the build finished", "message": "m1"},
            {"item": "i8", "op": "outdated", "reason": "said", "quote": "the build finished", "message": "m1"},
        ]),
    );
    update(&fx, &bot).await;
    let statuses = status(&fx, &bot);
    assert_eq!(&statuses[..3], ["active", "active", "active"], "over_budget last");
    assert_eq!(&statuses[3..6], ["outdated", "outdated", "outdated"], "stale second");
    assert_eq!(&statuses[6..8], ["outdated", "outdated"], "evidenced first");
}
