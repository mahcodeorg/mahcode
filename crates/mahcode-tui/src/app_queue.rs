//! Queued-message management for [`App`].
//!
//! Steers rejected by a runner are retained with a `[Queued]` badge and can be
//! edited or cancelled. Once the turn finishes, queued messages are dispatched
//! automatically to their originating session.

use crate::app::app_modal::refresh_suggestions;
use crate::app::{App, STATUS_HINT_TTL};
use crate::{TranscriptItem, TuiWsSender, WsCommand};
use mahcode_core::{MessageId, SessionId};

/// A user message queued while the agent is busy.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QueuedMessage {
    pub id: usize,
    pub content: String,
    pub session_id: SessionId,
}

/// Stable client-side steer state, bound to the session that received it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct SteeringMessage {
    pub id: MessageId,
    pub content: String,
    pub session_id: SessionId,
}

impl App {
    /// IDs of steers awaiting acknowledgement for this session.
    pub fn pending_steer_ids(&self, session_id: SessionId) -> Vec<MessageId> {
        self.steering_messages
            .iter()
            .filter(|steer| steer.session_id == session_id)
            .map(|steer| steer.id)
            .collect()
    }

    pub(crate) fn handle_steer_accepted(&mut self, steer_id: MessageId) {
        self.advance_history_input_generation();
        if self
            .steering_messages
            .iter()
            .any(|steer| steer.id == steer_id)
        {
            if let Some(TranscriptItem::SteeringUser { accepted, .. }) = self
                .transcript
                .items
                .iter_mut()
                .find(|item| matches!(item, TranscriptItem::SteeringUser { id, .. } if *id == steer_id))
            {
                *accepted = true;
            }
            self.steering_messages.retain(|steer| steer.id != steer_id);
        }
        self.connected = true;
    }

    pub(crate) fn handle_steer_rejected(&mut self, steer_id: MessageId, ws_sender: &TuiWsSender) {
        if let Some(steer) = self
            .steering_messages
            .iter()
            .find(|steer| steer.id == steer_id)
            .cloned()
        {
            self.steering_messages.retain(|steer| steer.id != steer_id);
            let id = self.queued_next_id;
            self.queued_next_id = id.wrapping_add(1);
            self.queued_messages.push(QueuedMessage {
                id,
                content: steer.content.clone(),
                session_id: steer.session_id,
            });
            if self.active_session_id == Some(steer.session_id) {
                if let Some(item) = self.transcript.items.iter_mut().find(
                    |item| matches!(item, TranscriptItem::SteeringUser { id, .. } if *id == steer_id),
                ) {
                    *item = TranscriptItem::QueuedUser {
                        text: steer.content,
                        id,
                    };
                }
            }
            if !self.is_running && self.active_session_id == Some(steer.session_id) {
                self.dispatch_next_queued(ws_sender);
            }
        }
        self.connected = true;
    }

    /// Removes the queued message with `id` from [`App::queued_messages`]
    /// and from the transcript (the matching
    /// [`TranscriptItem::QueuedUser`] row). [`TranscriptState::selected`] is
    /// adjusted if it pointed at the removed row.
    pub(crate) fn remove_queued_message(&mut self, id: usize) {
        if let Some(pos) = self.queued_messages.iter().position(|m| m.id == id) {
            self.queued_messages.remove(pos);
        }
        if let Some(pos) = self
            .transcript
            .items
            .iter()
            .position(|item| matches!(item, TranscriptItem::QueuedUser { id: queued_id, .. } if *queued_id == id))
        {
            self.transcript.items.remove(pos);
            match self.transcript.selected {
                Some(sel) if sel == pos => self.transcript.selected = None,
                Some(sel) if sel > pos => self.transcript.selected = Some(sel - 1),
                _ => {}
            }
        }
    }

    /// Pops the focused queued message back into the input buffer for
    /// editing. Returns `true` when a message was edited.
    pub(crate) fn pop_focused_queued_into_input(&mut self) -> bool {
        let Some(index) = self.transcript.selected else {
            return false;
        };
        let Some(TranscriptItem::QueuedUser { text, id }) =
            self.transcript.items.get(index).cloned()
        else {
            return false;
        };
        self.remove_queued_message(id);
        self.input.buffer = text;
        self.input.cursor = self.input.buffer.len();
        self.status_hint = Some("Editing queued message".to_string());
        self.status_hint_ttl = STATUS_HINT_TTL;
        refresh_suggestions(self);
        true
    }

    /// Deletes the focused queued message. Returns `true` when a message was
    /// removed.
    pub(crate) fn delete_focused_queued(&mut self) -> bool {
        let Some(index) = self.transcript.selected else {
            return false;
        };
        let Some(TranscriptItem::QueuedUser { id, .. }) = self.transcript.items.get(index).cloned()
        else {
            return false;
        };
        self.remove_queued_message(id);
        self.status_hint = Some("Queued message removed".to_string());
        self.status_hint_ttl = STATUS_HINT_TTL;
        refresh_suggestions(self);
        true
    }

    /// Dispatches the next queued message as a fresh turn, keeping the app
    /// running. Returns `true` when a message was dispatched; `false` when
    /// the queue is empty and the caller should stop the running animation.
    pub(crate) fn dispatch_next_queued(&mut self, ws_sender: &TuiWsSender) -> bool {
        let Some(session_id) = self.active_session_id else {
            return false;
        };
        let mut queued = Vec::new();
        self.queued_messages.retain(|message| {
            if message.session_id == session_id {
                queued.push(message.clone());
                false
            } else {
                true
            }
        });
        if queued.is_empty() {
            return false;
        }
        let messages = queued
            .iter()
            .map(|message| (mahcode_core::MessageId::new(), message.content.clone()))
            .collect::<Vec<_>>();
        self.local_turn_message_id = messages.last().map(|(id, _)| *id);
        for (id, _) in &messages {
            self.sent_user_message_ids.insert(*id);
        }
        let batch_id = mahcode_core::MessageId::new();
        for message in &queued {
            if let Some(pos) = self.transcript.items.iter().position(|item| {
                matches!(item, TranscriptItem::QueuedUser { id: queued_id, .. } if *queued_id == message.id)
            }) {
                self.transcript.items[pos] = TranscriptItem::User(message.content.clone());
            }
        }
        ws_sender.send(WsCommand::SendMessages {
            session_id,
            batch_id,
            messages,
            model: self.active_model.clone(),
        });
        self.mark_local_parent_turn();
        self.is_running = true;
        true
    }

    /// Recreate locally pending cards after loading a session's persisted transcript.
    pub fn restore_queued_transcript(&mut self, session_id: SessionId) {
        for steer in self
            .steering_messages
            .iter()
            .filter(|steer| steer.session_id == session_id)
        {
            if !self.transcript.items.iter().any(
                |item| matches!(item, TranscriptItem::SteeringUser { id, .. } if *id == steer.id),
            ) {
                self.transcript.push(TranscriptItem::SteeringUser {
                    text: steer.content.clone(),
                    id: steer.id,
                    accepted: false,
                });
            }
        }
        for message in self
            .queued_messages
            .iter()
            .filter(|message| message.session_id == session_id)
        {
            let already_visible = self.transcript.items.iter().any(
                |item| matches!(item, TranscriptItem::QueuedUser { id, .. } if *id == message.id),
            );
            if !already_visible {
                self.transcript.push(TranscriptItem::QueuedUser {
                    text: message.content.clone(),
                    id: message.id,
                });
            }
        }
    }
}
