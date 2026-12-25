//! A personal bot's own schedules: the answer of such a run goes to its
//! person, or the reminder would be useless.

use mahcode_core::MessageId;

use super::TelegramHandle;
use super::chat_store::{Inbound, Target};
use crate::db_bots::BotRecord;
use crate::personal::BotKind;
use crate::routes::AppState;

/// A run that never reached the transcript is forgotten after this.
pub(super) const KEEP_SECS: i64 = 48 * 3600;

impl TelegramHandle {
    /// Send the answer to `message_id`, a scheduled ping about to be delivered
    /// to `bot`, to its paired person. Nothing happens for other bots.
    pub(crate) fn await_scheduled(state: &AppState, bot: &BotRecord, message_id: MessageId) {
        if bot.kind != BotKind::Personal {
            return;
        }
        let Some(handle) = Self::for_bot(state, bot) else {
            return;
        };
        let mut shared = handle.lock();
        if !shared.active() {
            return;
        }
        for chat_id in shared.recipients(bot) {
            shared.chat.inbox.push(Inbound {
                message_id,
                chat_id,
                target: Some(Target {
                    bot_id: bot.id.clone(),
                    session_id: bot.session_id,
                }),
                content: String::new(),
                choice: None,
                files: Vec::new(),
                album: None,
                voice: None,
                scheduled_at: Some(chrono::Utc::now().timestamp()),
            });
            shared.save_chat_logged();
        }
    }

    /// The scheduled ping could not be delivered.
    pub(crate) fn forget_scheduled(state: &AppState, bot: &BotRecord, message_id: MessageId) {
        if let Some(handle) = Self::for_bot(state, bot) {
            handle.drop_inbound(&[message_id]);
        }
    }
}
