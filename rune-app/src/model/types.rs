//! The daemon's JSON, reduced to what the app shows. Unknown fields are ignored and optional
//! ones default, so an older or newer daemon still parses.

use serde::{Deserialize, Deserializer};
use serde_json::Value;

/// `null` reads as the default, as a missing field does.
fn nullable<'de, D, T>(de: D) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: Default + Deserialize<'de>,
{
    Ok(Option::<T>::deserialize(de)?.unwrap_or_default())
}

/// One entry of `GET /api/bots`.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct Bot {
    pub id: String,
    pub session_id: String,
    #[serde(deserialize_with = "nullable")]
    pub name: String,
    #[serde(deserialize_with = "nullable")]
    pub description: String,
    /// `avatar:216`, `3d:miku`, `icon:<slug>` …
    #[serde(deserialize_with = "nullable")]
    pub icon: String,
    #[serde(deserialize_with = "nullable")]
    pub color: String,
    /// `idle`, `running`, `faulted` …
    #[serde(deserialize_with = "nullable")]
    pub status: String,
    #[serde(deserialize_with = "nullable")]
    pub unread: bool,
    /// Set while the bot waits for the person.
    pub attention: Option<Value>,
    #[serde(deserialize_with = "nullable")]
    pub compacting: bool,
    /// The chat is hidden from the apps.
    #[serde(deserialize_with = "nullable")]
    pub private: bool,
    /// `personal` for a bot that belongs to someone.
    #[serde(deserialize_with = "nullable")]
    pub kind: String,
    #[serde(deserialize_with = "nullable")]
    pub belongs_to: String,
    /// `provider/model#effort`; `None` follows the default.
    pub selected_model: Option<String>,
    /// Milliseconds since the epoch: the daemon's own order of the list.
    #[serde(deserialize_with = "nullable")]
    pub created_at: i64,
    /// The chat is being summarized for a model switch.
    #[serde(deserialize_with = "nullable")]
    pub summarizing: bool,
    /// The chat is being handed off; set from the app's own record of hand offs.
    #[serde(skip)]
    pub handing_off: bool,
    /// Snapshot of an active compaction/migration from `GET /api/bots`.
    pub summary_progress: Option<super::compaction::SummaryProgressSnapshot>,
    #[serde(flatten)]
    pub details: super::overview::types::BotDetails,
}

impl Bot {
    pub fn running(&self) -> bool {
        self.status == "running"
    }

    pub fn personal(&self) -> bool {
        self.kind == "personal"
    }
}

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    User,
    Assistant,
    System,
    /// Tool result rows some engines store; the calls already carry their results.
    #[default]
    #[serde(other)]
    Tool,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct ToolCall {
    pub id: String,
    #[serde(deserialize_with = "nullable")]
    pub tool_name: String,
    pub arguments: Value,
    pub result: Option<String>,
    #[serde(deserialize_with = "nullable")]
    pub is_error: bool,
    pub duration_ms: Option<u64>,
    /// The session a subagent call ran in, once the daemon linked it.
    pub child_session_id: Option<String>,
    /// Persisted status of the linked child session, when the daemon knows it.
    pub child_status: Option<String>,
}

/// Tokens of a model turn, as stored with a message and sent with `step_progress`.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct TokenUsage {
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub reasoning_tokens: u64,
    pub cache_read_tokens: u64,
    pub cache_write_tokens: u64,
    /// Prompt size of the latest model call, when the turn made several.
    pub context_tokens: Option<u64>,
    /// The window the engine reported, which wins over the catalog.
    pub context_window: Option<u64>,
}

/// One entry of `GET /api/sessions/{id}/messages`.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct Message {
    pub id: String,
    pub role: Role,
    #[serde(deserialize_with = "nullable")]
    pub content: String,
    pub thinking: Option<String>,
    /// RFC 3339.
    #[serde(deserialize_with = "nullable")]
    pub created_at: String,
    #[serde(deserialize_with = "nullable")]
    pub tool_calls: Vec<ToolCall>,
    pub origin_session_id: Option<String>,
    pub origin_title: Option<String>,
    /// `telegram`, `mailbox` or `automation`; absent for mahcode's own clients.
    pub via: Option<String>,
    pub token_usage: Option<TokenUsage>,
}

/// One page of a chat, oldest first.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Page {
    pub messages: Vec<Message>,
    /// `x-has-more`: older messages exist.
    pub has_more: bool,
}

/// One folder a personal bot asked for, from `GET /api/bots/{id}/access`.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct AccessRequest {
    pub path: String,
    /// Read and change was asked for.
    pub write: bool,
    /// The bot's own words; empty while its chat is private.
    #[serde(deserialize_with = "nullable")]
    pub reason: String,
    /// `pending`, `allowed`, `read_only`, `denied`, `expired` or `cancelled`.
    pub status: String,
    /// The chat message that told the bot the answer.
    pub notice_id: Option<String>,
}

/// One entry of `GET /api/models`.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct Model {
    pub id: String,
    #[serde(deserialize_with = "nullable")]
    pub name: String,
    #[serde(deserialize_with = "nullable")]
    pub provider: String,
    #[serde(rename = "contextWindowTokens")]
    pub context_window: Option<u64>,
    #[serde(deserialize_with = "nullable")]
    pub reasoning: bool,
    #[serde(rename = "reasoningEfforts", deserialize_with = "nullable")]
    pub reasoning_efforts: Vec<String>,
    /// An older or pinned version, folded under "Older versions".
    #[serde(deserialize_with = "nullable")]
    pub secondary: bool,
    #[serde(rename = "isActive", deserialize_with = "nullable")]
    pub is_default: bool,
}

/// One permission switch of a personal bot, as `GET /api/bot-permissions` describes it for a
/// model.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct PermissionInfo {
    pub key: String,
    pub label: String,
    pub help: String,
    pub default: bool,
    /// The switch this one needs.
    pub requires: Option<String>,
    /// Set when the model's engine cannot enforce the switch.
    pub note: Option<String>,
    /// What applies while the bot is locked to its folder.
    pub locked_note: Option<String>,
    /// Has no effect while the bot is locked.
    pub needs_unlock: bool,
}

/// What a model switch would do, from `GET /api/sessions/{id}/migration-preview`.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct SwitchPreview {
    /// The person has to choose before the message is sent.
    pub required: bool,
    pub model_label: String,
    /// Messages the new model would receive with nothing left out.
    pub messages: u64,
    /// How many of them "continue as is" hands over, and how many it leaves out.
    pub carried: u64,
    pub omitted: u64,
    /// A model can write the summary.
    pub summary_available: bool,
}

/// One external tool of `GET /api/models/engines`: `ready`, `signed_out` or `not_found`.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct Engine {
    pub id: String,
    pub status: String,
}
