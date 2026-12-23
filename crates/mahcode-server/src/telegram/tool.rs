//! The `send_telegram` MCP tool: a Project Bot messages its linked owner.

use std::collections::{HashMap, VecDeque};
use std::str::FromStr;
use std::time::{Duration, Instant};

use mahcode_core::SessionId;
use serde_json::{Map, Value, json};

use super::TelegramHandle;
use crate::db_bots::BotRecord;
use crate::routes::AppState;

pub(crate) const NAME: &str = "send_telegram";
const MAX_TEXT_CHARS: usize = 20_000;
/// Messages per bot.
const PER_MINUTE: usize = 10;
const PER_HOUR: usize = 60;
const WORKERS: &str = "only a Project Bot can send Telegram messages; report to your bot instead";

/// Send times per bot id.
#[derive(Default)]
pub(crate) struct SendLimit(HashMap<String, VecDeque<Instant>>);

impl SendLimit {
    fn allow(&mut self, bot_id: &str, now: Instant) -> bool {
        let sent = self.0.entry(bot_id.to_string()).or_default();
        sent.retain(|at| now.duration_since(*at) < Duration::from_secs(3600));
        let last_minute = sent
            .iter()
            .filter(|at| now.duration_since(**at) < Duration::from_secs(60))
            .count();
        if sent.len() >= PER_HOUR || last_minute >= PER_MINUTE {
            return false;
        }
        sent.push_back(now);
        true
    }
}

pub(crate) fn tools_catalog() -> Vec<Value> {
    vec![json!({
        "name": NAME,
        "description": "Send a Telegram message to the user. Only Project Bots with Telegram switched on can use it; the message is headed with your name automatically. Markdown is formatted. The user can reply to it.",
        "inputSchema": {
            "type": "object",
            "properties": {
                "text": { "type": "string", "description": "Message text (Markdown)." },
                "bot_id": { "type": "string", "description": "Your bot id; only needed when your session cannot be identified." },
                "session_id": { "type": "string", "description": "Your mahcode session id; alternative to bot_id." },
            },
            "required": ["text"],
        },
    })]
}

fn text_arg<'a>(args: &'a Map<String, Value>, key: &str) -> Option<&'a str> {
    args.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|v| !v.is_empty())
}

/// The sending bot. A known caller is only ever itself.
fn sending_bot(
    state: &AppState,
    args: &Map<String, Value>,
    caller: Option<SessionId>,
) -> Result<BotRecord, String> {
    let internal = |e: crate::error::ServerError| e.to_string();
    let by_session = match text_arg(args, "session_id") {
        Some(raw) => Some(SessionId::from_str(raw).map_err(|_| "invalid session_id".to_string())?),
        None => None,
    };
    let bot_id = text_arg(args, "bot_id");
    if let Some(caller) = caller {
        let own = state
            .db
            .get_bot_by_session_id(&caller)
            .map_err(internal)?
            .ok_or_else(|| WORKERS.to_string())?;
        if bot_id.is_some_and(|id| id != own.id) || by_session.is_some_and(|s| s != caller) {
            return Err("you can only send as yourself".into());
        }
        return Ok(own);
    }
    let found = match (bot_id, by_session) {
        (Some(id), _) => state.db.get_bot(id).map_err(internal)?,
        (None, Some(session)) => state.db.get_bot_by_session_id(&session).map_err(internal)?,
        (None, None) => return Err("pass bot_id or session_id".into()),
    };
    found.ok_or_else(|| "no such Project Bot".to_string())
}

pub(crate) async fn call(
    state: &AppState,
    args: &Map<String, Value>,
    caller: Option<SessionId>,
) -> Result<Value, String> {
    let text = text_arg(args, "text").ok_or("`text` is required")?;
    if text.chars().count() > MAX_TEXT_CHARS {
        return Err(format!("`text` is longer than {MAX_TEXT_CHARS} characters"));
    }
    let bot = sending_bot(state, args, caller)?;
    let handle = TelegramHandle::for_state(state).ok_or("Telegram is not available")?;
    let on = state.db.bot_telegram(&bot.id).is_ok_and(|s| s.enabled);
    if !on {
        return Err("Telegram is switched off for this bot; the user can switch it on in the bot's settings".into());
    }
    if !handle.allow_send(&bot.id) {
        return Err(format!(
            "rate limit: at most {PER_MINUTE} Telegram messages a minute and {PER_HOUR} an hour. Put it in one message later."
        ));
    }
    handle
        .send_as_bot(&bot, None, text)
        .await
        .map_err(|e| e.to_string())?;
    Ok(json!({ "status": "sent" }))
}

impl TelegramHandle {
    fn allow_send(&self, bot_id: &str) -> bool {
        self.lock().limit.allow(bot_id, Instant::now())
    }
}
