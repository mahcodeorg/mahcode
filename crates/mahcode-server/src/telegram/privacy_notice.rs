//! What private chat (`crate::privacy`) needs from the personal bots' Telegram
//! bot.

use std::time::Duration;

use super::api::ApiError;
use super::outbound::{MAX_WAIT_SECS, RETRIES};
use super::{Problem, TelegramHandle};

impl TelegramHandle {
    /// Run `then` with the chat paired to `bot_id`; nobody can pair or unpair
    /// while it runs.
    pub(crate) fn with_paired_chat<R>(
        &self,
        bot_id: &str,
        then: impl FnOnce(Option<i64>) -> R,
    ) -> R {
        let shared = self.lock();
        let chat = shared
            .stored
            .links
            .values()
            .find(|link| link.bot_id.as_deref() == Some(bot_id))
            .map(|link| link.chat_id);
        then(chat)
    }

    /// How long a failed notice waits: at first and at most.
    pub(crate) fn backoff(&self) -> (Duration, Duration) {
        let timing = self.timing();
        (timing.backoff_start, timing.backoff_max)
    }

    /// Tell `chat_id` something, paired or not. `Ok` means Telegram took it.
    pub(crate) async fn send_privacy_notice(&self, chat_id: i64, text: &str) -> Result<(), String> {
        let api = {
            let shared = self.lock();
            if !shared.connected() {
                return Err("the personal bots' Telegram bot is not connected".into());
            }
            if !shared.stored.enabled {
                return Err("the personal bots' Telegram bot is switched off".into());
            }
            shared.api().map_err(|error| error.to_string())?
        };
        let _order = self.inner.send_order.lock().await;
        let mut waits = 0;
        loop {
            match api.send_message(chat_id, text).await {
                Ok(_) => return Ok(()),
                Err(ApiError::RateLimited(secs)) if waits < RETRIES && secs <= MAX_WAIT_SECS => {
                    waits += 1;
                    tokio::time::sleep(Duration::from_secs(secs)).await;
                }
                Err(error) => return Err(Problem::from_api(&error, false).message),
            }
        }
    }
}
