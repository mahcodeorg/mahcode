//! Interactive question and permission prompt cards, matching `Prompts.tsx`.

mod permission;
mod question;

use rune::El;

use super::Theme;
use super::state::State;
use crate::model::answer::{compose_answer, initial_selected, toggle_option};
use crate::model::wire::{Command, PermissionDecision};

pub(super) fn cards(s: &State, session_id: &str, theme: &Theme, narrow: bool) -> Vec<El> {
    let Some(chat) = s.chats.get(session_id) else {
        return Vec::new();
    };
    let mut out = Vec::with_capacity(chat.permissions.len() + usize::from(chat.question.is_some()));
    for prompt in &chat.permissions {
        out.push(permission::card(prompt, theme, narrow));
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
        ));
    }
    out
}

impl State {
    /// Toggles an option in the current question draft for `session_id`.
    pub fn toggle_question_option(&mut self, session_id: &str, index: usize) {
        let Some(chat) = self.chats.get_mut(session_id) else {
            return;
        };
        let Some(q) = chat.question.as_ref() else {
            return;
        };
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

    /// Sends the composed answer for `session_id`'s pending question.
    /// Keeps the card and draft if offline; clears them only when sent.
    pub fn answer_question(&mut self, session_id: &str) {
        let Some(chat) = self.chats.get_mut(session_id) else {
            return;
        };
        let Some(q) = chat.question.as_mut() else {
            return;
        };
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
    pub fn answer_permission(&mut self, request_id: &str, decision: PermissionDecision) {
        let prompt = self
            .chats
            .values()
            .flat_map(|c| &c.permissions)
            .find(|p| p.request_id == request_id)
            .cloned();
        let Some(prompt) = prompt else {
            return;
        };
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
            chat.permissions.retain(|p| p.request_id != request_id);
        }
        if let Some(link) = &self.link {
            link(Command::AnswerPermission {
                session_id: prompt.session_id,
                request_id: prompt.request_id,
                decision,
            });
        }
    }
}
