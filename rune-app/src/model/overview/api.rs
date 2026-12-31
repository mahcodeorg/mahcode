//! What the overview reads and the actions it offers, over HTTP or from saved responses.
//!
//! Every read is a `GET` the web overview makes too. Actions are only ever run for a person's
//! click.
//!
//! A fixtures folder may hold `sessions.json`, `models.json`, `utility.json`, `telegram.json`,
//! `automations_<bot>.json`, `context_<bot>.json`, `mailbox_<bot>.json`, `blocked_<bot>.json`,
//! `mcp_<session>.json` and `quota_<provider>.json`. A missing one reads as empty; a
//! `<name>.error` beside it holds the message of a failed read.

use std::path::Path;
use std::time::Duration;

use serde::de::DeserializeOwned;
use serde_json::Value;

use super::quota::Provider;
use super::types::{
    Automation, Blocked, BotContext, MailboxInfo, McpServer, Model, Quota, Session, Telegram,
    UtilityModels,
};
use crate::model::api::Client;
use crate::model::source::Source;

/// How a read of MCP statuses may look at the servers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum McpMode {
    /// What the daemon remembers; starts nothing.
    Cached,
    /// Discovers only when the daemon has nothing recent, as the web asks on opening.
    Auto,
    /// Connects to every server now ("Check now" and the refresh button).
    Refresh,
}

/// One thing to read.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Want {
    Sessions,
    Models,
    Utility,
    Telegram,
    Schedules(String),
    Context(String),
    Mailbox(String),
    Blocked(String),
    Mcp {
        session: String,
        mode: McpMode,
    },
    Quota {
        provider: Provider,
        /// Set for OpenCode Go only, whose limits are per model.
        model: String,
        force: bool,
    },
}

impl Want {
    /// Where the answer is kept: the same however it was asked for.
    pub fn key(&self) -> Want {
        match self {
            Want::Mcp { session, .. } => Want::Mcp {
                session: session.clone(),
                mode: McpMode::Cached,
            },
            Want::Quota {
                provider, model, ..
            } => Want::Quota {
                provider: *provider,
                model: model.clone(),
                force: false,
            },
            other => other.clone(),
        }
    }

    pub fn path(&self) -> String {
        let id = |s: &str| encode(s);
        match self {
            Want::Sessions => "/api/sessions".to_owned(),
            Want::Models => "/api/models".to_owned(),
            Want::Utility => "/api/utility-models".to_owned(),
            Want::Telegram => "/api/v1/telegram/personal/status".to_owned(),
            Want::Schedules(bot) => format!("/api/automations?target_bot_id={}", id(bot)),
            Want::Context(bot) => format!("/api/bots/{}/context", id(bot)),
            Want::Mailbox(bot) => format!("/api/bots/{}/mailbox", id(bot)),
            Want::Blocked(bot) => format!("/api/bots/{}/blocked", id(bot)),
            Want::Mcp { session, mode } => {
                let query = match mode {
                    McpMode::Cached => "",
                    McpMode::Auto => "?auto=1",
                    McpMode::Refresh => "?refresh=1",
                };
                format!("/api/sessions/{}/mcp{query}", id(session))
            }
            Want::Quota {
                provider,
                model,
                force,
            } => match provider {
                Provider::Go => format!("/api/opencode/quota?model={}", encode(model)),
                Provider::Claude if *force => "/api/claude/quota?force=1".to_owned(),
                other => format!("/api/{}/quota", other.key()),
            },
        }
    }

    fn file(&self) -> String {
        match self {
            Want::Sessions => "sessions".to_owned(),
            Want::Models => "models".to_owned(),
            Want::Utility => "utility".to_owned(),
            Want::Telegram => "telegram".to_owned(),
            Want::Schedules(bot) => format!("automations_{bot}"),
            Want::Context(bot) => format!("context_{bot}"),
            Want::Mailbox(bot) => format!("mailbox_{bot}"),
            Want::Blocked(bot) => format!("blocked_{bot}"),
            Want::Mcp { session, .. } => format!("mcp_{session}"),
            Want::Quota { provider, .. } => format!("quota_{}", provider.key()),
        }
    }
}

/// Percent-encodes a path or query value.
fn encode(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
            out.push(char::from(byte));
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// An answer to a [`Want`].
#[derive(Clone, Debug, PartialEq)]
pub enum Data {
    Sessions(Vec<Session>),
    Models(Vec<Model>),
    Utility(UtilityModels),
    Telegram(Telegram),
    Schedules(Vec<Automation>),
    Context(BotContext),
    Mailbox(MailboxInfo),
    Blocked(Vec<Blocked>),
    Mcp(Vec<McpServer>),
    Quota(Quota),
}

fn json<T: DeserializeOwned>(body: &str) -> Result<T, String> {
    serde_json::from_str(body).map_err(|e| format!("unexpected response: {e}"))
}

pub fn parse(want: &Want, body: &str) -> Result<Data, String> {
    Ok(match want {
        Want::Sessions => Data::Sessions(super::super::overview::types::listed(json(body)?)),
        Want::Models => Data::Models(json(body)?),
        Want::Utility => Data::Utility(json(body)?),
        Want::Telegram => Data::Telegram(json(body)?),
        Want::Schedules(bot) => {
            #[derive(serde::Deserialize)]
            struct List {
                #[serde(default)]
                automations: Vec<Automation>,
            }
            let mut list = json::<List>(body)?.automations;
            // An older daemon ignores the filter.
            list.retain(|a| a.target_bot_id.as_deref() == Some(bot));
            Data::Schedules(list)
        }
        Want::Context(_) => Data::Context(json(body)?),
        Want::Mailbox(_) => Data::Mailbox(json(body)?),
        Want::Blocked(_) => Data::Blocked(json(body)?),
        Want::Mcp { .. } => Data::Mcp(json(body)?),
        Want::Quota { .. } => Data::Quota(json(body)?),
    })
}

fn empty(want: &Want) -> Result<Data, String> {
    let body = match want {
        Want::Sessions | Want::Models | Want::Blocked(_) | Want::Mcp { .. } => "[]",
        _ => "{}",
    };
    parse(want, body)
}

pub fn fetch(source: &Source, want: &Want) -> Result<Data, String> {
    match source {
        Source::Daemon(client) => parse(want, &client.get(&want.path())?.0),
        Source::Fixtures(dir) => saved(dir, want),
    }
}

fn saved(dir: &Path, want: &Want) -> Result<Data, String> {
    let name = want.file();
    if let Ok(message) = std::fs::read_to_string(dir.join(format!("{name}.error"))) {
        return Err(message.trim().to_owned());
    }
    match std::fs::read_to_string(dir.join(format!("{name}.json"))) {
        Ok(body) => parse(want, &body),
        Err(_) => empty(want),
    }
}

/// Something a click does.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Act {
    Stop(String),
    Delete(String),
    Compact(String),
    CheckMailbox(String),
}

/// What an action that worked has to say.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Outcome {
    pub message: String,
    /// The mailbox as a check left it.
    pub mailbox: Option<MailboxInfo>,
}

/// Why an action did not happen.
#[derive(Clone, Debug, PartialEq)]
pub struct Refusal {
    /// The HTTP status; 0 when the daemon was not reached.
    pub status: u16,
    pub message: String,
}

impl Refusal {
    fn unreached(message: String) -> Refusal {
        Refusal { status: 0, message }
    }
}

impl Act {
    pub fn request(&self) -> (&'static str, String) {
        match self {
            Act::Stop(id) => ("POST", format!("/api/sessions/{}/cancel", encode(id))),
            // The web's route; it also removes the session's worktree.
            Act::Delete(id) => ("DELETE", format!("/api/sessions/{}", encode(id))),
            Act::Compact(bot) => ("POST", format!("/api/bots/{}/compact", encode(bot))),
            Act::CheckMailbox(bot) => ("POST", format!("/api/bots/{}/mailbox/check", encode(bot))),
        }
    }
}

pub fn run(source: &Source, act: &Act) -> Result<Outcome, Refusal> {
    let Source::Daemon(client) = source else {
        return Err(Refusal::unreached(
            "Saved responses are read only".to_owned(),
        ));
    };
    if let Act::Delete(id) = act {
        refuse_running(client, id)?;
    }
    let (method, path) = act.request();
    let (status, body) = send(client, method, &path).map_err(Refusal::unreached)?;
    // Already gone is what a delete wanted.
    if status == 404 && matches!(act, Act::Delete(_)) {
        return Ok(Outcome::default());
    }
    let value: Value = serde_json::from_str(&body).unwrap_or_default();
    if !(200..300).contains(&status) {
        let said = ["message", "error"]
            .iter()
            .find_map(|k| value.get(*k).and_then(Value::as_str))
            .map(str::to_owned);
        let message = said.unwrap_or_else(|| format!("The daemon answered {status}"));
        return Err(Refusal { status, message });
    }
    let number = |key: &str| value.get(key).and_then(Value::as_u64).unwrap_or(0);
    Ok(match act {
        Act::Compact(_) => Outcome {
            message: if value.get("noop").and_then(Value::as_bool) == Some(true) {
                "Nothing to compact yet. Recent messages are kept as they are.".to_owned()
            } else {
                format!(
                    "Compacted {} msgs (kept {}).",
                    number("compacted_messages"),
                    number("kept_tail_messages")
                )
            },
            mailbox: None,
        },
        Act::CheckMailbox(_) => Outcome {
            message: value
                .get("summary")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned(),
            mailbox: value
                .get("info")
                .and_then(|v| serde_json::from_value(v.clone()).ok()),
        },
        Act::Stop(_) | Act::Delete(_) => Outcome::default(),
    })
}

/// What a delete of a running session is told.
pub const STILL_RUNNING: &str = "The session is still running. Stop it first, then delete it.";

/// The delete route stops whatever is running, so look once more right before it: the list on
/// screen may be a few seconds old.
fn refuse_running(client: &Client, id: &str) -> Result<(), Refusal> {
    let body = client
        .get(&Want::Sessions.path())
        .map_err(Refusal::unreached)?
        .0;
    let sessions: Vec<Session> = json(&body).map_err(Refusal::unreached)?;
    if sessions.iter().any(|s| s.id == id && s.running()) {
        return Err(Refusal {
            status: 409,
            message: STILL_RUNNING.to_owned(),
        });
    }
    Ok(())
}

/// The status and body of one action request. Compacting waits for a model, so it gets longer.
fn send(client: &Client, method: &str, path: &str) -> Result<(u16, String), String> {
    let url = format!("{}{path}", client.base);
    let response = match method {
        "DELETE" => client
            .agent
            .delete(&url)
            .config()
            .http_status_as_error(false)
            .timeout_global(Some(Duration::from_secs(120)))
            .build()
            .call(),
        _ => client
            .agent
            .post(&url)
            .config()
            .http_status_as_error(false)
            .timeout_global(Some(Duration::from_secs(600)))
            .build()
            .send_empty(),
    };
    let mut response = response.map_err(|e| e.to_string())?;
    let status = response.status().as_u16();
    let body = response.body_mut().read_to_string().unwrap_or_default();
    Ok((status, body))
}
