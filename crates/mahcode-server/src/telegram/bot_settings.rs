//! Per-bot Telegram settings (table `bot_telegram`) and the default emoji.

use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;

use crate::db::Database;
use crate::db_bots::BotRecord;
use crate::error::ServerError;

/// Default emoji per animated avatar, in the order of `BOT_ANIMATED_AVATARS`
/// (`frontend/src/components/bots/botAnimatedAvatars.ts`, append-only).
const AVATAR_EMOJI: [&str; 37] = [
    "🤖", "🧊", "🐱", "🔵", "🦾", "🐸", "🐰", "🦉", "📺", "⚪", "🚀", "🦊", "🐾", "🐕", "🦦", "🐧",
    "🐈", "🐨", "🦎", "🐉", "🦉", "🐼", "🎏", "🐝", "🔮", "🎮", "🐞", "🦫", "🦔", "🦭", "🦝", "🦘",
    "🐮", "🐹", "🦥", "🦌", "🐺",
];
const AVATAR_FIRST_ID: usize = 200;
/// Retired static ids map onto the first robots, like the client does.
const RETIRED_SPREAD: usize = 11;
const MAX_EMOJI_CHARS: usize = 8;

/// The emoji matching a bot's avatar.
pub(crate) fn default_emoji(icon: &str) -> &'static str {
    let raw = icon.trim();
    let raw = raw.strip_prefix("avatar:").unwrap_or(raw);
    let index = match raw.parse::<usize>() {
        Ok(n) if n < AVATAR_FIRST_ID => n % RETIRED_SPREAD,
        Ok(n) => n - AVATAR_FIRST_ID,
        Err(_) => 0,
    };
    AVATAR_EMOJI.get(index).copied().unwrap_or(AVATAR_EMOJI[0])
}

/// A custom emoji; empty means "use the default". Plain ASCII is refused so the
/// header cannot be made to look like text.
pub(crate) fn validate_emoji(raw: &str) -> Result<String, String> {
    let value = raw.trim();
    let ok = value.chars().count() <= MAX_EMOJI_CHARS
        && !value
            .chars()
            .any(|c| c.is_ascii() || c.is_control() || c.is_alphabetic());
    ok.then(|| value.to_string())
        .ok_or_else(|| "the Telegram emoji must be a single emoji".to_string())
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct BotTelegram {
    /// Listed in Telegram, may send and receive.
    pub enabled: bool,
    /// The charter asks it to report important events there.
    pub important: bool,
    /// Custom emoji; empty for the avatar's default.
    pub emoji: String,
}

impl BotTelegram {
    pub(crate) fn emoji_for<'a>(&'a self, bot: &BotRecord) -> &'a str {
        if self.emoji.is_empty() {
            default_emoji(&bot.icon)
        } else {
            &self.emoji
        }
    }
}

pub(crate) fn migrate(conn: &Connection) -> Result<(), ServerError> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS bot_telegram (
            bot_id TEXT PRIMARY KEY REFERENCES bots(id) ON DELETE CASCADE,
            enabled INTEGER NOT NULL DEFAULT 0,
            important INTEGER NOT NULL DEFAULT 0,
            emoji TEXT NOT NULL DEFAULT ''
        );",
    )?;
    Ok(())
}

impl Database {
    /// The bot's Telegram settings; all off when never saved.
    pub fn bot_telegram(&self, bot_id: &str) -> Result<BotTelegram, ServerError> {
        let conn = self.lock();
        let found = conn
            .query_row(
                "SELECT enabled, important, emoji FROM bot_telegram WHERE bot_id = ?1",
                params![bot_id],
                |row| {
                    Ok(BotTelegram {
                        enabled: row.get::<_, i64>(0)? != 0,
                        important: row.get::<_, i64>(1)? != 0,
                        emoji: row.get(2)?,
                    })
                },
            )
            .optional()?;
        Ok(found.unwrap_or_default())
    }

    pub fn set_bot_telegram(&self, bot_id: &str, value: &BotTelegram) -> Result<(), ServerError> {
        self.lock().execute(
            "INSERT INTO bot_telegram (bot_id, enabled, important, emoji) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(bot_id) DO UPDATE SET enabled = ?2, important = ?3, emoji = ?4",
            params![
                bot_id,
                i64::from(value.enabled),
                i64::from(value.important),
                value.emoji
            ],
        )?;
        Ok(())
    }
}
