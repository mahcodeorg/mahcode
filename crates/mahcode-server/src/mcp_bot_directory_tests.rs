//! `list_bots` is a compact directory for finding a colleague.

use serde_json::json;

use super::{PROJECT, call_tool, harness, seed_bot};
use crate::db_bots::BotPatch;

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
