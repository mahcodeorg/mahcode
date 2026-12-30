//! The open chat's model: the picker's side of the app, favourites, and the question a switch
//! can put before the next message.

use rune::{El, Tx};

use super::Theme;
use super::kit::{self, picker};
use super::state::{Chat, Request, State, Switch};
use crate::model::outbox::SendState;
use crate::model::picker::{Catalog, base_id};
use crate::model::types::SwitchPreview;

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

/// The question above the composer.
pub(super) fn switch_card(switch: &Switch, theme: &Theme) -> El {
    let p = &switch.preview;
    let as_is = if p.omitted == 0 {
        "Sends the whole conversation. Replies may be slower and cost more.".to_owned()
    } else {
        let older = if p.omitted == 1 {
            "1 older message is".to_owned()
        } else {
            format!("{} older messages are", p.omitted)
        };
        format!(
            "Sends the newest {} of {} messages. {older} left out.",
            p.carried, p.messages
        )
    };
    let summary = if p.summary_available {
        "A short summary of earlier messages, plus the latest ones. Takes a moment."
    } else {
        "Choose a utility model in Settings to get a summary."
    };
    // Without the id the daemon adds in brackets.
    let name = p
        .model_label
        .split_once(" (")
        .filter(|(_, rest)| rest.contains('/'))
        .map_or(p.model_label.as_str(), |(name, _)| name);
    kit::choice_card(
        theme,
        kit::Choices {
            key: "switch",
            title: &format!("Switch to {name}"),
            question: "This chat is long. What should the new model get?",
            options: [
                kit::Choice {
                    title: "Summarize",
                    text: summary,
                    chosen: switch.summarize,
                    enabled: p.summary_available,
                },
                kit::Choice {
                    title: "Continue as is",
                    text: &as_is,
                    chosen: !switch.summarize,
                    enabled: true,
                },
            ],
            error: switch.error.as_deref(),
            confirm: if switch.submitting {
                "Sending…"
            } else {
                "Send"
            },
            busy: switch.submitting,
        },
        |s: &mut State, index, _| s.pick_strategy(index == 0),
        |s: &mut State, tx| s.confirm_switch(tx),
        |s: &mut State, _| s.cancel_switch(),
    )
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
        // A question about the model just left no longer applies.
        self.cancel_switch();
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
        match (result, strategy) {
            (Ok(()), None) => {}
            (Ok(()), Some(_)) => {
                let held = self
                    .chats
                    .get_mut(session_id)
                    .and_then(|chat| chat.switch.take());
                if let Some(held) = held {
                    self.dispatch(&held.message_id);
                }
            }
            (Err(error), None) => {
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
            (Err(error), Some(_)) => {
                if let Some(switch) = self
                    .chats
                    .get_mut(session_id)
                    .and_then(|chat| chat.switch.as_mut())
                {
                    switch.submitting = false;
                    switch.error = Some(error);
                }
            }
        }
    }

    /// The daemon's word on a message that waited for it. A failed check does not stop it.
    pub(super) fn previewed(
        &mut self,
        session_id: &str,
        message_id: &str,
        preview: Result<SwitchPreview, String>,
    ) {
        // Taken back, or already failed, in the meantime.
        if !self
            .outbox
            .get(message_id)
            .is_some_and(|m| m.state == SendState::Sending)
        {
            return;
        }
        let question = preview.ok().filter(|p| p.required);
        let Some((preview, chat)) = question.zip(self.chats.get_mut(session_id)) else {
            self.dispatch(message_id);
            return;
        };
        chat.switch = Some(Switch {
            message_id: message_id.to_owned(),
            summarize: preview.summary_available,
            preview,
            submitting: false,
            error: None,
        });
        if let Some(message) = self.outbox.get_mut(message_id) {
            message.state = SendState::Held;
        }
        self.rebuild(session_id);
        self.save();
    }

    /// The open chat.
    fn open_chat(&mut self) -> Option<&mut Chat> {
        let id = self.chat_id()?;
        self.chats.get_mut(&id)
    }

    pub fn pick_strategy(&mut self, summarize: bool) {
        if let Some(switch) = self.open_chat().and_then(|c| c.switch.as_mut())
            && !switch.submitting
        {
            switch.summarize = summarize && switch.preview.summary_available;
        }
    }

    pub fn confirm_switch(&mut self, tx: &mut Tx) {
        let Some(session_id) = self.chat_id() else {
            return;
        };
        let Some(model) = self.session_model(&session_id) else {
            return;
        };
        let Some(switch) = self.open_chat().and_then(|c| c.switch.as_mut()) else {
            return;
        };
        if switch.submitting {
            return;
        }
        switch.submitting = true;
        switch.error = None;
        let strategy = if switch.summarize {
            "summarize"
        } else {
            "as_is"
        };
        self.ask(Request::SetModel {
            session_id,
            previous: Some(model.clone()),
            model,
            strategy: Some(strategy),
        });
        self.follow(tx);
    }

    /// Puts the held message back into the box.
    pub fn cancel_switch(&mut self) {
        let held = self
            .open_chat()
            .filter(|c| c.switch.as_ref().is_some_and(|s| !s.submitting))
            .and_then(|c| c.switch.take());
        if let Some(held) = held {
            self.take_back(&held.message_id);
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
