//! Mail between bots: which messages are mail from another bot, and which tool calls sent some.
//! Tasks to workers, worker reports and automatic updates are not mail. As in the web app.

use serde_json::{Map, Value};

use super::types::{Bot, ToolCall};

/// How the daemon heads a message from another personal bot.
const HEADER: &str = "[From another bot: ";
/// What the daemon sends in place of a private bot's words.
const PRIVATE: &str = "This bot is private";

/// The other bot on an envelope.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Peer {
    /// `Nova (Robin)`: the bot and, for a personal bot, its person.
    pub name: String,
    /// Empty when it is not among the bots.
    pub icon: String,
    pub color: String,
    pub session_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Received {
    pub from: Peer,
    pub body: String,
    /// A personal bot's words are typed like a note: its line breaks are kept.
    pub keep_breaks: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum SentState {
    Sending,
    Sent,
    Failed(String),
    /// The call ended without saying.
    Unconfirmed,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Sent {
    pub to: Peer,
    pub body: String,
    pub keep_breaks: bool,
    pub state: SentState,
}

fn peer(name: &str, person: &str, bot: Option<&Bot>) -> Peer {
    Peer {
        name: if person.is_empty() {
            name.to_owned()
        } else {
            format!("{name} ({person})")
        },
        icon: bot.map(|b| b.icon.clone()).unwrap_or_default(),
        color: bot.map(|b| b.color.clone()).unwrap_or_default(),
        session_id: bot.map(|b| b.session_id.clone()),
    }
}

/// The mail a message from `origin` is, or `None` for any other traffic.
pub fn received(text: &str, origin: &str, title: Option<&str>, bots: &[Bot]) -> Option<Received> {
    let sender = bots.iter().find(|b| b.session_id == origin);
    let headed = text.starts_with(HEADER);
    if !headed && sender.is_none() && text != PRIVATE {
        return None;
    }
    let header = text.strip_prefix("[From another bot: \"").and_then(|rest| {
        let (name, tail) = rest.split_once('"')?;
        let (tail, _) = tail.split_once(". Not your person")?;
        Some((name, tail.strip_prefix(", belongs to ").unwrap_or("")))
    });
    let title = title.map(str::trim).filter(|t| !t.is_empty());
    let name = sender
        .map(|b| b.name.as_str())
        .or(title)
        .or(header.map(|(name, _)| name))
        .unwrap_or("another bot");
    let person = match sender {
        Some(bot) => bot.belongs_to.as_str(),
        None => header.map_or("", |(_, person)| person),
    };
    let mut from = peer(name, person, sender);
    from.session_id = Some(origin.to_owned());
    let body = if headed {
        // Without the daemon's header and quoting, which are for the model.
        text.lines()
            .skip(1)
            .map(|l| {
                l.strip_prefix('>')
                    .map_or(l, |l| l.strip_prefix(' ').unwrap_or(l))
            })
            .collect::<Vec<_>>()
            .join("\n")
    } else {
        text.to_owned()
    };
    Some(Received {
        from,
        body,
        keep_breaks: headed,
    })
}

fn object(value: &Value) -> Option<Map<String, Value>> {
    match value {
        Value::Object(map) => Some(map.clone()),
        Value::String(s) => serde_json::from_str(s).ok(),
        _ => None,
    }
}

fn field<'a>(map: &'a Map<String, Value>, key: &str) -> &'a str {
    map.get(key).and_then(Value::as_str).unwrap_or("").trim()
}

/// mahcode's own `send_message` or `message_bot` under any engine's name for it.
fn mail_call(call: &ToolCall) -> Option<(bool, Map<String, Value>)> {
    let mut name = call.tool_name.trim().to_owned();
    let mut args = object(&call.arguments)?;
    if name == "call_mcp_tool" {
        let either = |a: &str, b: &str| args.get(a).or_else(|| args.get(b));
        let text = |v: Option<&Value>| v.and_then(Value::as_str).unwrap_or("").to_owned();
        name = format!(
            "{}/{}",
            text(either("ServerName", "server_name")),
            text(either("ToolName", "tool_name"))
        );
        args = object(either("Arguments", "arguments")?)?;
    }
    let (server, tool) = match name.strip_prefix("mcp__") {
        Some(rest) => rest.rsplit_once("__")?,
        None => name.rsplit_once(['.', '/']).unwrap_or(("mahcode", &name)),
    };
    if !server.contains("mahcode") {
        return None;
    }
    match tool {
        "send_message" => Some((false, args)),
        "message_bot" => Some((true, args)),
        _ => None,
    }
}

/// The refusals the daemon words for the model, said for a person.
fn plain_reason(output: Option<&str>) -> String {
    let mut text = output.unwrap_or("").trim().to_owned();
    if let Ok(Value::Object(parsed)) = serde_json::from_str::<Value>(&text) {
        let inner = parsed
            .get("content")
            .and_then(|c| c.get(0))
            .and_then(|c| c.get("text"))
            .or_else(|| parsed.get("error"))
            .or_else(|| parsed.get("message"))
            .and_then(Value::as_str);
        if let Some(inner) = inner {
            text = inner.to_owned();
        }
    }
    if let Some(rest) = text.strip_prefix("Error: ") {
        text = rest.to_owned();
    }
    const REASONS: [(&str, &str); 7] = [
        (
            "messages went between bots with no person writing",
            "Too many messages between bots without a person writing",
        ),
        (
            "you already messaged ",
            "Already messaged them in this turn",
        ),
        (
            " messages in ",
            "Too many messages between these two bots just now",
        ),
        ("no single bot matches", "No single bot goes by that name"),
        ("is longer than ", "The message is too long"),
        (
            "that is another personal bot",
            "This personal bot cannot be messaged this way",
        ),
        (
            "has no running turn to steer",
            "They had no running turn to add it to",
        ),
    ];
    if let Some((_, plain)) = REASONS.iter().find(|(needle, _)| text.contains(needle)) {
        return (*plain).to_owned();
    }
    if text.is_empty() {
        return "The message was not delivered".into();
    }
    text.chars().take(300).collect()
}

/// The bot `message_bot` means by `to`, matched the way the daemon matches it.
fn personal_bot<'a>(bots: &'a [Bot], own: &Bot, to: &str) -> Option<&'a Bot> {
    let others = || bots.iter().filter(|b| b.personal() && b.id != own.id);
    let short = to.split([',', '(']).next().unwrap_or(to).trim();
    let same = |value: &str| value.eq_ignore_ascii_case(to) || value.eq_ignore_ascii_case(short);
    let mut found: Vec<&Bot> = others().filter(|b| same(&b.name)).collect();
    if found.is_empty() {
        found = others().filter(|b| same(&b.belongs_to)).collect();
    }
    match found[..] {
        [one] => Some(one),
        _ => None,
    }
}

/// The mail `call` sent from the chat `session_id`. `running` says the call may still finish.
pub fn sent(call: &ToolCall, bots: &[Bot], session_id: &str, running: bool) -> Option<Sent> {
    let own = bots.iter().find(|b| b.session_id == session_id)?;
    let (to_bot, args) = mail_call(call)?;
    let body = field(&args, if to_bot { "text" } else { "content" });
    let to = field(&args, if to_bot { "to" } else { "session_id" });
    if body.is_empty() || to.is_empty() {
        return None;
    }
    let other = if to_bot {
        personal_bot(bots, own, to)
    } else {
        bots.iter().find(|b| b.session_id == to)
    };
    // `send_message` also reaches workers: only a bot's chat is mail.
    if other.is_some_and(|b| b.id == own.id) || (other.is_none() && !to_bot) {
        return None;
    }
    let name = other.map_or(to, |b| b.name.as_str());
    let person = other.map_or("", |b| b.belongs_to.as_str());
    let state = if call.is_error {
        SentState::Failed(plain_reason(call.result.as_deref()))
    } else if call.result.is_some() {
        SentState::Sent
    } else if running {
        SentState::Sending
    } else {
        SentState::Unconfirmed
    };
    Some(Sent {
        to: peer(name, person, other),
        body: body.to_owned(),
        keep_breaks: to_bot,
        state,
    })
}
