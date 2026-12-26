//! `list_bots` is a compact directory for finding a colleague.

use mahcode_core::{SessionId, SessionStatus};
use serde_json::{Value, json};

use super::{PROJECT, call_tool, harness, insert_test_session, seed_bot};
use crate::AppState;
use crate::db_bots::{BotPatch, BotRecord};
use crate::personal::permissions::BotKind;

#[tokio::test]
async fn list_bots_returns_only_what_finding_a_bot_needs() {
    let h = harness();
    let state = &h.state;
    let bot = seed_bot(state, "bot-dir", "Archivist");
    let patch = BotPatch {
        description: Some("é".repeat(400)),
        instructions: Some("Long charter. ".repeat(2000)),
        ..Default::default()
    };
    state.db.update_bot(&bot.id, &patch).unwrap();

    let out = call_tool(state, "list_bots", json!({}), None).await.unwrap();
    let row = out["bots"][0].as_object().unwrap();
    let mut keys: Vec<&str> = row.keys().map(String::as_str).collect();
    keys.sort_unstable();
    let expected = [
        "description",
        "id",
        "kind",
        "name",
        "project_id",
        "project_name",
        "session_id",
        "status",
    ];
    assert_eq!(keys, expected);
    assert_eq!(row["session_id"], bot.session_id.to_string());
    assert_eq!(row["project_id"], PROJECT);
    assert_eq!(row["project_name"], state.db.get_project_by_id(PROJECT).unwrap().unwrap().name);
    assert_eq!(row["kind"], "project");
    assert_eq!(row["status"], "idle");
    let description = row["description"].as_str().unwrap();
    assert_eq!(description.chars().count(), 160);
    assert!(description.ends_with('…'));
    assert!(out.to_string().len() < 1000, "{out}");

    let full = call_tool(state, "bot_get", json!({ "bot_id": bot.id }), None).await.unwrap();
    assert!(full["instructions"].as_str().unwrap().len() > 1000);
}

/// Adds `bot-row` with the two texts stored exactly as given.
fn insert_row(state: &AppState, kind: BotKind, description: &str, instructions: &str) -> BotRecord {
    let mut bot = seed_bot(state, "bot-seed", "Seed");
    bot.id = "bot-row".into();
    bot.session_id = SessionId::new();
    insert_test_session(state, bot.session_id, PROJECT, None, "Row", SessionStatus::Idle);
    bot.kind = kind;
    bot.description = description.into();
    bot.instructions = instructions.into();
    state.db.insert_bot(&bot).unwrap();
    bot
}

/// The directory row of a bot with these texts.
async fn row_for(kind: BotKind, description: &str, instructions: &str) -> Value {
    let h = harness();
    insert_row(&h.state, kind, description, instructions);
    let out = call_tool(&h.state, "list_bots", json!({}), None).await.unwrap();
    let rows = out["bots"].as_array().unwrap();
    rows.iter().find(|row| row["id"] == "bot-row").unwrap().clone()
}

async fn excerpt_of(instructions: &str) -> String {
    let row = row_for(BotKind::Project, "", instructions).await;
    assert_eq!(row["description"], "");
    row["instructions_excerpt"].as_str().unwrap().to_string()
}

#[tokio::test]
async fn a_description_is_shown_without_an_excerpt() {
    let row = row_for(BotKind::Project, "Keeps the docs.", "Secret charter.").await;
    assert_eq!(row["description"], "Keeps the docs.");
    assert!(row.get("instructions_excerpt").is_none(), "{row}");
}

#[tokio::test]
async fn a_missing_description_gives_an_excerpt_of_the_instructions() {
    for description in ["", " \n\t "] {
        let row = row_for(BotKind::Project, description, "  Review\n\n the\tpatches. ").await;
        assert_eq!(row["description"], "");
        assert_eq!(row["instructions_excerpt"], "Review the patches.");
    }
}

#[tokio::test]
async fn with_neither_the_description_stays_empty() {
    for instructions in ["", " \n\t "] {
        let row = row_for(BotKind::Project, "", instructions).await;
        assert_eq!(row["description"], "");
        assert!(row.get("instructions_excerpt").is_none(), "{row}");
    }
}

#[tokio::test]
async fn a_long_excerpt_is_one_line_cut_at_a_word_end() {
    let text = excerpt_of(&"abcdef\n\n".repeat(100)).await;
    assert_eq!(text, format!("{}…", ["abcdef"; 28].join(" ")));

    // A word ending exactly at the limit is kept whole.
    let exact = format!("{} {}", "a".repeat(150), "b".repeat(49));
    assert_eq!(excerpt_of(&exact).await, exact);
    assert_eq!(excerpt_of(&format!("{exact} more")).await, format!("{exact}…"));

    // Without a usable word end the cut is at the limit.
    let text = excerpt_of(&format!("See {}", "x".repeat(400))).await;
    assert_eq!(text, format!("See {}…", "x".repeat(196)));
}

#[tokio::test]
async fn an_excerpt_is_cut_between_non_ascii_characters() {
    for symbol in ["ж", "🦀"] {
        let text = excerpt_of(&symbol.repeat(300)).await;
        assert_eq!(text, format!("{}…", symbol.repeat(200)));
    }
    let text = excerpt_of(&"Проверяет код 🦀 ".repeat(40)).await;
    assert!(text.ends_with('…') && text.chars().count() <= 201, "{text}");
    assert!(text.starts_with("Проверяет код 🦀 Проверяет"), "{text}");
}

#[tokio::test]
async fn a_personal_bot_never_shows_its_instructions() {
    for description in ["", "  "] {
        let row = row_for(BotKind::Personal, description, "Owner's secret.").await;
        assert_eq!(row["description"], description);
        assert!(row.get("instructions_excerpt").is_none(), "{row}");
        assert!(!row.to_string().contains("secret"), "{row}");
    }
}

#[tokio::test]
async fn a_private_bot_never_shows_its_instructions() {
    let h = harness();
    let state = &h.state;
    let bot = insert_row(state, BotKind::Personal, "", "Owner's secret.");
    state.db.set_bot_private(&bot, true).unwrap();

    let out = call_tool(state, "list_bots", json!({}), None).await.unwrap();
    assert!(out.to_string().contains("bot-row"), "{out}");
    assert!(!out.to_string().contains("secret"), "{out}");
}
