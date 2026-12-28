//! Matching, the search tool, the hint line, the archived status and bring-back.

use chrono::Utc;
use serde_json::{Value, json};

use super::{MAX_LIMIT, rank};
use crate::bot_context::{BUDGET_CHARS, ContextItem, Mutation, budget_archive, render};
use crate::bot_context_edit::{self as edit, Editor, ItemFields};
use crate::bot_context_test_support::{Fixture, fixture};
use crate::db_bot_context::WriteMeta;
use crate::db_bots::BotRecord;
use crate::mcp::{JsonRpcRequest, handle_mcp_request_scoped};

fn top(query: &str, documents: &[&str]) -> Option<usize> {
    rank(query, documents).first().map(|(index, _)| *index)
}

#[test]
fn matching_tolerates_word_forms_cyrillic_and_parts_of_words() {
    let docs = [
        "The second computer has 32 GB of RAM",
        "Varg runs their own relay and infrastructure",
        "Перезапускать демон только по просьбе",
        "Bot replies go to Telegram",
    ];
    assert_eq!(top("computers memory 32", &docs), Some(0));
    assert_eq!(top("varg relays infra", &docs), Some(1));
    assert_eq!(top("перезапуск демона", &docs), Some(2));
    assert_eq!(top("gram replies", &docs), Some(3));
    assert_eq!(rank("kubernetes cluster", &docs), Vec::new());
    assert_eq!(rank("что мы обсуждали", &docs), Vec::new(), "only stopwords");
}

fn item(id: &str, section: &str, text: &str, at: i64) -> ContextItem {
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

fn write(fx: &Fixture, bot: &BotRecord, action: &'static str, before: Option<ContextItem>, after: ContextItem) {
    let meta = WriteMeta {
        actor: "bot",
        trigger: "idle",
        bookmark: None,
        note: false,
        undoes: None,
        completes_build: false,
        skip_budget_archive: true,
    };
    fx.state
        .db
        .context_write(&bot.id, meta, |_| {
            Ok(vec![Mutation {
                action,
                before: before.clone(),
                after: Some(after.clone()),
                quote: Some("Clean-up: shipped".into()),
            }])
        })
        .unwrap();
}

fn tool(fx: &Fixture, caller: &BotRecord, name: &str, arguments: Value) -> Value {
    let request = JsonRpcRequest {
        jsonrpc: "2.0".into(),
        id: Some(json!(1)),
        method: "tools/call".into(),
        params: Some(json!({ "name": name, "arguments": arguments })),
    };
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let response = runtime.block_on(handle_mcp_request_scoped(
        &fx.state,
        request,
        Some(caller.session_id),
        None,
    ));
    let value = serde_json::to_value(response).unwrap();
    let text = value["result"]["content"][0]["text"].as_str();
    text.and_then(|t| serde_json::from_str(t).ok())
        .unwrap_or(value)
}

fn closed_fact(fx: &Fixture, bot: &BotRecord, id: &str, text: &str, status: &str) {
    let before = item(id, "key_facts", text, 1_000);
    write(fx, bot, "add", None, before.clone());
    let after = ContextItem {
        status: status.into(),
        ..before.clone()
    };
    write(fx, bot, "outdated", Some(before), after);
}

#[test]
fn search_finds_closed_facts_and_earlier_wordings_of_the_caller_only() {
    let fx = fixture();
    let bot = fx.bot("b1", true);
    let other = fx.bot("b2", true);
    closed_fact(&fx, &bot, "a", "The office printer is on port 9100", "archived");
    closed_fact(&fx, &other, "x", "The office printer password lives elsewhere", "done");
    let old = item("m", "decisions", "Restart the daemon every 30 minutes", 2_000);
    write(&fx, &bot, "add", None, old.clone());
    let new = ContextItem {
        text: "Restart the daemon every 40 minutes".into(),
        ..old.clone()
    };
    write(&fx, &bot, "update", Some(old), new);

    let found = tool(&fx, &bot, "bot_context_search", json!({"query": "printers", "bot_id": "b2"}));
    let facts = found["facts"].as_array().unwrap();
    assert_eq!(facts.len(), 1, "{found}");
    assert_eq!(facts[0]["item_id"], "a");
    assert_eq!(facts[0]["status"], "archived");
    assert_eq!(facts[0]["reason"], "no room on the page");

    let found = tool(&fx, &bot, "bot_context_search", json!({"query": "daemon restart 30"}));
    assert_eq!(found["facts"][0]["status"], "earlier wording", "{found}");
    assert!(found["facts"][0]["now"].as_str().unwrap().contains("40 minutes"));
}

#[test]
fn chat_answers_only_when_no_fact_does() {
    let fx = fixture();
    let bot = fx.bot("b1", true);
    fx.turn(&bot, "the aquarium light runs from nine to five", "Noted.");
    fx.turn(&bot, "what did we say about the aquarium?", "Looking.");
    let found = tool(&fx, &bot, "bot_context_search", json!({"query": "aquarium light"}));
    assert_eq!(found["facts"], json!([]));
    let chat = found["chat"].as_array().unwrap();
    assert_eq!(chat.len(), 1, "the question itself is left out: {found}");
    assert_eq!(chat[0]["around_index"], 0);

    closed_fact(&fx, &bot, "a", "Aquarium light schedule is 9 to 5", "done");
    let found = tool(&fx, &bot, "bot_context_search", json!({"query": "aquarium light", "limit": 99}));
    assert!(found.get("chat").is_none(), "{found}");
    assert!(found["facts"].as_array().unwrap().len() <= MAX_LIMIT);
}

#[test]
fn get_returns_the_page_and_counts_the_rest() {
    let fx = fixture();
    let bot = fx.bot("b1", true);
    write(&fx, &bot, "add", None, item("live", "focus", "Ship the search", 1));
    closed_fact(&fx, &bot, "a", "Old printer", "archived");
    closed_fact(&fx, &bot, "d", "Old build", "done");
    let read = tool(&fx, &bot, "bot_context_get", json!({}));
    assert_eq!(read["items"].as_array().unwrap().len(), 1, "{read}");
    assert_eq!(read["other_items"], json!({"archived": 1, "done": 1}));
}

fn long(id: &str, section: &str, lead: &str, at: i64) -> ContextItem {
    item(id, section, &format!("{lead} {}", "x".repeat(450)), at)
}

#[test]
fn a_new_fact_outlives_old_specs_and_protected_items_stay() {
    let mut items: Vec<ContextItem> = (0..18)
        .map(|n| long(&format!("d{n}"), "decisions", "shipped spec", n))
        .collect();
    // A rewrite by the clean-up does not make an old spec new.
    items[0].updated_at = 1_000;
    items.push(long("rule", "preferences", "Always answer in Russian.", 0));
    let mut edited = long("user", "key_facts", "typed by hand", 0);
    edited.edited_by = "user".into();
    items.push(edited);
    items.push(long("back", "key_facts", "brought back", 0));
    items.push(long("new", "key_facts", "just said", 500));
    let restored = std::iter::once("back".to_string()).collect();
    let cut = budget_archive(&items, &restored, 2_000);
    let ids: Vec<&str> = cut
        .iter()
        .map(|m| m.after.as_ref().unwrap().id.as_str())
        .collect();
    assert_eq!(ids[0], "d0", "{ids:?}");
    assert!(!ids.iter().any(|id| ["rule", "user", "back", "new"].contains(id)));
    assert!(cut.iter().all(|m| m.after.as_ref().unwrap().status == "archived"));
    let kept: Vec<ContextItem> = items
        .into_iter()
        .filter(|i| !ids.contains(&i.id.as_str()))
        .collect();
    assert!(render(&kept).chars().count() <= BUDGET_CHARS);
}

fn status_of(fx: &Fixture, bot: &BotRecord, id: &str) -> String {
    let items = fx.state.db.context_items(&bot.id).unwrap();
    items.into_iter().find(|i| i.id == id).unwrap().status
}

fn set_status(fx: &Fixture, bot: &BotRecord, editor: Editor, id: &str, status: &str) {
    let fields = ItemFields {
        status: Some(status.into()),
        ..Default::default()
    };
    edit::patch(&fx.state, bot, editor, id, &fields).unwrap();
}

#[test]
fn a_restored_item_is_not_cut_straight_away_and_undo_restores_the_archive() {
    let fx = fixture();
    let bot = fx.bot("b1", true);
    for n in 0..20 {
        let fact = long(&format!("f{n:02}"), "decisions", "spec", 1_000 + n);
        write(&fx, &bot, "add", None, fact);
    }
    let items = fx.state.db.context_items(&bot.id).unwrap();
    let cut = budget_archive(&items, &Default::default(), Utc::now().timestamp_millis());
    let first = cut[0].clone();
    write(&fx, &bot, "archive", first.before.clone(), first.after.clone().unwrap());
    for editor in [Editor::User, Editor::Bot] {
        set_status(&fx, &bot, editor, "f00", "active");
        assert_eq!(status_of(&fx, &bot, "f00"), "active");
        set_status(&fx, &bot, editor, "f00", "archived");
    }
    let change = fx.state.db.context_changes(&bot.id, 1).unwrap().remove(0);
    assert_eq!(change.action, "archive");
    edit::undo(&fx.state, &bot, &change.id).unwrap();
    assert_eq!(status_of(&fx, &bot, "f00"), "active");
}

#[tokio::test]
async fn a_restated_archived_fact_comes_back_instead_of_a_copy() {
    let fx = fixture();
    let bot = fx.bot("b1", true);
    let before = item("a", "key_facts", "The office printer is on port 9100", 1_000);
    write(&fx, &bot, "add", None, before.clone());
    let after = ContextItem {
        status: "archived".into(),
        ..before.clone()
    };
    write(&fx, &bot, "archive", Some(before), after);
    fx.turn(
        &bot,
        "FACT: key_facts | The office printer is on port 9100",
        "Noted.",
    );
    fx.update(&bot).await;
    let items = fx.state.db.context_items(&bot.id).unwrap();
    assert_eq!(items.len(), 1, "{items:?}");
    assert_eq!(items[0].status, "active");
    assert!(items[0].source_message_id.is_some());
}

#[test]
fn old_space_cuts_migrate_to_archived_and_can_still_be_undone() {
    let fx = fixture();
    let bot = fx.bot("b1", true);
    for (id, action) in [("cut", "archive"), ("wrong", "outdated")] {
        let before = item(id, "key_facts", id, 1_000);
        write(&fx, &bot, "add", None, before.clone());
        let after = ContextItem {
            status: "outdated".into(),
            ..before.clone()
        };
        write(&fx, &bot, action, Some(before), after);
    }
    for _ in 0..2 {
        crate::db_migrations_bots::migrate_bots(&fx.state.db.lock()).unwrap();
    }
    assert_eq!(status_of(&fx, &bot, "cut"), "archived");
    assert_eq!(status_of(&fx, &bot, "wrong"), "outdated");
    let change = fx
        .state
        .db
        .context_changes(&bot.id, 10)
        .unwrap()
        .into_iter()
        .find(|c| c.action == "archive")
        .unwrap();
    edit::undo(&fx.state, &bot, &change.id).unwrap();
    assert_eq!(status_of(&fx, &bot, "cut"), "active");
}

#[test]
fn only_a_bot_with_a_context_gets_the_search_loaded_up_front() {
    let fx = fixture();
    let name = format!("{}bot_context_search", crate::native_mcp::PREFIX);
    for (id, context) in [("on", true), ("off", false)] {
        let bot = fx.bot(id, context);
        let mut tools = mahcode_core::tool::ToolRegistry::new();
        let mut on_demand = Default::default();
        super::load_directly(&fx.state, bot.session_id, &mut tools, &mut on_demand);
        assert_eq!(on_demand.pinned.contains(&name), context, "{id}");
    }
}
