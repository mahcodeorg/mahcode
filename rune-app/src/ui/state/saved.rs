//! Saving and restoring what survives a restart: drafts, the outbox, app preferences.

use super::*;
use crate::model::outbox::SendState;

impl State {
    pub fn restore(&mut self, saved: Saved) {
        self.drafts = saved.drafts.into_iter().collect();
        self.new_sessions.restore_texts(&mut self.drafts);
        self.last_model = saved.last_model;
        self.outbox.items = saved.outbox;
        // A question does not outlive the app: its message waits in the box instead.
        self.outbox.items.retain(|m| {
            let held = m.state == SendState::Held;
            if held {
                let draft = self.drafts.entry(m.session_id.clone()).or_default();
                if !draft.is_empty() {
                    draft.push('\n');
                }
                draft.push_str(&m.text);
            }
            !held
        });
        self.app_prefs = saved.prefs;
        self.dark = self.app_prefs.theme.as_dark();
        super::app_settings::panels::sync_right_panel(&self.app_prefs, &mut self.overview);
    }

    pub(in crate::ui) fn saved_snapshot(&self) -> Saved {
        let mut saved = Saved {
            drafts: self.drafts.clone().into_iter().collect(),
            outbox: self.outbox.items.clone(),
            prefs: self.app_prefs.clone(),
            last_model: self.last_model.clone(),
        };
        if let Some(session_id) = self.chat_id() {
            saved.drafts.insert(session_id, self.draft.text.clone());
        }
        saved.drafts.extend(self.new_sessions.saved_texts());
        saved.drafts.retain(|_, text| !text.is_empty());
        saved
    }

    pub(in crate::ui) fn save(&self) {
        if !self.persists {
            return;
        }
        self.ask(Request::Save(self.saved_snapshot()));
    }

    pub fn restore_history(&mut self, history: crate::model::prompt_history::HistoryStore) {
        self.composer_menu.prompt_history = history;
    }

    pub(in crate::ui) fn save_history(&self) {
        if !self.persists {
            return;
        }
        self.ask(Request::SaveHistory(
            self.composer_menu.prompt_history.clone(),
        ));
    }
}
