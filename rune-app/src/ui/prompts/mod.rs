//! Interactive question and permission prompt cards, matching `Prompts.tsx`.

mod permission;
mod question;

use rune::{El, ScrollSpec, col};

use super::state::State;
use super::{Theme, kit::space};
use crate::model::answer::{compose_answer, initial_selected, toggle_option};
use crate::model::wire::{Command, PermissionDecision};

pub(super) fn cards(s: &State, session_id: &str, theme: &Theme, narrow: bool) -> Option<El> {
    let chat = s.chats.get(session_id)?;
    let count = chat.permissions.len() + usize::from(chat.question.is_some());
    let mut out = Vec::with_capacity(count);
    for prompt in &chat.permissions {
        out.push(permission::card(
            session_id,
            prompt,
            theme,
            narrow,
            count > 1,
            s.session_locked(session_id) || s.session_locked(&prompt.session_id),
        ));
    }
    if let Some(q) = &chat.question {
        out.push(question::card(
            session_id,
            q,
            chat.question_draft
                .as_ref()
                .filter(|d| d.call_id == q.call_id),
            theme,
            narrow,
            s.session_locked(session_id),
        ));
    }
    match out.len() {
        0 => None,
        1 => out.pop(),
        _ => {
            let max_h = if narrow {
                if theme.insets.keyboard > 0.0 {
                    220.0
                } else {
                    380.0
                }
            } else {
                460.0
            };
            Some(
                col()
                    .key("prompt-stack")
                    .w_full()
                    .max_h(max_h)
                    .scroll(ScrollSpec::default())
                    .gap(space::S)
                    .children(out),
            )
        }
    }
}

impl State {
    pub(in crate::ui) fn observe_session_attention(
        &mut self,
        sessions: &[crate::model::overview::types::Session],
        started: std::time::Instant,
    ) {
        for session in sessions {
            if !self.known_bot_sessions.contains(&session.id)
                && let Some(chat) = self.chats.get_mut(&session.id)
            {
                chat.observe_attention(started, session.attention().is_some());
            }
        }
    }

    /// Routes a text edit to its original draft, even if an old field still has focus.
    #[doc(hidden)]
    pub fn question_edit(&mut self, session_id: &str, call_id: &str) -> &mut rune::TextEdit {
        if let Some(chat) = self.chats.get_mut(session_id)
            && chat.question.as_ref().is_some_and(|q| q.call_id == call_id)
            && let Some(draft) = chat
                .question_draft
                .as_mut()
                .filter(|d| d.call_id == call_id)
        {
            return &mut draft.free_text;
        }
        &mut self.stale_question_edit
    }

    /// Toggles an option in the current question draft for `session_id` if `call_id` still matches.
    pub fn toggle_question_option(&mut self, session_id: &str, call_id: &str, index: usize) {
        if self.session_locked(session_id) {
            return;
        }
        let Some(chat) = self.chats.get_mut(session_id) else {
            return;
        };
        let Some(q) = chat.question.as_ref() else {
            return;
        };
        if q.call_id != call_id {
            return;
        }
        let draft = chat.question_draft.get_or_insert_with(|| {
            let selected = initial_selected(&q.options, q.multi);
            super::state::QuestionDraft {
                call_id: q.call_id.clone(),
                selected,
                free_text: rune::TextEdit::default(),
            }
        });
        if draft.call_id != q.call_id {
            draft.call_id = q.call_id.clone();
            draft.selected = initial_selected(&q.options, q.multi);
            draft.free_text.clear();
        }
        toggle_option(&mut draft.selected, index, q.multi);
    }

    /// Sends the composed answer for `session_id`'s pending question if `call_id` matches.
    /// Keeps the card and draft if offline; clears them only when sent.
    pub fn answer_question(&mut self, session_id: &str, call_id: &str) {
        if self.session_locked(session_id) {
            return;
        }
        let Some(chat) = self.chats.get_mut(session_id) else {
            return;
        };
        if chat.prompt_blocked(false) {
            return;
        }
        let Some(q) = chat.question.as_mut() else {
            return;
        };
        if q.call_id != call_id {
            return;
        }
        let (selected, free_text) = match chat.question_draft.as_ref() {
            Some(d) if d.call_id == q.call_id => (d.selected.clone(), d.free_text.text.as_str()),
            _ => (initial_selected(&q.options, q.multi), ""),
        };
        let answer = compose_answer(&q.options, &selected, free_text);
        if answer.trim().is_empty() {
            return;
        }
        if !self.online || self.link.is_none() {
            q.offline_error = true;
            return;
        }
        let message_id = q.message_id.clone();
        let call_id = q.call_id.clone();
        chat.question = None;
        chat.question_draft = None;
        chat.suppress_attention();
        chat.prompt_changed(true);
        chat.awaiting_status = Some(None);
        if let Some(link) = &self.link {
            link(Command::AnswerQuestion {
                session_id: session_id.to_owned(),
                message_id,
                call_id,
                answer,
            });
        }
    }

    /// Sends a decision for `request_id` using the request's own `session_id`.
    /// Keeps the card if offline; removes it from all chats only when sent.
    pub fn answer_permission(
        &mut self,
        session_id: &str,
        request_id: &str,
        decision: PermissionDecision,
    ) {
        let Some(chat) = self.chats.get(session_id) else {
            return;
        };
        if chat.prompt_blocked(decision == PermissionDecision::Deny) {
            return;
        }
        let prompt = chat.permissions.iter().find(|p| p.request_id == request_id);
        let Some(prompt) = prompt else {
            return;
        };
        let owner_session = prompt.session_id.clone();
        if self.session_locked(session_id) || self.session_locked(&owner_session) {
            return;
        }
        if !self.online || self.link.is_none() {
            for chat in self.chats.values_mut() {
                for p in &mut chat.permissions {
                    if p.request_id == request_id {
                        p.offline_error = true;
                    }
                }
            }
            return;
        }
        for chat in self.chats.values_mut() {
            let before = chat.permissions.len();
            chat.permissions.retain(|p| p.request_id != request_id);
            if chat.permissions.len() != before {
                chat.suppress_attention();
                chat.prompt_changed(true);
            }
        }
        if let Some(link) = &self.link {
            link(Command::AnswerPermission {
                session_id: owner_session,
                request_id: request_id.to_owned(),
                decision,
            });
        }
    }
}
