//! Sending a bot's message: header, split, formatting fallback, 429 retries and
//! the record of who sent each part.

use std::time::Duration;

use super::api::{ApiError, TelegramApi};
use super::files_out::Outgoing;
use super::format;
use super::prompts::header;
use super::{Problem, TelegramHandle};
use crate::db_bots::BotRecord;

const RETRIES: usize = 3;
/// Longer waits are reported instead of blocking the sender.
const MAX_WAIT_SECS: u64 = 60;

#[derive(Debug, thiserror::Error)]
pub(crate) enum SendError {
    #[error("Telegram is not connected, linked and switched on")]
    Unavailable,
    #[error("Telegram is switched off for this bot")]
    BotOff,
    #[error("{0}")]
    Telegram(String),
}

async fn send_one(api: &TelegramApi, chat_id: i64, part: &format::Part) -> Result<i64, ApiError> {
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
    /// Send `markdown` as `bot` to every linked chat (or only `chat`). Nothing
    /// is sent while the integration or the bot's switch is off.
    pub(crate) async fn send_as_bot(
        &self,
        bot: &BotRecord,
        chat: Option<i64>,
        markdown: &str,
    ) -> Result<(), SendError> {
        let db = self.app().ok_or(SendError::Unavailable)?.db;
        let settings = db
            .bot_telegram(&bot.id)
            .map_err(|_| SendError::Unavailable)?;
        if !settings.enabled {
            return Err(SendError::BotOff);
        }
        let parts = format::render(settings.emoji_for(bot), &bot.name, markdown);
        // Parts of two messages must not interleave.
        let _order = self.inner.send_order.lock().await;
        let (api, chats) = self.active_chats().ok_or(SendError::Unavailable)?;
        let chats: Vec<i64> = chats
            .into_iter()
            .filter(|c| chat.is_none_or(|wanted| wanted == *c))
            .collect();
        if chats.is_empty() {
            return Err(SendError::Unavailable);
        }
        for chat_id in chats {
            for part in &parts {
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

    /// Send `files` as `bot` to every linked chat, each captioned with the
    /// bot header.
    pub(super) async fn send_files(
        &self,
        bot: &BotRecord,
        files: &[Outgoing],
    ) -> Result<(), SendError> {
        let db = self.app().ok_or(SendError::Unavailable)?.db;
        let settings = db
            .bot_telegram(&bot.id)
            .map_err(|_| SendError::Unavailable)?;
        if !settings.enabled {
            return Err(SendError::BotOff);
        }
        let caption = header(settings.emoji_for(bot), &bot.name);
        let _order = self.inner.send_order.lock().await;
        let (api, chats) = self.active_chats().ok_or(SendError::Unavailable)?;
        if chats.is_empty() {
            return Err(SendError::Unavailable);
        }
        for chat_id in chats {
            for file in files {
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
            }
        }
        Ok(())
    }

    fn record_sent(&self, chat_id: i64, message_id: i64, bot_id: &str) {
        let mut shared = self.lock();
        let now = chrono::Utc::now().timestamp();
        shared.chat.record_sent(chat_id, message_id, bot_id, now);
        shared.save_chat_logged();
    }
}
