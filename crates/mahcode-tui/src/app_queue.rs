//! Queued-message management for [`App`].
//!
//! While a turn is running, messages typed into the input bar are queued
//! instead of being sent: they render immediately in the transcript with a
//! `[Queued]` badge and can be edited or cancelled before the active turn
//! completes. When the turn finishes, the next queued message is dispatched
//! automatically and the app stays running until the queue is drained.

use crate::app::app_modal::refresh_suggestions;
use crate::app::{App, STATUS_HINT_TTL};
use crate::{TranscriptItem, TuiWsSender, WsCommand};
use mahcode_core::SessionId;

/// A user message queued while the agent is busy.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QueuedMessage {
    pub id: usize,
    pub content: String,
}

impl App {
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
        let Some(queued) = self.queued_messages.first().cloned() else {
            return false;
        };
        self.queued_messages.remove(0);
        // The queued message card becomes an active user message once it is
        // dispatched: `[Queued]` → normal user card.
        if let Some(pos) = self.transcript.items.iter().position(|item| {
            matches!(item, TranscriptItem::QueuedUser { id: queued_id, .. } if *queued_id == queued.id)
        }) {
            self.transcript.items[pos] = TranscriptItem::User(queued.content.clone());
        }
        let session_id = self.active_session_id.unwrap_or_else(SessionId::new);
        ws_sender.send(WsCommand::SendMessage {
            session_id,
            content: queued.content,
            message_id: None,
            model: self.active_model.clone(),
        });
        self.is_running = true;
        true
    }
}
