//! MCP tools `bot_context_get`, `bot_context_search` and `bot_context_save`.

use serde_json::{Map, Value, json};

use crate::AppState;
use crate::bot_context_edit::{self as edit, EditError, Editor, ItemFields};
use crate::db_bots::BotRecord;
use crate::mcp::{ERR_INTERNAL_ERROR, ERR_INVALID_PARAMS, MethodError};

pub(crate) fn tools_catalog() -> Vec<Value> {
    let bot_id =
        json!({ "type": "string", "description": "Optional bot id (defaults to caller's bot)." });
    vec![
        json!({
            "name": "bot_context_get",
            "description": "Read a Project Bot's Bot Context: the rendered page, its active items (with ids) and how many others are off the page. Defaults to the caller session's bot.",
            "inputSchema": { "type": "object", "properties": { "bot_id": bot_id }, "required": [] }
        }),
        json!({
            "name": "bot_context_search",
            "description": "Search your own older facts that are off the Bot Context page (archived, done, outdated, earlier wordings), or your chat when no fact matches. Use it before saying you don't remember. It matches words, not meaning, and facts are often written in English: always give English key words and synonyms, plus the chat's language. Restore a fact with bot_context_save (item_id, status active).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "query": { "type": "string" },
                    "limit": { "type": "integer", "minimum": 1, "maximum": crate::bot_context_search::MAX_LIMIT },
                },
                "required": ["query"]
            }
        }),
        json!({
            "name": "bot_context_save",
            "description": "Add an item to your Bot Context, or update one by item_id. Keep it to one or two sentences with exact paths, ids and values. Never store secrets. Pinned items cannot be changed.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "bot_id": bot_id,
                    "item_id": { "type": "string", "description": "Item to update; omit to add." },
                    "section": { "type": "string", "enum": ["focus", "active_work", "decisions", "preferences", "open_questions", "key_facts"] },
                    "text": { "type": "string" },
                    "status": { "type": "string", "enum": ["active", "archived", "done", "outdated"] },
                },
                "required": []
            }
        }),
    ]
}

fn method_error(error: EditError) -> MethodError {
    let (rpc, code, message) = match error {
        EditError::Invalid(code, message) => (ERR_INVALID_PARAMS, code, message),
        EditError::NotFound => (ERR_INVALID_PARAMS, "not_found", "item not found".into()),
        EditError::Conflict(code) => (ERR_INVALID_PARAMS, code, code.replace('_', " ")),
        EditError::Internal(error) => (ERR_INTERNAL_ERROR, "internal_error", error.to_string()),
    };
    (rpc, message, Some(json!({ "error": code })))
}

/// Keep the active items only, so years of closed facts cannot flood a
/// context; the others are counted and reached by search.
fn page_only(view: &mut Value) {
    let mut others = std::collections::BTreeMap::<String, usize>::new();
    if let Some(items) = view.get_mut("items").and_then(Value::as_array_mut) {
        items.retain(|item| {
            let status = item["status"].as_str().unwrap_or_default();
            if status != "active" {
                *others.entry(status.to_string()).or_default() += 1;
            }
            status == "active"
        });
    }
    view["other_items"] = json!(others);
}

pub(crate) fn call(
    state: &AppState,
    name: &str,
    arguments: &Map<String, Value>,
    bot: &BotRecord,
) -> Result<Value, MethodError> {
    let to_json = |value: Result<Value, serde_json::Error>| {
        value.map_err(|e| (ERR_INTERNAL_ERROR, e.to_string(), None))
    };
    if name == "bot_context_get" {
        let view = edit::view(state, bot).map_err(|e| method_error(e.into()))?;
        let mut view = to_json(serde_json::to_value(view))?;
        page_only(&mut view);
        return Ok(view);
    }
    if name == "bot_context_search" {
        let query = arguments.get("query").and_then(Value::as_str).map(str::trim);
        let Some(query) = query.filter(|q| !q.is_empty()) else {
            return Err(method_error(EditError::Invalid(
                "missing_field",
                "query is required".into(),
            )));
        };
        let limit = arguments.get("limit").and_then(Value::as_u64);
        let found = crate::bot_context_search::search(state, bot, query, limit)
            .map_err(|e| method_error(e.into()))?;
        return to_json(serde_json::to_value(found));
    }
    if !bot.context_enabled {
        return Err(method_error(EditError::Invalid(
            "context_disabled",
            "Bot Context is off for this bot".into(),
        )));
    }
    let text = |key: &str| {
        arguments
            .get(key)
            .and_then(Value::as_str)
            .map(str::to_string)
    };
    let fields = ItemFields {
        section: text("section"),
        text: text("text"),
        status: text("status"),
        pinned: None,
    };
    let item = match text("item_id").filter(|id| !id.is_empty()) {
        Some(id) => edit::patch(state, bot, Editor::Bot, &id, &fields),
        None => edit::add(state, bot, Editor::Bot, &fields),
    }
    .map_err(method_error)?;
    to_json(serde_json::to_value(item))
}
