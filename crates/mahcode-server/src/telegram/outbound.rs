//! Sending a bot's message: header, split, formatting fallback, 429 retries and
//! the record of who sent each part.

use std::time::Duration;

use super::api::{ApiError, TelegramApi};
use super::files_out::Outgoing;
use super::format;
use super::prompts::header;
use super::{Problem, Role, TelegramHandle};
use crate::db_bots::BotRecord;

pub(super) const RETRIES: usize = 3;
/// Longer waits are reported instead of blocking the sender.
pub(super) const MAX_WAIT_SECS: u64 = 60;

#[derive(Debug, thiserror::Error)]
pub(crate) enum SendError {
    #[error("Telegram is not connected, linked and switched on")]
    Unavailable,
    #[error("Telegram is switched off for this bot")]
    BotOff,
    #[error("{0}")]
    Telegram(String),
}

pub(super) async fn send_one(api: &TelegramApi, chat_id: i64, part: &format::Part) -> Result<i64, ApiError> {
    let mut formatted = true;
    let mut waits = 0;
    loop {
        let result = if formatted {
            api.send_html(chat_id, &part.html).await
        } else {
            api.send_message(chat_id, &part.plain).await
        };
        match result {
            Err(ApiError::BadFormatting) if formatted => formatted = false,
            Err(ApiError::RateLimited(secs)) if waits < RETRIES && secs <= MAX_WAIT_SECS => {
                waits += 1;
                tokio::time::sleep(Duration::from_secs(secs)).await;
            }
            other => return other,
        }
    }
}

impl TelegramHandle {
    /// The chats of `bot` (only `chat` of them, if given) and the API.
    pub(super) fn audience(
        &self,
        db: &crate::db::Database,
        bot: &BotRecord,
        chat: Option<i64>,
    ) -> Result<(TelegramApi, Vec<i64>), SendError> {
        let api = self.api().ok_or(SendError::Unavailable)?;
        let chats: Vec<i64> = {
            let shared = self.lock();
            if !shared.serves(db, bot) {
                return Err(SendError::BotOff);
            }
            shared.recipients(bot)
        };
        let chats: Vec<i64> = chats
            .into_iter()
            .filter(|c| chat.is_none_or(|wanted| wanted == *c))
            .collect();
        if chats.is_empty() {
            return Err(SendError::Unavailable);
        }
        Ok((api, chats))
    }

    /// The bot's emoji and name; none where the chat has only one bot.
    pub(super) fn heading(
        &self,
        db: &crate::db::Database,
        bot: &BotRecord,
    ) -> Result<Option<(String, String)>, SendError> {
        if self.role() == Role::Personal {
            return Ok(None);
        }
        let settings = db
            .bot_telegram(&bot.id)
            .map_err(|_| SendError::Unavailable)?;
        Ok(Some((settings.emoji_for(bot).to_string(), bot.name.clone())))
    }

    /// Send `markdown` as `bot` to its chats (or only `chat`). Nothing is sent
    /// while the integration or the bot's access is off.
    pub(crate) async fn send_as_bot(
        &self,
        bot: &BotRecord,
        chat: Option<i64>,
        markdown: &str,
    ) -> Result<(), SendError> {
        let db = self.app().ok_or(SendError::Unavailable)?.db;
        let parts = match self.heading(&db, bot)? {
            Some((emoji, name)) => format::render(&emoji, &name, markdown),
            None => format::render_bare(markdown),
        };
        // Parts of two messages must not interleave.
        let _order = self.inner.send_order.lock().await;
        let (api, chats) = self.audience(&db, bot, chat)?;
        for chat_id in chats {
            for part in &parts {
                // Access can end between two parts.
                if !self.allowed(&db, bot, chat_id) {
                    break;
                }
                match send_one(&api, chat_id, part).await {
                    Ok(message_id) => self.record_sent(chat_id, message_id, &bot.id),
                    Err(error) => {
                        tracing::warn!(%error, "telegram: could not send a bot message");
                        let problem = Problem::from_api(&error, false);
                        let message = problem.message.clone();
                        self.note_problem(problem);
                        return Err(SendError::Telegram(message));
                    }
                }
            }
        }
        Ok(())
    }

    /// Send `files` as `bot` to its chats.
    pub(super) async fn send_files(
        &self,
        bot: &BotRecord,
        files: &[Outgoing],
    ) -> Result<(), SendError> {
        let db = self.app().ok_or(SendError::Unavailable)?.db;
        let caption = self
            .heading(&db, bot)?
            .map(|(emoji, name)| header(&emoji, &name))
            .unwrap_or_default();
        let _order = self.inner.send_order.lock().await;
        let (api, chats) = self.audience(&db, bot, None)?;
        for chat_id in chats {
            for file in files {
                if !self.allowed(&db, bot, chat_id) {
                    break;
                }
                let mut photo = file.photo;
                let mut waits = 0;
                let message_id = loop {
                    let sent = api
                        .send_file(chat_id, photo, &file.name, &file.bytes, caption.trim_end())
                        .await;
                    match sent {
                        Ok(message_id) => break message_id,
                        Err(ApiError::RateLimited(secs))
                            if waits < RETRIES && secs <= MAX_WAIT_SECS =>
                        {
                            waits += 1;
                            tokio::time::sleep(Duration::from_secs(secs)).await;
                        }
                        // Telegram refuses some images as photos (size, shape).
                        Err(ApiError::Failed(why)) if photo && why.contains("error 400") => {
                            photo = false;
                        }
                        Err(error) => {
                            tracing::warn!(%error, "telegram: could not send a file");
                            let problem = Problem::from_api(&error, false);
                            let message = format!("{}: {}", file.name, problem.message);
                            self.note_problem(problem);
                            return Err(SendError::Telegram(message));
                        }
                    }
                };
                self.record_sent(chat_id, message_id, &bot.id);
                self.note_tool_image(chat_id, &bot.id, file);
            }
        }
        Ok(())
    }

    pub(super) fn record_sent(&self, chat_id: i64, message_id: i64, bot_id: &str) {
        let mut shared = self.lock();
        let now = chrono::Utc::now().timestamp();
        shared.chat.record_sent(chat_id, message_id, bot_id, now);
        shared.save_chat_logged();
    }
}
