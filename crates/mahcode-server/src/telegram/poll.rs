//! The long-poll loop and the handling of incoming messages.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use super::api::{ApiError, Message, TelegramApi, Update};
use super::store::Link;
use super::{Problem, TelegramHandle, Timing};

const HELP: &str = "This bot connects you to your mahcode Project Bots. Talking to them here is coming next.";
const LINKED: &str = "Linked. This account is now connected to mahcode.";
const COMING_NEXT: &str = "Talking to bots from Telegram is coming next.";
const BAD_CODE: &str = "This link is not valid or has expired. Create a new one in mahcode: Settings, Integrations, Telegram.";

/// Wrong-code answers allowed per window, across all senders.
const BAD_CODE_REPLIES: usize = 5;
/// Longest wait taken from a `retry_after`.
const MAX_RETRY_AFTER: u64 = 3600;

/// Limits the only answer an unlinked sender can get.
#[derive(Default)]
struct ReplyLimit(VecDeque<(i64, Instant)>);

impl ReplyLimit {
    fn allow(&mut self, sender: i64, window: Duration) -> bool {
        let now = Instant::now();
        self.0.retain(|(_, at)| now.duration_since(*at) < window);
        if self.0.len() >= BAD_CODE_REPLIES || self.0.iter().any(|(id, _)| *id == sender) {
            return false;
        }
        self.0.push_back((sender, now));
        true
    }
}

fn retry_after(secs: u64) -> Duration {
    Duration::from_secs(secs.min(MAX_RETRY_AFTER))
}

pub(super) async fn run(
    handle: TelegramHandle,
    api: TelegramApi,
    timing: Timing,
    generation: u64,
) {
    let mut backoff = timing.backoff_start;
    let mut limit = ReplyLimit::default();
    let mut confirmed = false;
    loop {
        let Some(offset) = handle.offset(generation) else {
            return;
        };
        // The first call returns at once, so the UI leaves "connecting" quickly.
        let poll_secs = if confirmed { timing.poll_secs } else { 0 };
        match api.get_updates(offset, poll_secs).await {
            Ok(updates) => {
                confirmed = true;
                backoff = timing.backoff_start;
                handle.poll_succeeded(generation);
                for update in updates {
                    // Saved before handling: a restart never repeats an update.
                    if !handle.advance(generation, update.update_id) {
                        tokio::time::sleep(timing.backoff_max).await;
                        break;
                    }
                    handle_update(&handle, &api, generation, &mut limit, timing, update).await;
                }
            }
            Err(error) => {
                confirmed = false;
                let problem = Problem::from_api(&error, true);
                tracing::warn!(problem = problem.code, %error, "telegram: polling failed");
                handle.poll_failed(generation, problem);
                let wait = match error {
                    // A revoked token cannot start working again.
                    ApiError::Unauthorized => return,
                    ApiError::OtherPoller | ApiError::Webhook => timing.conflict_retry,
                    ApiError::RateLimited(secs) => retry_after(secs),
                    ApiError::Blocked | ApiError::Failed(_) => {
                        let wait = backoff;
                        backoff = (backoff * 2).min(timing.backoff_max);
                        wait
                    }
                };
                tokio::time::sleep(wait).await;
            }
        }
    }
}

async fn handle_update(
    handle: &TelegramHandle,
    api: &TelegramApi,
    generation: u64,
    limit: &mut ReplyLimit,
    timing: Timing,
    update: Update,
) {
    let Some(message) = update.message else {
        return;
    };
    let chat_id = message.chat.id;
    let Some(reply) = handle.answer(generation, limit, timing, message) else {
        return;
    };
    let mut result = api.send_message(chat_id, reply).await;
    if let Err(ApiError::RateLimited(secs)) = result {
        tokio::time::sleep(retry_after(secs)).await;
        result = api.send_message(chat_id, reply).await;
    }
    if let Err(error) = result {
        tracing::warn!(%error, "telegram: could not send a reply");
        handle.send_failed(generation, &error);
    }
}

impl TelegramHandle {
    fn offset(&self, generation: u64) -> Option<i64> {
        let shared = self.lock();
        (shared.generation == generation).then_some(shared.stored.offset)
    }

    /// Persist the offset past `update_id`; `false` means do not handle it.
    fn advance(&self, generation: u64, update_id: i64) -> bool {
        let mut shared = self.lock();
        if shared.generation != generation {
            return false;
        }
        let previous = shared.stored.offset;
        shared.stored.offset = update_id.saturating_add(1);
        if let Err(error) = shared.save() {
            tracing::warn!(%error, "telegram: could not save the update offset");
            shared.stored.offset = previous;
            return false;
        }
        true
    }

    fn poll_succeeded(&self, generation: u64) {
        let mut shared = self.lock();
        if shared.generation == generation {
            shared.polling = true;
            if shared.problem.as_ref().is_some_and(|p| p.receiving) {
                shared.problem = None;
            }
        }
    }

    fn poll_failed(&self, generation: u64, problem: Problem) {
        let mut shared = self.lock();
        if shared.generation == generation {
            shared.problem = Some(problem);
        }
    }

    fn send_failed(&self, generation: u64, error: &ApiError) {
        let mut shared = self.lock();
        if shared.generation == generation {
            shared.problem = Some(Problem::from_api(error, false));
        }
    }

    /// Decide the reply, linking the sender on a valid code. `None` means
    /// silence: groups, bots and unlinked senders.
    fn answer(
        &self,
        generation: u64,
        limit: &mut ReplyLimit,
        timing: Timing,
        message: Message,
    ) -> Option<&'static str> {
        let from = message.from.filter(|from| !from.is_bot)?;
        if message.chat.kind != "private" {
            return None;
        }
        let text = message.text?;
        let mut words = text.split_whitespace();
        // `/start@name_bot` is the same command.
        let first = words.next()?;
        let command = first.split_once('@').map_or(first, |(command, _)| command);
        let mut shared = self.lock();
        if shared.generation != generation {
            return None;
        }
        if shared.stored.links.contains_key(&from.id) {
            // Writing to the bot proves it is no longer blocked.
            if shared.problem.as_ref().is_some_and(|p| p.code == "blocked") {
                shared.problem = None;
            }
            return Some(match command {
                "/start" | "/help" => HELP,
                _ => COMING_NEXT,
            });
        }
        let code = words.next().filter(|_| command == "/start")?;
        let valid = shared
            .pending
            .as_ref()
            .is_some_and(|p| p.code == code && p.expires > Instant::now());
        if !valid {
            return limit
                .allow(from.id, timing.reply_window)
                .then_some(BAD_CODE);
        }
        let link = Link {
            chat_id: message.chat.id,
            name: from.display_name(),
            username: from.username.clone(),
            linked_at: chrono::Utc::now().timestamp(),
        };
        shared.stored.links.insert(from.id, link);
        if let Err(error) = shared.save() {
            tracing::warn!(%error, "telegram: could not save the linked account");
            shared.stored.links.remove(&from.id);
            return None;
        }
        shared.pending = None;
        Some(LINKED)
    }
}
