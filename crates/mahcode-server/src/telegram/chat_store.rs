//! `chat.json`: what the chat needs to survive a restart.
//!
//! - `sent`: which bot wrote each message, for swipe replies and for "who
//!   wrote since the user's last message".
//! - `inbox`: the user's messages that are accepted but not yet answered. A
//!   message is stored here (with the id it will have in the transcript)
//!   before the update offset moves past it, so a crash loses nothing and a
//!   redelivery cannot run a command twice.
//!
//! - `prompts`: questions and permission requests sent with buttons.
//!
//! The file holds message text until it is answered; it is 0600 like the rest
//! of the directory.

use std::collections::{BTreeMap, VecDeque};

use mahcode_core::{MessageId, SessionId};
use serde::{Deserialize, Serialize};

use super::files_in::{Album, FileRef};
use super::prompts::Prompt;
use super::voice_in::VoiceRef;

/// Sent messages remembered for replies.
pub(crate) const SENT_LIMIT: usize = 5000;
/// Older entries are forgotten.
const SENT_MAX_AGE_SECS: i64 = 90 * 24 * 3600;
const SEEN_LIMIT: usize = 500;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct Sent {
    pub chat_id: i64,
    pub message_id: i64,
    pub bot_id: String,
    pub at: i64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct ChatState {
    /// Telegram id of the user's last message (or bot choice). Bot messages
    /// with a higher id arrived after it.
    pub last_user_message_id: i64,
    pub current_bot: Option<String>,
}

/// A "Who is this for?" question still waiting for its button.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct Choice {
    pub id: String,
    pub expires_at: i64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct Inbound {
    /// Id of the user message in the transcript.
    pub message_id: MessageId,
    pub chat_id: i64,
    /// Target; `None` while the user has not chosen.
    pub target: Option<Target>,
    pub content: String,
    #[serde(default)]
    pub choice: Option<Choice>,
    /// Photos and documents, downloaded at delivery.
    #[serde(default)]
    pub files: Vec<FileRef>,
    /// Set while more messages of an album may still arrive.
    #[serde(default)]
    pub album: Option<Album>,
    /// A voice message, transcribed at delivery.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub voice: Option<VoiceRef>,
    /// Set for a scheduled run of a personal bot: nothing to deliver, only
    /// its answer to send. When it was registered (unix seconds).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scheduled_at: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Target {
    pub bot_id: String,
    pub session_id: SessionId,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct ChatData {
    pub chats: BTreeMap<i64, ChatState>,
    pub sent: VecDeque<Sent>,
    pub inbox: Vec<Inbound>,
    /// Questions and permission requests sent with buttons.
    pub prompts: Vec<Prompt>,
    seen_updates: VecDeque<i64>,
    /// Images `send_telegram` sent, so a reply showing one does not repeat it.
    pub tool_images: VecDeque<ToolImage>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct ToolImage {
    pub chat_id: i64,
    pub bot_id: String,
    /// SHA-256 of the bytes sent.
    pub digest: String,
    /// Unix milliseconds.
    pub at: i64,
}

impl ChatData {
    pub fn seen(&self, update_id: i64) -> bool {
        self.seen_updates.contains(&update_id)
    }

    pub fn mark_seen(&mut self, update_id: i64) {
        self.seen_updates.push_back(update_id);
        while self.seen_updates.len() > SEEN_LIMIT {
            self.seen_updates.pop_front();
        }
    }

    pub fn record_sent(&mut self, chat_id: i64, message_id: i64, bot_id: &str, now: i64) {
        self.sent.push_back(Sent {
            chat_id,
            message_id,
            bot_id: bot_id.to_string(),
            at: now,
        });
        while self.sent.len() > SENT_LIMIT
            || self
                .sent
                .front()
                .is_some_and(|s| now - s.at > SENT_MAX_AGE_SECS)
        {
            self.sent.pop_front();
        }
    }

    pub fn sender(&self, chat_id: i64, message_id: i64) -> Option<&str> {
        self.sent
            .iter()
            .rev()
            .find(|s| s.chat_id == chat_id && s.message_id == message_id)
            .map(|s| s.bot_id.as_str())
    }

    /// Bots that wrote after `after` and before `before`, newest last.
    pub fn writers_between(&self, chat_id: i64, after: i64, before: i64) -> Vec<String> {
        let mut writers: Vec<String> = Vec::new();
        for sent in &self.sent {
            if sent.chat_id == chat_id
                && sent.message_id > after
                && sent.message_id < before
                && !writers.contains(&sent.bot_id)
            {
                writers.push(sent.bot_id.clone());
            }
        }
        writers
    }

    pub fn forget_chat(&mut self, chat_id: i64) {
        self.chats.remove(&chat_id);
        self.sent.retain(|s| s.chat_id != chat_id);
        self.inbox.retain(|m| m.chat_id != chat_id);
        self.tool_images.retain(|i| i.chat_id != chat_id);
        self.prompts.retain(|p| p.chat_id != chat_id);
    }
}
