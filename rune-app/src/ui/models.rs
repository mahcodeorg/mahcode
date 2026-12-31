//! The open chat's model: the picker's side of the app and favourites. The question a switch can
//! put before the next message is in `model_switch.rs`.

use rune::Tx;

use super::kit::picker;
use super::state::{Request, State};
use crate::model::picker::{Catalog, base_id};

/// What the picker offers for `value`.
pub(super) fn picker_data<'a>(s: &'a State, value: Option<&'a str>) -> picker::Data<'a> {
    picker::Data {
        catalog: Catalog {
            models: &s.choices,
            favorites: s.favorites.as_deref(),
            engines: &s.engines,
        },
        value,
    }
}

fn open_data(s: &State) -> picker::Data<'_> {
    let value = if s.new_session_target().is_some() {
        s.draft_model_ref()
    } else {
        s.chat_id().and_then(|id| s.session_model_ref(&id))
    };
    picker_data(s, value)
}

pub(super) fn picker_host() -> picker::Host<State> {
    picker::Host {
        state: |s| &mut s.picker,
        data: open_data,
        change: |s, id, _| s.change_model(id),
        favorite: State::toggle_favorite,
    }
}

impl State {
    pub fn open_picker(&mut self, tx: &mut Tx) {
        if self.new_session_target().is_none() {
            let Some(id) = self.chat_id() else {
                return;
            };
            if self.session_private(&id) || self.input_blocked(&id) {
                return;
            }
        }
        // What is pinned and signed in may have changed elsewhere.
        self.ask(Request::Favorites);
        self.ask(Request::Engines);
        picker::open(self, picker_host(), "model", tx);
    }

    /// Saves the choice at once, as the web does.
    /// In a managed/standalone session, changes THAT session's model, never the bot's.
    pub fn change_model(&mut self, model: String) {
        if self.new_session_target().is_some() {
            self.pick_draft_model(model);
            return;
        }
        let Some(session_id) = self.chat_id() else {
            return;
        };
        if self.input_blocked(&session_id) {
            return;
        }
        let (previous, bot_changed) = if self.managed_session_id().is_some() {
            let Some(session) = self.overview.store.session_mut(&session_id) else {
                return;
            };
            if session.selected_model.as_deref() == Some(model.as_str()) {
                return;
            }
            (session.selected_model.replace(model.clone()), None)
        } else {
            let Some(id) = self.selected_bot_id().map(str::to_owned) else {
                return;
            };
            let Some(bot) = self.bots.iter_mut().find(|b| b.id == id) else {
                return;
            };
            if bot.selected_model.as_deref() == Some(model.as_str()) {
                return;
            }
            (bot.selected_model.replace(model.clone()), Some(id))
        };
        if let Some(bot_id) = bot_changed {
            self.quota_model_changed(&bot_id, previous.as_deref());
        }
        self.last_model = Some(model.clone());
        self.save();
        // A question about the model just left, or its answer, no longer applies.
        self.drop_switch(&session_id);
        self.ask(Request::SetModel {
            session_id,
            model,
            previous,
            strategy: None,
        });
    }

    pub(super) fn model_set(
        &mut self,
        session_id: &str,
        model: &str,
        previous: Option<String>,
        strategy: Option<&'static str>,
        result: Result<(), String>,
    ) {
        if strategy.is_some() {
            self.switch_saved(session_id, model, result);
            return;
        }
        match result {
            Ok(()) => {}
            Err(error) => {
                // A later pick owns the value now: only undo what this request set.
                let mut rolled_back_bot = None;
                if let Some(bot) = self.bots.iter_mut().find(|b| b.session_id == session_id) {
                    if bot.selected_model.as_deref() == Some(model) {
                        bot.selected_model = previous;
                        rolled_back_bot = Some(bot.id.clone());
                    }
                } else if let Some(session) = self.overview.store.session_mut(session_id)
                    && session.selected_model.as_deref() == Some(model)
                {
                    session.selected_model = previous;
                }
                if let Some(bot_id) = rolled_back_bot {
                    self.quota_model_changed(&bot_id, Some(model));
                }
                if let Some(chat) = self.chats.get_mut(session_id) {
                    chat.failure = Some(format!("Could not change the model: {error}"));
                }
            }
        }
    }

    pub fn toggle_favorite(&mut self, id: &str) {
        let Some(previous) = self.favorites.clone() else {
            return;
        };
        let id = base_id(id).to_owned();
        let mut ids = previous.clone();
        match ids.iter().position(|x| *x == id) {
            Some(at) => {
                ids.remove(at);
            }
            None => ids.push(id),
        }
        self.favorites = Some(ids.clone());
        self.ask(Request::SetFavorites { ids, previous });
    }

    pub(super) fn favorites_saved(&mut self, previous: Vec<String>, result: Result<(), String>) {
        if let Err(error) = result {
            self.favorites = Some(previous);
            if let Some(chat) = self.chat_id().and_then(|id| self.chats.get_mut(&id)) {
                chat.failure = Some(format!("Could not save the favorite models: {error}"));
            }
        }
    }
}
