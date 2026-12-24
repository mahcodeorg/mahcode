//! Puts a stored Telegram message into the bot's session, the way a message
//! from the app gets there: steer a running turn, else start (or queue
//! behind) one.
//!
//! The message id is fixed when the message is stored, so a repeat after a
//! crash is recognised by the transcript and never runs twice.

use mahcode_core::{Message, MessageId, SessionId};

use super::TelegramHandle;
use super::chat_store::Inbound;
use crate::db::Database;
use crate::routes::AppState;
use crate::session_steer::{SteerOutcome, SteerStart, begin_steer};
use crate::turn_queue::QueuedTurn;

/// Value of the transcript's "via" marker.
pub(crate) const VIA: &str = "telegram";

pub(super) fn persisted(db: &Database, message_id: MessageId) -> bool {
    db.message_exists(message_id).unwrap_or(false)
}

enum Outcome {
    /// In the transcript; the answer watcher takes over.
    Delivered,
    /// Not delivered, and why.
    Refused(&'static str),
}

async fn put_into_session(
    state: &AppState,
    session_id: SessionId,
    message_id: MessageId,
    content: String,
) -> Outcome {
    if crate::combine_state::active_combine(&session_id).is_some() {
        return Outcome::Refused("This chat is being combined right now. Send it again later.");
    }
    if matches!(state.db.pending_question_call(&session_id), Ok(Some(_))) {
        return Outcome::Refused(
            "I am waiting for your answer to a question. Answer it in mahcode, or reply to the question here if I sent it, then send this again.",
        );
    }
    crate::message_origin::register_pending_via(message_id, VIA);
    let ticket = QueuedTurn::enter(&state.db, session_id);
    let epoch = state.db.turn_epoch(session_id);
    if let SteerStart::Pending(pending) =
        begin_steer(state, session_id, message_id, content.clone(), true)
        && pending.finish().await == SteerOutcome::Accepted
    {
        // A steer is not announced by the turn; clients that already have
        // the message ignore the repeat.
        let mut message = Message::user(session_id, content);
        message.id = message_id;
        crate::message_origin::publish_user_message_added(state, &message);
        return Outcome::Delivered;
    }
    crate::turn_queue::dispatch_turn_queued(
        state.clone(),
        session_id,
        vec![(content, Some(message_id))],
        None,
        None,
        None,
        ticket,
    )
    .await;
    if persisted(&state.db, message_id) {
        Outcome::Delivered
    } else if state.db.turn_epoch(session_id) != epoch {
        Outcome::Refused("The chat was stopped before your message ran, so it was not delivered.")
    } else {
        Outcome::Refused("Your message could not be delivered. Open mahcode to see why.")
    }
}

impl TelegramHandle {
    /// Deliver the stored message `message_id` in the background.
    pub(super) fn deliver(&self, message_id: MessageId) {
        let Some(state) = self.app() else { return };
        let message = {
            let mut shared = self.lock();
            let found = shared
                .chat
                .inbox
                .iter()
                .find(|m| m.message_id == message_id)
                .cloned();
            match found {
                Some(message) if shared.in_flight.insert(message_id) => message,
                _ => return,
            }
        };
        let handle = self.clone();
        tokio::spawn(async move {
            handle.deliver_now(state, message).await;
            handle.lock().in_flight.remove(&message_id);
        });
    }

    async fn deliver_now(&self, state: AppState, message: Inbound) {
        let Some(target) = message.target.clone() else {
            return;
        };
        if persisted(&state.db, message.message_id) {
            return;
        }
        // The bot may be gone or switched off since the message was stored;
        // dispatching to a deleted session would create a new one.
        let bot = state.db.get_bot(&target.bot_id).ok().flatten();
        let usable = bot.is_some_and(|bot| {
            bot.session_id == target.session_id
                && self.allowed(&state.db, &bot, message.chat_id)
        });
        if !usable {
            self.drop_inbound(&[message.message_id]);
            self.say(
                message.chat_id,
                "Your message was not delivered: that bot is gone or has Telegram switched off.",
                &[],
            )
            .await;
            return;
        }
        let Some((content, saved)) = self.gather(&state, &message, &target).await else {
            return;
        };
        // Unpaired or unlinked while its files were downloading.
        if !self.holds(message.message_id) {
            crate::telegram::files_in::remove(&saved).await;
            return;
        }
        let outcome =
            put_into_session(&state, target.session_id, message.message_id, content).await;
        let Outcome::Refused(why) = outcome else {
            return;
        };
        crate::telegram::files_in::remove(&saved).await;
        self.drop_inbound(&[message.message_id]);
        self.notice(&target.bot_id, message.chat_id, why).await;
    }

    /// Deliver what was stored but never reached a transcript (after a restart).
    pub(super) fn redeliver(&self) {
        let waiting: Vec<MessageId> = self
            .lock()
            .chat
            .inbox
            .iter()
            .filter(|m| m.target.is_some() && m.scheduled_at.is_none())
            .map(|m| m.message_id)
            .collect();
        for message_id in waiting {
            self.deliver(message_id);
        }
        // Answers and decisions saved but never carried out.
        let claimed: Vec<String> = self
            .lock()
            .chat
            .prompts
            .iter()
            .filter(|p| p.outcome.is_none() && p.claim.is_some())
            .map(|p| p.id.clone())
            .collect();
        for prompt_id in claimed {
            let handle = self.clone();
            tokio::spawn(async move { handle.respond(prompt_id, None).await });
        }
    }

    fn holds(&self, message_id: MessageId) -> bool {
        let shared = self.lock();
        shared.chat.inbox.iter().any(|m| m.message_id == message_id)
    }

    pub(super) fn drop_inbound(&self, ids: &[MessageId]) {
        let mut shared = self.lock();
        shared.chat.inbox.retain(|m| !ids.contains(&m.message_id));
        shared.save_chat_logged();
    }
}
