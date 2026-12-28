//! Puts a stored Telegram message into the bot's session, the way a message
//! from the app gets there: steer a running turn, else start (or queue
//! behind) one.
//!
//! The message id is fixed when the message is stored, so a repeat after a
//! crash is recognised by the transcript and never runs twice.

use mahcode_core::{Message, MessageId, SessionId};
use tokio::sync::oneshot;

use super::TelegramHandle;
use super::chat_store::{Inbound, Target};
use crate::db::Database;
use crate::routes::AppState;
use crate::session_steer::{SteerOutcome, SteerStart, begin_steer};
use crate::turn_queue::QueuedTurn;

/// Value of the transcript's "via" marker.
pub(crate) const VIA: &str = "telegram";

pub(super) fn persisted(db: &Database, message_id: MessageId) -> bool {
    db.message_exists(message_id).unwrap_or(false)
}

/// Held by a delivery until the next message of its session may follow.
pub(super) type Queued = oneshot::Sender<()>;

enum Outcome {
    /// In the transcript; the answer watcher takes over.
    Delivered,
    /// Not delivered, and why.
    Refused(&'static str),
    /// In the transcript but not run, and why.
    Unanswered(&'static str),
}

const STOPPED: &str = "The chat was stopped before your message ran. It is saved in the chat; send it again to get a reply.";

/// Why a locked personal bot turn cannot be delivered on `os`, if applicable.
pub(super) fn locked_turn_refusal(
    state: &AppState,
    session_id: SessionId,
    os: &str,
) -> Option<&'static str> {
    let locked = crate::personal::policy_for(&state.db, session_id).is_some_and(|p| p.locked());
    if !locked {
        return None;
    }
    crate::personal::lock::sandbox::turn_refusal_for(os)
}

async fn put_into_session(
    state: &AppState,
    session_id: SessionId,
    message_id: MessageId,
    content: String,
    queued: Queued,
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
    let steer = begin_steer(state, session_id, message_id, content.clone(), true);
    if let SteerStart::Pending(pending) = steer
        && pending.finish().await == SteerOutcome::Accepted
    {
        // A steer is not announced by the turn; clients that already have
        // the message ignore the repeat.
        let mut message = Message::user(session_id, content);
        message.id = message_id;
        crate::message_origin::publish_user_message_added(state, &message);
        return Outcome::Delivered;
    }
    // Its place behind the earlier messages is taken; the next may follow.
    drop(queued);
    let unanswered = crate::turn_queue::dispatch_turn_queued(
        state.clone(),
        session_id,
        vec![(content, Some(message_id))],
        None,
        None,
        None,
        ticket,
    )
    .await;
    let stopped = state.db.turn_epoch(session_id) != epoch;
    if persisted(&state.db, message_id) {
        match (unanswered, stopped) {
            (false, _) => Outcome::Delivered,
            (true, true) => Outcome::Unanswered(STOPPED),
            (true, false) => Outcome::Unanswered(
                locked_turn_refusal(state, session_id, std::env::consts::OS).unwrap_or(
                    "Your message is saved in the chat but could not be answered. Open mahcode to see why.",
                ),
            ),
        }
    } else if stopped {
        Outcome::Refused("The chat was stopped before your message ran, so it was not delivered.")
    } else if let Some(reason) = locked_turn_refusal(state, session_id, std::env::consts::OS) {
        Outcome::Refused(reason)
    } else {
        Outcome::Refused("Your message could not be delivered. Open mahcode to see why.")
    }
}

impl TelegramHandle {
    /// Deliver the stored message `message_id` in the background.
    pub(super) fn deliver(&self, message_id: MessageId) {
        let Some(state) = self.app() else { return };
        let (message, earlier, queued) = {
            let mut shared = self.lock();
            let found = shared
                .chat
                .inbox
                .iter()
                .find(|m| m.message_id == message_id)
                .cloned();
            match found {
                Some(message) if shared.in_flight.insert(message_id) => {
                    // Lined up now, in the order of the calls, so a message
                    // cannot overtake one still being downloaded or heard.
                    let (queued, next) = oneshot::channel();
                    let earlier = message
                        .target
                        .as_ref()
                        .and_then(|t| shared.order.insert(t.session_id, next));
                    (message, earlier, queued)
                }
                _ => return,
            }
        };
        let handle = self.clone();
        tokio::spawn(async move {
            handle.deliver_now(state, message, earlier, queued).await;
            handle.lock().in_flight.remove(&message_id);
        });
    }

    /// Whether the bot may still be talked to in the message's chat.
    fn still_usable(&self, state: &AppState, message: &Inbound, target: &Target) -> bool {
        let bot = state.db.get_bot(&target.bot_id).ok().flatten();
        bot.is_some_and(|bot| {
            bot.session_id == target.session_id
                && self.allowed(&state.db, &bot, message.chat_id)
        })
    }

    async fn refuse_unusable(&self, message: &Inbound) {
        self.drop_inbound(&[message.message_id]);
        self.say(
            message.chat_id,
            "Your message was not delivered: that bot is gone or has Telegram switched off.",
            &[],
        )
        .await;
    }

    async fn deliver_now(
        &self,
        state: AppState,
        message: Inbound,
        earlier: Option<oneshot::Receiver<()>>,
        queued: Queued,
    ) {
        let Some(target) = message.target.clone() else {
            return;
        };
        if persisted(&state.db, message.message_id) {
            return;
        }
        // The bot may be gone or switched off since the message was stored;
        // dispatching to a deleted session would create a new one.
        if !self.still_usable(&state, &message, &target) {
            self.refuse_unusable(&message).await;
            return;
        }
        // Taken first: a stop while this waits must still discard the message.
        let epoch = state.db.turn_epoch(target.session_id);
        if let Some(earlier) = earlier {
            // Ends when the earlier delivery lets go.
            let _ = earlier.await;
        }
        let Some((message, saved, heard, stopped)) =
            self.gather(&state, &message, &target, epoch).await
        else {
            return;
        };
        // Unpaired or unlinked while its files were downloading.
        if !self.holds(message.message_id) {
            crate::telegram::files_in::remove(&saved).await;
            return;
        }
        if let Some(transcript) = heard {
            // Transcribing takes long enough for a switch to have changed.
            if !self.still_usable(&state, &message, &target) {
                self.refuse_unusable(&message).await;
                return;
            }
            let text = crate::telegram::voice_in::echo(&transcript);
            self.say(message.chat_id, &text, &[]).await;
        }
        if stopped {
            // Stopped while its files were on the way: kept, not run.
            crate::message_origin::register_pending_via(message.message_id, VIA);
            let text = [(message.content.clone(), Some(message.message_id))];
            if crate::held_messages::keep_unanswered(&state, target.session_id, &text, "the session was stopped") {
                self.drop_inbound(&[message.message_id]);
                self.notice(&target.bot_id, message.chat_id, STOPPED).await;
            }
            return;
        }
        let answers = message.voice.as_ref().and_then(|v| v.answers.clone());
        if let Some(prompt_id) = answers {
            let claimed = self.lock().claim_spoken(
                &state.db,
                message.message_id,
                &prompt_id,
                &message.content,
            );
            if claimed {
                self.respond(prompt_id, None).await;
                return;
            }
        }
        let content = message.content.clone();
        let outcome =
            put_into_session(&state, target.session_id, message.message_id, content, queued).await;
        let why = match outcome {
            Outcome::Delivered => return,
            Outcome::Refused(why) => {
                crate::telegram::files_in::remove(&saved).await;
                why
            }
            // The transcript names the files.
            Outcome::Unanswered(why) => why,
        };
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
            .filter(|m| m.target.is_some())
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
