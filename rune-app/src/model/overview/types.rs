//! The daemon's JSON behind the bot overview. Unknown fields are ignored and missing or `null`
//! ones default, so an older or newer daemon still parses.

use std::collections::BTreeMap;

use serde::{Deserialize, Deserializer};
use serde_json::Value;

fn nullable<'de, D, T>(de: D) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: Default + Deserialize<'de>,
{
    Ok(Option::<T>::deserialize(de)?.unwrap_or_default())
}

/// The fields of `GET /api/bots` only the overview shows.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct BotDetails {
    #[serde(deserialize_with = "nullable")]
    pub project_id: String,
    pub context_tokens: Option<u64>,
    pub auto_compact_tokens: Option<u64>,
    #[serde(deserialize_with = "nullable")]
    pub auto_compact_on_idle: bool,
    #[serde(deserialize_with = "nullable")]
    pub context_enabled: bool,
    pub quota_resume_enabled: Option<bool>,
    pub compactor_model: Option<String>,
    #[serde(deserialize_with = "nullable")]
    pub keep_recent_turns: u32,
    /// `general` or `private`.
    pub utility: Option<String>,
    pub folder: Option<String>,
    #[serde(deserialize_with = "nullable")]
    pub folder_created: bool,
    #[serde(deserialize_with = "nullable")]
    pub private_notice_pending: bool,
    #[serde(deserialize_with = "nullable")]
    pub instructions: String,
    #[serde(deserialize_with = "nullable")]
    pub permissions: BTreeMap<String, bool>,
    #[serde(deserialize_with = "nullable")]
    pub access_waiting: u32,
    pub quota_blocked: Option<Value>,
    pub telegram_enabled: Option<bool>,
    pub telegram_important: Option<bool>,
    #[serde(deserialize_with = "nullable")]
    pub telegram_emoji: String,
    #[serde(deserialize_with = "nullable")]
    pub telegram_default_emoji: String,
    #[serde(deserialize_with = "nullable")]
    pub compacted_since_read: bool,
    #[serde(deserialize_with = "nullable")]
    pub managed_session_count: u32,
    #[serde(deserialize_with = "nullable")]
    pub schedule_count: u32,
    pub updated_at: Option<i64>,
    pub created_at: Option<i64>,
}

/// One entry of `GET /api/sessions`.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct Session {
    pub id: String,
    pub owner_session_id: Option<String>,
    pub title: Option<String>,
    #[serde(deserialize_with = "nullable")]
    pub agent: String,
    /// `running`, `idle`, `faulted`, `completed`.
    #[serde(deserialize_with = "nullable")]
    pub status: String,
    pub selected_model: Option<String>,
    #[serde(deserialize_with = "nullable")]
    pub created_at: String,
    #[serde(deserialize_with = "nullable")]
    pub updated_at: String,
    pub archived_at: Option<String>,
    /// `permission` or `question` while it waits for the person.
    pub attention: Option<Value>,
    #[serde(deserialize_with = "nullable")]
    pub private: bool,
    pub working_dir: Option<String>,
    #[serde(deserialize_with = "nullable")]
    pub project_id: String,
    pub parent_session_id: Option<String>,
    pub workspace_id: Option<String>,
    /// Unset for an owned session means hidden, as on the web.
    pub hidden: Option<bool>,
    pub pinned_at: Option<String>,
    pub last_message_at: Option<String>,
    pub status_changed_at: Option<String>,
    pub last_read_at: Option<String>,
    #[serde(deserialize_with = "nullable")]
    pub unread: bool,
    pub marked_unread: Option<bool>,
    #[serde(deserialize_with = "nullable")]
    pub message_count: u64,
    pub context_tokens: Option<u64>,
    pub context_window: Option<u64>,
    #[serde(deserialize_with = "nullable")]
    pub compacting: bool,
    #[serde(deserialize_with = "nullable")]
    pub summarizing: bool,
    /// The session is being handed off; set from the app's own record of hand offs.
    #[serde(skip)]
    pub handing_off: bool,
    /// What a listed session is busy with, from `GET /api/sessions`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub activity: Option<String>,
    pub quota_blocked: Option<Value>,
    pub automation_id: Option<String>,
    pub last_outcome: Option<String>,
}

/// A freshly read list, with the rows the daemon reports as busy marked as such, so they stay
/// marked after a reload (`sessionListEvents.ts`).
pub fn listed(mut sessions: Vec<Session>) -> Vec<Session> {
    for session in &mut sessions {
        match session.activity.as_deref() {
            Some("summarizing" | "migrating") => session.summarizing = true,
            Some("compacting") => session.compacting = true,
            _ => {}
        }
    }
    sessions
}

impl Session {
    pub fn running(&self) -> bool {
        self.status == "running"
    }

    /// The web's label: the title, else the agent.
    pub fn label(&self) -> String {
        let title = self.title.as_deref().unwrap_or("").trim();
        match (title.is_empty(), self.agent.is_empty()) {
            (false, _) => title.to_owned(),
            (true, false) => self.agent.clone(),
            (true, true) => "Untitled session".to_owned(),
        }
    }

    pub fn attention(&self) -> Option<&str> {
        match &self.attention {
            Some(Value::String(kind)) => Some(kind),
            Some(Value::Object(map)) => map.get("kind").and_then(Value::as_str),
            _ => None,
        }
    }

    /// The last folder of its own working directory, when it has one.
    pub fn workspace(&self) -> Option<&str> {
        let dir = self.working_dir.as_deref()?;
        dir.trim_end_matches(['/', '\\'])
            .rsplit(['/', '\\'])
            .next()
            .filter(|s| !s.is_empty())
    }
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct Schedule {
    /// `cron`, `interval` or `once`.
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(deserialize_with = "nullable")]
    pub expr: String,
    #[serde(deserialize_with = "nullable")]
    pub timezone: String,
    #[serde(deserialize_with = "nullable")]
    pub every_seconds: u64,
    pub start_at: Option<String>,
    pub at: Option<String>,
    /// Bounds of a repeating schedule; `active_until` is not included.
    pub active_from: Option<String>,
    pub active_until: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct Run {
    pub id: String,
    pub automation_id: String,
    pub session_id: Option<String>,
    #[serde(deserialize_with = "nullable")]
    pub trigger: String,
    #[serde(deserialize_with = "nullable")]
    pub scheduled_for: String,
    #[serde(deserialize_with = "nullable")]
    pub status: String,
    #[serde(deserialize_with = "nullable")]
    pub started_at: String,
    pub finished_at: Option<String>,
    pub error: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct ProjectRecord {
    pub id: String,
    #[serde(deserialize_with = "nullable")]
    pub path: String,
    #[serde(deserialize_with = "nullable")]
    pub name: String,
    #[serde(deserialize_with = "nullable")]
    pub created_at: i64,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct Automation {
    pub id: String,
    #[serde(deserialize_with = "nullable")]
    pub name: String,
    #[serde(deserialize_with = "nullable")]
    pub project_id: String,
    #[serde(deserialize_with = "nullable")]
    pub project_name: String,
    #[serde(deserialize_with = "nullable")]
    pub prompt: String,
    #[serde(deserialize_with = "nullable")]
    pub schedule: Schedule,
    #[serde(deserialize_with = "nullable")]
    pub schedule_description: String,
    #[serde(deserialize_with = "nullable")]
    pub enabled: bool,
    pub model: Option<String>,
    pub agent: Option<String>,
    pub session_ttl_seconds: Option<u64>,
    #[serde(deserialize_with = "nullable")]
    pub overlap: String,
    #[serde(deserialize_with = "nullable")]
    pub catch_up: String,
    pub next_run_at: Option<String>,
    pub last_run: Option<Run>,
    pub target_bot_id: Option<String>,
    #[serde(deserialize_with = "nullable")]
    pub created_at: String,
    #[serde(deserialize_with = "nullable")]
    pub updated_at: String,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct McpServer {
    pub name: String,
    #[serde(deserialize_with = "nullable")]
    pub source: String,
    #[serde(deserialize_with = "nullable")]
    pub status: String,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct Bucket {
    #[serde(deserialize_with = "nullable")]
    pub display_name: String,
    pub description: Option<String>,
    #[serde(deserialize_with = "nullable")]
    pub window: String,
    #[serde(deserialize_with = "nullable")]
    pub remaining_fraction: f64,
    pub reset_time: Option<String>,
    pub multiplier: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct QuotaGroup {
    #[serde(deserialize_with = "nullable")]
    pub display_name: String,
    #[serde(deserialize_with = "nullable")]
    pub buckets: Vec<Bucket>,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct QuotaNote {
    #[serde(deserialize_with = "nullable")]
    pub label: String,
    pub detail: Option<String>,
    pub expires_at: Option<String>,
    pub url: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct Quota {
    pub available: bool,
    #[serde(deserialize_with = "nullable")]
    pub stale: bool,
    pub fetched_at: Option<String>,
    pub error: Option<String>,
    #[serde(deserialize_with = "nullable")]
    pub groups: Vec<QuotaGroup>,
    #[serde(deserialize_with = "nullable")]
    pub notes: Vec<QuotaNote>,
}

pub use crate::model::context::{BotContext, BotContextItem as ContextItem};

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct MailChange {
    #[serde(deserialize_with = "nullable")]
    pub author: String,
    pub at: i64,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct Mailbox {
    #[serde(deserialize_with = "nullable")]
    pub enabled: bool,
    #[serde(deserialize_with = "nullable")]
    pub file: String,
    #[serde(deserialize_with = "nullable")]
    pub branch: String,
    #[serde(deserialize_with = "nullable")]
    pub instructions: String,
    pub last_checked_at: Option<i64>,
    pub last_error: Option<String>,
    pub last_change: Option<MailChange>,
    #[serde(deserialize_with = "nullable")]
    pub waiting: bool,
    #[serde(deserialize_with = "nullable")]
    pub checking: bool,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct MailboxInfo {
    pub mailbox: Option<Mailbox>,
    pub email: Option<String>,
    pub suggested_file: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct Model {
    pub id: String,
    #[serde(deserialize_with = "nullable")]
    pub name: String,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct UtilityModels {
    pub general: Option<String>,
    pub private: Option<String>,
    #[serde(deserialize_with = "nullable")]
    pub general_off: bool,
    #[serde(deserialize_with = "nullable")]
    pub free_models: Vec<String>,
    /// The section new bots start in.
    pub new_project_bots: Option<String>,
    pub new_personal_bots: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct Paired {
    #[serde(deserialize_with = "nullable")]
    pub name: String,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct TelegramBot {
    pub bot_id: String,
    pub paired: Option<Paired>,
    /// Only whether there is one; the link itself is never kept.
    #[serde(deserialize_with = "present")]
    pub invite: bool,
}

fn present<'de, D: Deserializer<'de>>(de: D) -> Result<bool, D::Error> {
    Ok(Option::<serde::de::IgnoredAny>::deserialize(de)?.is_some())
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct Telegram {
    #[serde(deserialize_with = "nullable")]
    pub state: String,
    #[serde(deserialize_with = "nullable")]
    pub enabled: bool,
    #[serde(deserialize_with = "nullable")]
    pub bots: Vec<TelegramBot>,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct Blocked {
    #[serde(deserialize_with = "nullable")]
    pub at: String,
    #[serde(deserialize_with = "nullable")]
    pub tool: String,
    #[serde(deserialize_with = "nullable")]
    pub detail: String,
}
