//! What the person does with messages: send, try again, take back, stop; and reading.

use super::state::{Request, State};
use crate::model::outbox::{Outgoing, SendState};
use crate::model::wire::Command;
use rune::{ScrollPos, ScrollSource, Tx};

pub(super) const LOCKED_SEND: &str = "Message not sent because this session is locked.";

const OFFLINE: &str = "Not connected to mahcode";

impl State {
    /// Sends the open chat's draft. The message stays in the outbox until the daemon has it.
    pub fn send(&mut self) {
        let mut text = self.draft.text.trim().to_owned();
        let Some(session_id) = self.chat_id() else {
            return;
        };
        let mut has_attachments = !self.attachments_of(&session_id).is_empty();
        if (text.is_empty() && !has_attachments)
            || self.session_private(&session_id)
            || self.input_blocked(&session_id)
            || self.session_locked(&session_id)
            || self.checking(&session_id)
            || self.submitting(&session_id)
            || self.has_preparing_attachments(&session_id)
        {
            return;
        }
        // Sending again with the question open: the held message rejoins the box, ahead of what
        // was typed since, and the daemon is asked again about all of it.
        if self.chat().is_some_and(|c| c.switch.is_some()) {
            self.drop_switch(&session_id);
            text = self.draft.text.trim().to_owned();
            has_attachments = !self.attachments_of(&session_id).is_empty();
        }
        if has_attachments {
            self.start_send_with_attachments(&session_id, text);
            return;
        }
        let steer = self.running(&session_id);
        self.dispatch_message(&session_id, text.clone(), &text, steer);
    }

    pub(crate) fn dispatch_message(
        &mut self,
        session_id: &str,
        text: String,
        sent_text: &str,
        steer: bool,
    ) -> String {
        let message = Outgoing {
            id: uuid::Uuid::new_v4().to_string(),
            steer,
            session_id: session_id.to_owned(),
            text,
            created_at: chrono::Utc::now().to_rfc3339(),
            state: SendState::Sending,
        };
        let id = message.id.clone();
        self.outbox.items.push(message);
        if self.chat_id().as_deref() == Some(session_id) {
            if self.draft.text.trim() == sent_text {
                self.draft.clear();
            }
        } else if self
            .drafts
            .get(session_id)
            .is_some_and(|d| d.trim() == sent_text)
        {
            self.drafts.remove(session_id);
        }
        let is_open = self.chat_id().as_deref() == Some(session_id);
        if let Some(chat) = self.chats.get_mut(session_id) {
            chat.failure = None;
            chat.clear_question();
            if is_open {
                chat.mark_entering(&id);
            }
        }
        self.start(&id);
        id
    }

    /// Sends the draft and shows the end of the chat, where it lands.
    pub fn send_and_follow(&mut self, tx: &mut rune::Tx) {
        if let Some(session_id) = self.chat_id() {
            // The send before this one is not through yet: the text stays.
            if self.checking(&session_id)
                || self.submitting(&session_id)
                || self.session_locked(&session_id)
            {
                return;
            }
            let trimmed = self.draft.text.trim().to_owned();
            let has_attachments = !self.attachments_of(&session_id).is_empty();
            if !trimmed.is_empty()
                && !self.session_private(&session_id)
                && !self.input_blocked(&session_id)
            {
                super::composer_menu::history::push(self, &session_id, &trimmed);
            }
            if !has_attachments
                && !self.session_private(&session_id)
                && !self.input_blocked(&session_id)
                && super::composer_menu::commands::handle_submit(self, &trimmed, tx)
            {
                return;
            }
        }
        let had_pending = self
            .chat_id()
            .is_some_and(|sid| self.has_pending_send(&sid));
        // Not the count: sending with the question open takes one message out and puts one in.
        let last = self.outbox.items.last().map(|m| m.id.clone());
        self.send();
        let newest = self.outbox.items.last().map(|m| &m.id);
        if newest.is_some() && newest != last.as_ref() {
            // Return and the button ask for an animated change: the box would shrink on a
            // spring, dragging the chat down against the entrance of the new message, and its
            // bubble would fade in a second time. The entrance is the only motion.
            if self.app_prefs.message_animations {
                tx.instant();
            }
            self.follow(tx);
        } else if !had_pending
            && let Some(sid) = self.chat_id()
            && let Some(pending) = self.pending_send.get_mut(&sid)
        {
            pending.follow = true;
        }
    }

    /// Takes the open chat to its end.
    pub fn follow(&mut self, tx: &mut rune::Tx) {
        if let Some(session_id) = self.chat_id() {
            tx.scroll_to_bottom_instant(format!("chat-{session_id}"));
            if let Some(chat) = self.chats.get_mut(&session_id) {
                chat.unseen = false;
            }
        }
    }

    /// Sends an outbox message. With a chosen model it first asks whether the switch needs an
    /// answer, as the web does, into a running turn too.
    fn start(&mut self, id: &str) {
        let online = self.online && self.link.is_some();
        let Some(session_id) = self.outbox.get(id).map(|m| m.session_id.clone()) else {
            return;
        };
        if self.session_locked(&session_id) {
            self.dispatch(id);
            return;
        }
        let model = self.session_model(&session_id);
        let fresh = self.take_fresh(&session_id);
        let (Some(model), true, false) = (model, online, fresh) else {
            self.dispatch(id);
            return;
        };
        if let Some(message) = self.outbox.get_mut(id) {
            message.state = SendState::Sending;
        }
        self.previewing.insert(id.to_owned(), model.clone());
        self.ask(Request::Preview {
            session_id: session_id.clone(),
            message_id: id.to_owned(),
            model,
        });
        self.rebuild(&session_id);
        self.save();
    }

    /// Puts an outbox message on the wire, or says why it cannot go.
    pub(super) fn dispatch(&mut self, id: &str) {
        let online = self.online && self.link.is_some();
        let locked = self
            .outbox
            .get(id)
            .is_some_and(|m| self.session_locked(&m.session_id));
        self.previewing.remove(id);
        self.forget_held(id);
        let Some(message) = self.outbox.get_mut(id) else {
            return;
        };
        message.state = if locked {
            SendState::Failed(LOCKED_SEND.into())
        } else if online {
            SendState::Sending
        } else {
            SendState::Failed(OFFLINE.into())
        };
        let (command, session_id) = (message.command(), message.session_id.clone());
        if let (true, Some(link)) = (online && !locked, &self.link) {
            link(command);
        }
        self.rebuild(&session_id);
        self.save();
    }

    /// Offers a failed message again under the same id, so the daemon stores it once.
    pub fn resend(&mut self, id: &str) {
        let Some(session_id) = self.outbox.get(id).map(|m| m.session_id.clone()) else {
            return;
        };
        if self.session_locked(&session_id) {
            self.dispatch(id);
            return;
        }
        if self.checking(&session_id)
            || self.submitting(&session_id)
            || self.has_pending_send(&session_id)
        {
            return;
        }
        if let Some(message) = self.outbox.get_mut(id) {
            // As a plain message: the daemon drops an id it already holds.
            message.steer = false;
            self.start(id);
        }
    }

    /// Takes an unsent or waiting message back into the composer.
    pub fn take_back(&mut self, id: &str) {
        let Some(session_id) = self.chat_id() else {
            return;
        };
        if self.input_blocked(&session_id) {
            return;
        }
        self.forget_held(id);
        let mine = self.outbox.take(id).map(|m| m.text);
        let theirs = self.chats.get_mut(&session_id).and_then(|chat| {
            let at = chat.waiting.iter().position(|m| m.id == id)?;
            Some(chat.waiting.remove(at).content)
        });
        if theirs.is_some()
            && let Some(link) = &self.link
        {
            link(Command::RemoveWaiting {
                session_id: session_id.clone(),
                message_id: id.to_owned(),
            });
        }
        if let Some(text) = mine.or(theirs) {
            let draft = &self.draft.text;
            let joined = if draft.trim().is_empty() {
                text
            } else {
                format!("{draft}\n{text}")
            };
            self.draft = rune::TextEdit::new(joined);
        }
        self.rebuild(&session_id);
        self.save();
    }

    /// Removes an unsent or waiting message without putting it back in the composer.
    pub fn remove_waiting(&mut self, id: &str) {
        let Some(session_id) = self.chat_id() else {
            return;
        };
        if self.input_blocked(&session_id) {
            return;
        }
        self.forget_held(id);
        let mine = self.outbox.take(id).is_some();
        let theirs = self.chats.get_mut(&session_id).is_some_and(|chat| {
            let Some(at) = chat.waiting.iter().position(|m| m.id == id) else {
                return false;
            };
            chat.waiting.remove(at);
            true
        });
        if theirs && let Some(link) = &self.link {
            link(Command::RemoveWaiting {
                session_id: session_id.clone(),
                message_id: id.to_owned(),
            });
        }
        if mine || theirs {
            self.rebuild(&session_id);
            self.save();
        }
    }

    /// Interrupts the running work so a waiting message is taken at once.
    pub fn force_send(&mut self, id: &str) {
        if let (Some(session_id), Some(link)) = (self.chat_id(), &self.link)
            && !self.input_blocked(&session_id)
        {
            link(Command::ForceSteer {
                session_id,
                steer_id: id.to_owned(),
            });
        }
    }

    /// Sends what a finished turn left unsent, once its bot is idle.
    pub(super) fn send_queued(&mut self) {
        if !self.online {
            return;
        }
        let due = self.outbox.items.iter().find(|m| {
            m.state == SendState::Queued
                && (self.session_locked(&m.session_id) || !self.running(&m.session_id))
        });
        if let Some(id) = due.map(|m| m.id.clone()) {
            if let Some(message) = self.outbox.get_mut(&id) {
                message.steer = false;
            }
            // The daemon had it already: nothing is asked a second time.
            self.dispatch(&id);
        }
    }

    /// A combine started elsewhere can lock a session with work still in flight.
    pub(super) fn stop_sends_for_combine(&mut self, session_id: &str) {
        self.stop_locked_upload(session_id);
        // Restore a checked or held submission and its original files to its own draft.
        self.drop_switch(session_id);
        let mut changed = false;
        for message in &mut self.outbox.items {
            if message.session_id == session_id
                && matches!(
                    message.state,
                    SendState::Sending | SendState::Queued | SendState::Steering
                )
            {
                message.state = SendState::Failed(LOCKED_SEND.into());
                changed = true;
            }
        }
        if changed {
            self.rebuild(session_id);
            self.save();
        }
    }

    /// Stops the open session's turn.
    pub fn stop(&mut self) {
        let Some(session_id) = self.chat_id() else {
            return;
        };
        if self.input_blocked(&session_id) || self.session_locked(&session_id) {
            return;
        }
        let (Some(link), true) = (&self.link, self.online) else {
            return;
        };
        link(Command::Cancel {
            session_id: session_id.clone(),
        });
        if let Some(chat) = self.chats.get_mut(&session_id) {
            chat.stopping = true;
        }
    }

    pub(super) fn mark_read(&mut self, session_id: &str) {
        // Behind the Automations or Memories page, or the first-start guide, nobody sees it.
        if !self.marks_read
            || !self.focused
            || !self.transcript_visible(false)
            || self.onboarding.open
            || self.combine.dialog.is_some()
        {
            return;
        }
        if let Some(bot) = self.bots.iter_mut().find(|b| b.session_id == session_id) {
            bot.unread = false;
            self.ask(Request::MarkRead {
                session_id: session_id.to_owned(),
            });
        }
    }

    pub(super) fn mark_read_if_unread(&mut self) {
        if self.managed_session_id().is_none()
            && let Some(bot) = self.bot()
            && bot.unread
            && !bot.private
        {
            let session_id = bot.session_id.clone();
            self.mark_read(&session_id);
        }
    }

    /// Something new arrived in a chat: if the person is looking at it, it is read.
    pub(super) fn mark_read_if_open(&mut self, session_id: &str) {
        if self.chat_id().as_deref() == Some(session_id) {
            self.mark_read(session_id);
        }
    }

    /// The window got or lost focus.
    pub fn set_focused(&mut self, focused: bool) {
        self.focused = focused;
        if let Some(worker) = &self.probe_worker {
            worker.set_focused(focused);
        }
        if focused {
            self.mark_read_if_unread();
            self.status_bar_refocused();
        }
    }

    /// The chat's view moved. Any scroll up by the reader stops it following its end, as in the
    /// web app; Rune follows again once they are back within 16 px of it.
    pub(super) fn reader_scrolled(&mut self, session_id: &str, pos: ScrollPos, tx: &mut Tx) {
        let Some(chat) = self.chats.get_mut(session_id) else {
            return;
        };
        let before = std::mem::replace(&mut chat.scrolled_to, pos.offset[1]);
        let by_reader = matches!(pos.source, ScrollSource::Direct | ScrollSource::Momentum);
        if by_reader && pos.offset[1] < before && pos.max[1] - pos.offset[1] > 1.0 {
            tx.release_stick_bottom(format!("chat-{session_id}"));
        }
    }

    /// A chat's view reached or left its end.
    pub fn at_bottom(&mut self, session_id: &str, at_bottom: bool) {
        if let Some(chat) = self.chats.get_mut(session_id) {
            chat.at_bottom = at_bottom;
            chat.unseen &= !at_bottom;
        }
    }
}
