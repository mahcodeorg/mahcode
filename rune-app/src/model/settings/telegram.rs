//! Global Telegram settings model and HTTP routes (`/api/v1/telegram/*`,
//! `/api/v1/telegram/personal/*`, and voice message status check).

use serde::Deserialize;
use serde_json::json;

use super::api::{call_json, daemon, encode, fixture_read};
use super::types::{InviteInfo, PersonalTelegramStatus, Refusal, TelegramError, nullable};
use crate::model::source::Source;

/// Connected Telegram bot identity.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct TelegramBotInfo {
    #[serde(deserialize_with = "nullable")]
    pub name: String,
    #[serde(deserialize_with = "nullable")]
    pub username: String,
}

/// Linked Telegram user account for the system bot.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct TelegramAccount {
    #[serde(deserialize_with = "nullable")]
    pub user_id: String,
    #[serde(deserialize_with = "nullable")]
    pub name: String,
    pub username: Option<String>,
    pub linked_at: i64,
}

/// `GET /api/v1/telegram/status` and mutation replies.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct TelegramStatus {
    #[serde(deserialize_with = "nullable")]
    pub state: String,
    #[serde(deserialize_with = "nullable")]
    pub enabled: bool,
    #[serde(deserialize_with = "nullable")]
    pub can_manage: bool,
    pub bot: Option<TelegramBotInfo>,
    #[serde(deserialize_with = "nullable")]
    pub accounts: Vec<TelegramAccount>,
    pub link: Option<InviteInfo>,
    pub error: Option<TelegramError>,
}

/// Action on the system Telegram bot (`/api/v1/telegram/*`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TelegramSystemAction {
    Connect(String),
    Disconnect,
    RenewCode,
    Unlink(String),
    Test,
    SetEnabled(bool),
}

/// Action on the personal Telegram bot (`/api/v1/telegram/personal/*`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TelegramPersonalAction {
    Connect(String),
    Disconnect,
    SetEnabled(bool),
    Invite(String),
    CancelInvite(String),
    Unpair(String),
}

#[derive(Deserialize)]
struct VoiceStateReply {
    #[serde(default, deserialize_with = "nullable")]
    state: String,
}

const UPSTREAM_TIMEOUT_SECS: u64 = 30;

pub fn system_status(source: &Source) -> Result<TelegramStatus, Refusal> {
    match source {
        Source::Fixtures(dir) => fixture_read(dir, "telegram_system", "{}"),
        Source::Daemon(client) => call_json(
            client,
            "GET",
            "/api/v1/telegram/status",
            None,
            UPSTREAM_TIMEOUT_SECS,
            "telegram status",
        ),
    }
}

pub fn system_action(
    source: &Source,
    action: TelegramSystemAction,
) -> Result<TelegramStatus, Refusal> {
    let client = daemon(source)?;
    match action {
        TelegramSystemAction::Connect(token) => call_json(
            client,
            "POST",
            "/api/v1/telegram/connect",
            Some(&json!({ "token": token })),
            UPSTREAM_TIMEOUT_SECS,
            "telegram status",
        ),
        TelegramSystemAction::Disconnect => call_json(
            client,
            "POST",
            "/api/v1/telegram/disconnect",
            None,
            UPSTREAM_TIMEOUT_SECS,
            "telegram status",
        ),
        TelegramSystemAction::RenewCode => call_json(
            client,
            "POST",
            "/api/v1/telegram/link-code",
            None,
            UPSTREAM_TIMEOUT_SECS,
            "telegram status",
        ),
        TelegramSystemAction::Unlink(user_id) => {
            let path = format!("/api/v1/telegram/links/{}", encode(&user_id));
            call_json(
                client,
                "DELETE",
                &path,
                None,
                UPSTREAM_TIMEOUT_SECS,
                "telegram status",
            )
        }
        TelegramSystemAction::Test => call_json(
            client,
            "POST",
            "/api/v1/telegram/test",
            None,
            UPSTREAM_TIMEOUT_SECS,
            "telegram status",
        ),
        TelegramSystemAction::SetEnabled(enabled) => call_json(
            client,
            "PUT",
            "/api/v1/telegram/enabled",
            Some(&json!({ "enabled": enabled })),
            UPSTREAM_TIMEOUT_SECS,
            "telegram status",
        ),
    }
}

pub fn personal_action(
    source: &Source,
    action: TelegramPersonalAction,
) -> Result<PersonalTelegramStatus, Refusal> {
    let client = daemon(source)?;
    match action {
        TelegramPersonalAction::Connect(token) => call_json(
            client,
            "POST",
            "/api/v1/telegram/personal/connect",
            Some(&json!({ "token": token })),
            UPSTREAM_TIMEOUT_SECS,
            "telegram status",
        ),
        TelegramPersonalAction::Disconnect => call_json(
            client,
            "POST",
            "/api/v1/telegram/personal/disconnect",
            None,
            UPSTREAM_TIMEOUT_SECS,
            "telegram status",
        ),
        TelegramPersonalAction::SetEnabled(enabled) => call_json(
            client,
            "PUT",
            "/api/v1/telegram/personal/enabled",
            Some(&json!({ "enabled": enabled })),
            UPSTREAM_TIMEOUT_SECS,
            "telegram status",
        ),
        TelegramPersonalAction::Invite(bot_id) => {
            let path = format!("/api/v1/telegram/personal/bots/{}/invite", encode(&bot_id));
            call_json(
                client,
                "POST",
                &path,
                None,
                UPSTREAM_TIMEOUT_SECS,
                "telegram status",
            )
        }
        TelegramPersonalAction::CancelInvite(bot_id) => {
            let path = format!("/api/v1/telegram/personal/bots/{}/invite", encode(&bot_id));
            call_json(
                client,
                "DELETE",
                &path,
                None,
                UPSTREAM_TIMEOUT_SECS,
                "telegram status",
            )
        }
        TelegramPersonalAction::Unpair(bot_id) => {
            let path = format!("/api/v1/telegram/personal/bots/{}/pairing", encode(&bot_id));
            call_json(
                client,
                "DELETE",
                &path,
                None,
                UPSTREAM_TIMEOUT_SECS,
                "telegram status",
            )
        }
    }
}

pub fn voice_state(source: &Source) -> Result<Option<String>, Refusal> {
    match source {
        Source::Fixtures(dir) => {
            let path = dir.join("speech.json");
            let Ok(raw) = std::fs::read_to_string(path) else {
                return Ok(None);
            };
            let parsed: VoiceStateReply = serde_json::from_str(&raw)
                .map_err(|e| Refusal::unreached(format!("unexpected speech status: {e}")))?;
            Ok((!parsed.state.is_empty()).then_some(parsed.state))
        }
        Source::Daemon(client) => {
            let parsed: VoiceStateReply = call_json(
                client,
                "GET",
                "/api/v1/speech-recognition",
                None,
                UPSTREAM_TIMEOUT_SECS,
                "speech recognition",
            )?;
            Ok((!parsed.state.is_empty()).then_some(parsed.state))
        }
    }
}
