//! `message_bot` and `tell_person`: offered to a personal bot's own chat only,
//! never to what it starts, to project bots or to plain sessions.

use mahcode_core::tool::ToolRegistry;
use mahcode_core::tool_deferral::OnDemandSettings;
use mahcode_core::{MessageId, SessionId};
use serde_json::{Map, Value, json};

use crate::AppState;
use crate::db_bots::BotRecord;
use crate::personal::{BotKind, turn_limit::TurnLimit};
use crate::telegram::TelegramHandle;

use super::store::BotMessage;
use super::{MAX_HOPS, PAIR_LIMIT, PAIR_WINDOW_SECS};

pub(crate) const MESSAGE: &str = "message_bot";
pub(crate) const TELL: &str = "tell_person";
const MAX_TEXT_CHARS: usize = 4_000;

/// The personal bot whose own chat `caller` is.
fn own_bot(state: &AppState, caller: Option<SessionId>) -> Option<BotRecord> {
    let bot = state.db.get_bot_by_session_id(&caller?).ok().flatten()?;
    (bot.kind == BotKind::Personal).then_some(bot)
}

/// The other personal bots and whom they belong to, by name.
pub(crate) fn others(state: &AppState, bot_id: &str) -> Vec<(BotRecord, String)> {
    let mut bots = state.db.list_bots(None).unwrap_or_default();
    bots.retain(|bot| bot.kind == BotKind::Personal && bot.id != bot_id);
    bots.sort_by(|a, b| (&a.name, &a.id).cmp(&(&b.name, &b.id)));
    let owners = state.db.bot_owners().unwrap_or_default();
    bots.into_iter()
        .map(|bot| {
            let owner = owners.get(&bot.id).cloned().unwrap_or_default();
            (bot, owner)
        })
        .collect()
}

/// The names of the tools `caller` gets.
pub(crate) fn offered(state: &AppState, caller: SessionId) -> Vec<&'static str> {
    match own_bot(state, Some(caller)) {
        Some(bot) if others(state, &bot.id).is_empty() => vec![TELL],
        Some(_) => vec![MESSAGE, TELL],
        None => Vec::new(),
    }
}

/// Add their MCP `tools/list` entries for `caller`.
pub(crate) fn add_to(state: &AppState, caller: Option<SessionId>, tools: &mut Vec<Value>) {
    let Some(caller) = caller else { return };
    for name in offered(state, caller) {
        tools.push(if name == MESSAGE {
            json!({
                "name": MESSAGE,
                "description": "Send a message to another personal bot. A reply, if any, arrives later as a new message: don't wait for it.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "to": { "type": "string", "description": "The bot's name, or whom it belongs to." },
                        "text": { "type": "string" },
                    },
                    "required": ["to", "text"],
                },
            })
        } else {
            json!({
                "name": TELL,
                "description": "Tell or ask your own person something now, apart from your answer.",
                "inputSchema": {
                    "type": "object",
                    "properties": { "text": { "type": "string" } },
                    "required": ["text"],
                },
            })
        });
    }
}

/// The charter names them, so their schemas are given at once.
pub(crate) fn load_directly(
    state: &AppState,
    session_id: SessionId,
    tools: &mut ToolRegistry,
    on_demand: &mut OnDemandSettings,
) {
    let mut names = offered(state, session_id);
    // An API model reads about its skills and calls them straight away.
    names.extend(crate::personal::skills::tool::offered(state, session_id));
    if names.is_empty() {
        return;
    }
    for name in names {
        on_demand.pinned.insert(format!("{}{name}", crate::native_mcp::PREFIX));
    }
    tools.set_on_demand(on_demand.clone());
}

fn text_arg<'a>(args: &'a Map<String, Value>, key: &str) -> Result<&'a str, String> {
    args.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .ok_or_else(|| format!("`{key}` is required"))
}

pub(crate) async fn call(
    state: &AppState,
    name: &str,
    args: &Map<String, Value>,
    caller: Option<SessionId>,
) -> Result<Value, String> {
    let bot = own_bot(state, caller).ok_or("only a personal bot can use this, in its own chat")?;
    let text = text_arg(args, "text")?;
    if text.chars().count() > MAX_TEXT_CHARS {
        return Err(format!("`text` is longer than {MAX_TEXT_CHARS} characters"));
    }
    if name == TELL {
        return tell(state, &bot, args).await;
    }
    send(state, &bot, text_arg(args, "to")?, text)
}

async fn tell(state: &AppState, bot: &BotRecord, args: &Map<String, Value>) -> Result<Value, String> {
    // Someone using only the app reads the chat itself.
    if TelegramHandle::charter(state, &bot.id).is_none() {
        return Ok(json!({
            "status": "not_on_telegram",
            "note": "They only use the mahcode app. Write it to them as your answer in this chat now; they read it there.",
        }));
    }
    let mut only_text = Map::new();
    only_text.insert("text".into(), args.get("text").cloned().unwrap_or_default());
    crate::telegram::tool::call(state, &only_text, Some(bot.session_id)).await
}

/// The bot called `to`, or belonging to `to`.
fn find(state: &AppState, bot: &BotRecord, to: &str) -> Result<(BotRecord, String), String> {
    let others = others(state, &bot.id);
    // Models copy the line from their list: "Rex, belongs to Dad", "Rex (Dad)".
    let name = to.split([',', '(']).next().unwrap_or(to).trim();
    let same = |a: &str| [to, name].iter().any(|t| a.to_lowercase() == t.to_lowercase());
    let mut found: Vec<_> = others.iter().filter(|(b, _)| same(&b.name)).collect();
    if found.is_empty() {
        found = others.iter().filter(|(_, owner)| same(owner)).collect();
    }
    match found.as_slice() {
        [(found, owner)] => Ok((found.clone(), owner.clone())),
        _ => {
            let names: Vec<&str> = others.iter().map(|(b, _)| b.name.as_str()).collect();
            Err(format!("no single bot matches `{to}`. Bots: {}", names.join(", ")))
        }
    }
}

fn send(state: &AppState, bot: &BotRecord, to: &str, text: &str) -> Result<Value, String> {
    let internal = |e: crate::error::ServerError| e.to_string();
    let (other, _) = find(state, bot, to)?;
    let turn = state.db.turn_limit(&bot.session_id).map_err(internal)?;
    let hops = turn.map_or(0, |t| t.hops).saturating_add(1);
    if hops > MAX_HOPS {
        return Err(format!(
            "Not sent: {MAX_HOPS} messages went between bots with no person writing. Stop here; if something is still open, tell your person with `tell_person`."
        ));
    }
    // Weak models send again and again; each copy would start its own chain.
    let answering = state.db.answered_message(bot.session_id).map_err(internal)?;
    if let Some(answering) = &answering
        && state.db.already_sent(&bot.id, &other.id, answering).map_err(internal)?
    {
        return Err(format!(
            "Not sent: you already messaged {} in this turn. Finish your turn.",
            other.name
        ));
    }
    let since = chrono::Utc::now().timestamp() - PAIR_WINDOW_SECS;
    if state.db.bot_messages_between(&bot.id, &other.id, since).map_err(internal)? >= PAIR_LIMIT {
        return Err(format!(
            "Not sent: you and {} exchanged {PAIR_LIMIT} messages in 10 minutes. Stop; tell your person with `tell_person` if something is still open.",
            other.name
        ));
    }
    let own = crate::personal::policy_for(&state.db, bot.session_id).ok_or("not a personal bot")?;
    let message = BotMessage {
        id: MessageId::new(),
        from_bot: bot.id.clone(),
        to_bot: other.id.clone(),
        body: text.to_string(),
        notice: false,
    };
    state
        .db
        .limit_message(message.id, &TurnLimit { cap: own.permissions, hops })
        .and_then(|()| state.db.add_bot_message(&message))
        .and_then(|()| answering.map_or(Ok(()), |after| state.db.sent_after(message.id, &after)))
        .map_err(internal)?;
    Ok(json!({
        "status": "sent",
        "to": other.name,
        "note": "Don't wait. A reply, if any, arrives as a new message.",
    }))
}

/// A schedule made while answering another bot keeps that turn's limit.
pub(crate) fn limit_new_schedule(state: &AppState, caller: SessionId, created: &Value) {
    let Ok(Some(limit)) = state.db.turn_limit(&caller) else { return };
    let id = created.get("id").or_else(|| created.pointer("/automation/id"));
    let stored = id
        .and_then(Value::as_str)
        .map(|id| state.db.limit_automation(id, &limit));
    if !matches!(stored, Some(Ok(()))) {
        tracing::warn!(%caller, "could not limit a schedule made for another bot");
    }
}
