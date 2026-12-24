//! What the settings page is told when something is wrong.

use super::api::ApiError;

#[derive(Debug, thiserror::Error)]
pub(crate) enum TelegramError {
    #[error("Telegram is not available on this daemon")]
    Unavailable,
    #[error("That does not look like a bot token. Copy the whole line @BotFather sent you.")]
    MalformedToken,
    #[error("Telegram rejected this token. Copy it again from @BotFather.")]
    BadToken,
    #[error("Telegram is not connected")]
    NotConnected,
    #[error("No Telegram account is linked")]
    NotLinked,
    #[error("A Telegram account is already linked; unlink it first")]
    AlreadyLinked,
    #[error("The Telegram bot is switched off")]
    Disabled,
    #[error("{0}")]
    Upstream(String),
    #[error("{0}")]
    SameToken(&'static str),
    #[error("no such personal bot")]
    NoSuchBot,
    #[error("This bot is already paired; unpair it first")]
    BotPaired,
    #[error("could not save the Telegram settings: {0}")]
    Storage(#[from] std::io::Error),
}

/// Why the integration is not (fully) working, in plain words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Problem {
    pub code: &'static str,
    pub message: String,
    /// `true` when receiving messages is broken, not only one send.
    pub receiving: bool,
}

impl Problem {
    pub(super) fn from_api(error: &ApiError, receiving: bool) -> Self {
        let (code, message) = match error {
            ApiError::Unauthorized => (
                "token_rejected",
                "Telegram rejected the bot token. It was probably revoked in @BotFather; paste the new one.".to_string(),
            ),
            ApiError::OtherPoller => (
                "conflict",
                "Another program is receiving this bot's messages with the same token. Stop it, or create a separate bot for mahcode.".to_string(),
            ),
            ApiError::Webhook => (
                "webhook",
                "This bot has a webhook set, so another service receives its messages. mahcode will not remove it: delete it in that service, or create a separate bot.".to_string(),
            ),
            ApiError::Blocked => (
                "blocked",
                "The linked account has blocked the bot. Unblock it in Telegram and try again.".to_string(),
            ),
            ApiError::RateLimited(secs) => (
                "rate_limited",
                format!("Telegram asked to slow down. Trying again in {secs} seconds."),
            ),
            ApiError::BadFormatting => ("network", "Telegram could not read a message.".to_string()),
            ApiError::Unreachable => (
                "network",
                "Problem talking to Telegram: could not reach Telegram.".to_string(),
            ),
            ApiError::Failed(text) => ("network", format!("Problem talking to Telegram: {text}.")),
        };
        Self {
            code,
            message,
            receiving,
        }
    }
}
