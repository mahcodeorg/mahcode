//! Who wrote a user-role message. Worker reports, pings, process notices and
//! messages from other sessions are stored as user messages; summarizers get a
//! labelled copy so they do not record them as the user's words. Stored
//! messages and normal turns are never changed.

use std::borrow::Cow;
use std::collections::HashMap;

use mahcode_core::{Message, MessageId, Role, SessionId};

use crate::runner::EPHEMERAL_CONTINUATION;
use crate::summary_guard::{COMBINE_SEED_PREFIX, HANDOFF_SEED_PREFIX};

/// Worker finished or needs input.
pub const WORKER_WAKE_PREFIX: &str = "[worker \"";
/// A background process finished.
pub const PROCESS_WAKE_PREFIX: &str = "[background process ";
/// An automation or bot schedule fired.
pub const SCHEDULED_PING_PREFIX: &str = "[Scheduled ping — \"";
/// New entries in a bot's agent mailbox.
pub const MAILBOX_PREFIX: &str = "[Agent mailbox — ";
/// A message from another personal bot.
pub const BOT_MESSAGE_PREFIX: &str = "[From another bot: ";
/// Markers and notes mahcode puts in a transcript.
pub const NOTE_PREFIX: &str = "[mahcode";

/// Label of the message that introduces a handoff or combine briefing, which
/// carries the user's earlier rules and so is not discounted like a notice.
pub const EARLIER_WORK_LABEL: &str = "[summary of earlier work]";
/// Label of a message mahcode wrote itself.
pub const AUTOMATED_LABEL: &str = "[automated, not from the user]";
/// Label of a message sent by a session other than the parent.
pub const OTHER_SESSION_LABEL: &str = "[automated, from another session, not from the user]";
/// Label of a task or follow-up from the session this one works for.
pub const PARENT_SESSION_LABEL: &str = "[from the parent session]";

/// Whether a user-role message was produced by mahcode rather than typed.
pub fn is_automated(content: &str) -> bool {
    let content = content.trim_start();
    [
        WORKER_WAKE_PREFIX,
        PROCESS_WAKE_PREFIX,
        SCHEDULED_PING_PREFIX,
        MAILBOX_PREFIX,
        BOT_MESSAGE_PREFIX,
        NOTE_PREFIX,
        HANDOFF_SEED_PREFIX,
        COMBINE_SEED_PREFIX,
        EPHEMERAL_CONTINUATION,
    ]
    .iter()
    .any(|prefix| content.starts_with(prefix))
}

fn is_seed(content: &str) -> bool {
    let content = content.trim_start();
    content.starts_with(HANDOFF_SEED_PREFIX) || content.starts_with(COMBINE_SEED_PREFIX)
}

/// The senders of one session's messages. The default knows no other sessions
/// and still recognizes what mahcode wrote.
#[derive(Clone, Debug, Default)]
pub struct Senders {
    /// Messages another session sent, with that session.
    origins: HashMap<MessageId, SessionId>,
    /// The sessions this one works for.
    parents: Vec<SessionId>,
}

impl Senders {
    pub fn new(origins: HashMap<MessageId, SessionId>, parents: Vec<SessionId>) -> Self {
        Self { origins, parents }
    }

    /// The label of a message, `None` for the user's own and non-user roles.
    pub fn label(&self, role: Role, id: MessageId, content: &str) -> Option<&'static str> {
        if role != Role::User {
            return None;
        }
        match self.origins.get(&id) {
            Some(origin) if self.parents.contains(origin) => Some(PARENT_SESSION_LABEL),
            Some(_) => Some(OTHER_SESSION_LABEL),
            None if is_seed(content) => Some(EARLIER_WORK_LABEL),
            None => is_automated(content).then_some(AUTOMATED_LABEL),
        }
    }

    /// `content` with its label in front, if it has one.
    pub fn mark<'a>(&self, role: Role, id: MessageId, content: &'a str) -> Cow<'a, str> {
        match self.label(role, id, content) {
            Some(label) => Cow::Owned(format!("{label} {content}")),
            None => Cow::Borrowed(content),
        }
    }

    /// Label a copy of the history before it is put in a summary request.
    pub fn mark_messages(&self, messages: &mut [Message]) {
        for message in messages {
            if let Cow::Owned(marked) = self.mark(message.role, message.id, &message.content) {
                message.content = marked;
            }
        }
    }
}

#[cfg(test)]
#[path = "attribution_tests.rs"]
mod tests;
