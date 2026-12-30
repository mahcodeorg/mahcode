//! Messages the daemon has not confirmed it stored. Nothing typed is dropped: a message stays
//! here until it is accepted, and a retry carries the same id, so it cannot be stored twice.

use serde::{Deserialize, Serialize};

use super::types::{Message, Role};
use super::wire::{Command, WaitingMessage};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SendState {
    Sending,
    /// Waiting for the person to say how the chat's history goes to a new model.
    Held,
    /// Handed to a running turn that has not picked it up yet.
    Steering,
    /// The running turn ended before it took it: it is sent once the bot is idle.
    Queued,
    Failed(String),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Outgoing {
    pub id: String,
    pub session_id: String,
    pub text: String,
    pub created_at: String,
    /// It was sent into a running turn.
    pub steer: bool,
    pub state: SendState,
}

impl Outgoing {
    pub fn message(&self) -> Message {
        Message {
            id: self.id.clone(),
            role: Role::User,
            content: self.text.clone(),
            created_at: self.created_at.clone(),
            ..Message::default()
        }
    }

    pub fn command(&self) -> Command {
        if self.steer {
            Command::Steer {
                session_id: self.session_id.clone(),
                steer_id: self.id.clone(),
                content: self.text.clone(),
            }
        } else {
            Command::SendMessage {
                session_id: self.session_id.clone(),
                content: self.text.clone(),
                message_id: self.id.clone(),
            }
        }
    }
}

/// The unconfirmed messages of every chat, oldest first.
#[derive(Clone, Debug, Default)]
pub struct Outbox {
    pub items: Vec<Outgoing>,
}

impl Outbox {
    pub fn get(&self, id: &str) -> Option<&Outgoing> {
        self.items.iter().find(|m| m.id == id)
    }

    pub fn get_mut(&mut self, id: &str) -> Option<&mut Outgoing> {
        self.items.iter_mut().find(|m| m.id == id)
    }

    pub fn take(&mut self, id: &str) -> Option<Outgoing> {
        let at = self.items.iter().position(|m| m.id == id)?;
        Some(self.items.remove(at))
    }

    pub fn of<'a>(&'a self, session_id: &'a str) -> impl Iterator<Item = &'a Outgoing> {
        self.items
            .iter()
            .filter(move |m| m.session_id == session_id)
    }

    /// The connection broke: whatever waited for a confirmation may or may not have arrived.
    pub fn disconnected(&mut self) {
        for m in &mut self.items {
            if matches!(m.state, SendState::Sending) {
                m.state =
                    SendState::Failed("The connection dropped before it was confirmed".into());
            }
        }
    }
}

impl Outgoing {
    /// The message a daemon's waiting entry stands for.
    pub fn waiting_message(entry: &WaitingMessage) -> Message {
        Message {
            id: entry.id.clone(),
            role: Role::User,
            content: entry.content.clone(),
            origin_session_id: entry.origin_session_id.clone(),
            origin_title: entry.origin_title.clone(),
            via: entry.via.clone(),
            ..Message::default()
        }
    }
}
