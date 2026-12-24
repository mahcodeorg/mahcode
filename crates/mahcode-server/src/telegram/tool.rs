//! The `send_telegram` MCP tool: a bot messages its own person.

use std::collections::{HashMap, VecDeque};
use std::str::FromStr;
use std::time::{Duration, Instant};

use mahcode_core::SessionId;
use mahcode_core::tool::ToolRegistry;
use mahcode_core::tool_deferral::OnDemandSettings;
use serde_json::{Map, Value, json};

use super::{TelegramHandle, files_out};
use crate::db_bots::BotRecord;
use crate::personal::BotKind;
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
    fn allow(&mut self, bot_id: &str, now: Instant, count: usize) -> bool {
        let sent = self.0.entry(bot_id.to_string()).or_default();
        sent.retain(|at| now.duration_since(*at) < Duration::from_secs(3600));
        let last_minute = sent
            .iter()
            .filter(|at| now.duration_since(**at) < Duration::from_secs(60))
            .count();
        if sent.len() + count > PER_HOUR || last_minute + count > PER_MINUTE {
            return false;
        }
        sent.extend(std::iter::repeat_n(now, count));
        true
    }
}

/// The tool's name in native (API provider) sessions.
pub(crate) fn native_name() -> String {
    format!("{}{NAME}", crate::native_mcp::PREFIX)
}

/// Whether `caller` is shown the tool: a bot with Telegram switched on or a
/// paired personal bot, or a caller that cannot be identified (it has to name
/// its bot in the call).
pub(crate) fn listed_for(state: &AppState, caller: Option<SessionId>) -> bool {
    caller.is_none_or(|id| {
        state
            .db
            .get_bot_by_session_id(&id)
            .ok()
            .flatten()
            .is_some_and(|bot| usable(state, &bot))
    })
}

fn usable(state: &AppState, bot: &BotRecord) -> bool {
    match bot.kind {
        BotKind::Project => state.db.bot_telegram(&bot.id).is_ok_and(|s| s.enabled),
        BotKind::Personal => TelegramHandle::for_bot(state, bot)
            .is_some_and(|handle| handle.serves(&state.db, bot)),
    }
}

/// Such a bot gets the schema directly, since its charter names the tool.
pub(crate) fn load_directly(
    state: &AppState,
    session_id: SessionId,
    tools: &mut ToolRegistry,
    on_demand: &mut OnDemandSettings,
) {
    if listed_for(state, Some(session_id)) {
        on_demand.pinned.insert(native_name());
        tools.set_on_demand(on_demand.clone());
    }
}

pub(crate) fn tools_catalog() -> Vec<Value> {
    vec![json!({
        "name": NAME,
        "description": "Send a Telegram message and/or files to the user. Only Project Bots with Telegram switched on can use it; the message is headed with your name automatically. Markdown is formatted. The user can reply to it.",
        "inputSchema": {
            "type": "object",
            "properties": {
                "text": { "type": "string", "description": "Message text (Markdown). Required without files." },
                "files": {
                    "type": "array",
                    "items": { "type": "string" },
                    "description": "Paths of files to send (images as photos), inside your project or workspaces. At most 10, 50 MB each. Secrets are refused.",
                },
                "bot_id": { "type": "string", "description": "Your bot id; only needed when your session cannot be identified." },
                "session_id": { "type": "string", "description": "Your mahcode session id; alternative to bot_id." },
            },
            "required": [],
        },
    })]
}

/// Reword the catalog for a personal bot, which has a folder, not a project.
/// The wording above is what Project Bots have always read; keep it unchanged.
pub(crate) fn adapt_for_personal(tools: &mut [Value]) {
    let Some(tool) = tools.iter_mut().find(|tool| tool["name"] == NAME) else {
        return;
    };
    tool["description"] = "Send a Telegram message and/or files to the person you are paired with. Markdown is formatted. They can reply to it.".into();
    tool["inputSchema"]["properties"]["files"]["description"] =
        "Paths of files to send (images as photos), inside your own folder. At most 10, 50 MB each. Secrets are refused.".into();
}

fn text_arg<'a>(args: &'a Map<String, Value>, key: &str) -> Option<&'a str> {
    args.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|v| !v.is_empty())
}

fn file_args(args: &Map<String, Value>) -> Result<Vec<String>, String> {
    let wrong = || "`files` must be a list of paths".to_string();
    let list = match args.get("files") {
        None | Some(Value::Null) => return Ok(Vec::new()),
        Some(Value::Array(list)) => list,
        Some(_) => return Err(wrong()),
    };
    if list.len() > files_out::MAX_FILES {
        return Err(format!("at most {} files per call", files_out::MAX_FILES));
    }
    list.iter()
        .map(|v| v.as_str().filter(|p| !p.is_empty()).map(str::to_string))
        .collect::<Option<_>>()
        .ok_or_else(wrong)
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
    let text = text_arg(args, "text");
    let paths = file_args(args)?;
    if text.is_none() && paths.is_empty() {
        return Err("`text` or `files` is required".into());
    }
    let text = text.unwrap_or_default();
    if text.chars().count() > MAX_TEXT_CHARS {
        return Err(format!("`text` is longer than {MAX_TEXT_CHARS} characters"));
    }
    let bot = sending_bot(state, args, caller)?;
    let handle = TelegramHandle::for_bot(state, &bot).ok_or("Telegram is not available")?;
    if !usable(state, &bot) {
        return Err(match bot.kind {
            BotKind::Project => "Telegram is switched off for this bot; the user can switch it on in the bot's settings",
            BotKind::Personal => "nobody is paired with you on Telegram; the owner can invite someone in your settings",
        }
        .into());
    }
    let messages = usize::from(!text.is_empty()) + paths.len();
    let files = files_out::load(state, &handle, &bot, &paths).await?;
    // Personal bots have no permission prompts: their switches decided.
    if !files.is_empty() && bot.kind == BotKind::Project {
        files_out::approve(state, &bot, &files).await?;
    }
    if !handle.allow_send(&bot.id, messages) {
        return Err(format!(
            "rate limit: at most {PER_MINUTE} Telegram messages a minute and {PER_HOUR} an hour. Put it in one message later."
        ));
    }
    if !text.is_empty() {
        handle
            .send_as_bot(&bot, None, text)
            .await
            .map_err(|e| e.to_string())?;
    }
    if !files.is_empty() {
        handle
            .send_files(&bot, &files)
            .await
            .map_err(|e| e.to_string())?;
    }
    let mut result = json!({ "status": "sent" });
    if !files.is_empty() {
        result["files"] = files.len().into();
    }
    // Models tend to report the sending, which the person would get as well.
    if bot.kind == BotKind::Personal && handle.answer_due(&state.db, &bot) {
        result["note"] = "Your final answer of this turn is delivered to them too. Don't repeat this or report that you sent it; answer with what is left to say.".into();
    }
    Ok(result)
}

impl TelegramHandle {
    /// Whether the bot's running turn will be answered here.
    fn answer_due(&self, db: &crate::db::Database, bot: &BotRecord) -> bool {
        self.awaiting(db).contains_key(&bot.session_id.0)
    }

    fn allow_send(&self, bot_id: &str, count: usize) -> bool {
        self.lock().limit.allow(bot_id, Instant::now(), count)
    }
}
