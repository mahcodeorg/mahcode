//! Changing the model in mid-chat (`MigrationBanner.tsx`, `useModelSwitch.ts`): the question a
//! long chat puts before the next message, the message it holds meanwhile, and the quiet line
//! while the earlier conversation is summarized.

use rune::{El, Tx, col, row, text};

use super::kit::{self, Tone, size, space};
use super::state::{Chat, Request, State, Switch};
use super::{NARROW, Theme};
use crate::model::app_prefs::SettingsSection;
use crate::model::compaction::MigrationRecord;
use crate::model::outbox::SendState;
use crate::model::types::SwitchPreview;

/// The daemon's headline, until it has said it itself.
const HEADLINE: &str = "Summarizing the earlier conversation…";
const SUMMARY_RETRY_SECS: f64 = 5.0;

/// The model's name without the id the daemon adds in brackets, at the end only.
fn model_name(label: &str) -> &str {
    label
        .rsplit_once(" (")
        .filter(|(_, rest)| {
            rest.strip_suffix(')').is_some_and(|id| {
                id.contains('/') && !id.contains(|c: char| c.is_whitespace() || "()".contains(c))
            })
        })
        .map_or(label, |(name, _)| name)
}

/// The question above the composer.
pub(super) fn switch_card(switch: &Switch, theme: &Theme, narrow: bool) -> El {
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
    let name = model_name(&p.model_label);
    kit::choice_card(
        theme,
        kit::Choices {
            key: "switch",
            title: &format!("Switch to {name}"),
            question: "This chat is long. What should the new model get?",
            options: [
                kit::Choice {
                    title: "Summarize",
                    badge: p.summary_available.then_some("Recommended"),
                    text: "A short summary of earlier messages, plus the latest ones. \
                           Takes a moment.",
                    chosen: switch.summarize,
                    enabled: p.summary_available,
                },
                kit::Choice {
                    title: "Continue as is",
                    badge: None,
                    text: &as_is,
                    chosen: !switch.summarize,
                    enabled: true,
                },
            ],
            side_by_side: !narrow,
            hint: (!p.summary_available).then_some(kit::Hint {
                text: "Choose a utility model first to get a summary.",
                link: "Open Settings",
                open: |s: &mut State, _| s.open_app_settings(Some(SettingsSection::Utility)),
            }),
            error: switch.error.as_deref(),
            confirm: if switch.submitting {
                "Sending…"
            } else {
                "Send"
            },
            busy: switch.submitting,
            touch: narrow,
        },
        |s: &mut State, index, _| s.pick_strategy(index == 0),
        |s: &mut State, tx| s.confirm_switch(tx),
        |s: &mut State, tx| {
            s.cancel_switch();
            tx.focus("draft", tx.by_keys());
        },
    )
}

/// The quiet line while the summary is written. It locks nothing.
pub(super) fn summary_line(
    s: &State,
    session_id: &str,
    theme: &Theme,
    narrow: bool,
    reduced_motion: bool,
) -> El {
    let chat = s.chats.get(session_id);
    let headline = chat
        .and_then(|c| c.summary_headline.as_deref())
        .unwrap_or(HEADLINE);
    let elapsed_ms = chat
        .and_then(|c| c.summary_started_at_ms)
        .map(|ms| (chrono::Utc::now().timestamp_millis() - ms).max(0));
    let note = chat.map(|c| &c.summary_progress).and_then(|p| {
        if p.queued {
            Some(kit::WAITING_FOR_SLOT.to_owned())
        } else {
            p.retry
                .as_ref()
                .map(|r| kit::retry_text(r.attempt, r.max_retries, r.retry_in_seconds))
        }
    });
    let small = |s: String, color| text(s).font(theme.text(size::SMALL, 400.0)).color(color);
    let mut words = col().grow(1.0).shrink().min_w(0.0).child(
        row()
            .w_full()
            .gap(space::XS + 2.0)
            .center_y()
            .child(
                small(headline.to_owned(), theme.muted)
                    .wrap()
                    .shrink()
                    .min_w(0.0)
                    .role("status"),
            )
            .children(elapsed_ms.map(|ms| {
                small(format!("· {}", kit::format_duration(ms)), theme.faint)
                    .font_features([(*b"tnum", 1)])
                    .shrink_by(0.0)
            })),
    );
    if let Some(note) = note {
        words = words.child(small(note, theme.shades(Tone::Warn).ink).truncate());
    }
    let mut cancel = kit::link_button(theme, "summary-cancel", "Cancel", State::stop)
        .center()
        .shrink_by(0.0);
    if narrow {
        cancel = cancel.min_h(44.0).px(space::M);
    }
    row()
        .key("working-summarizing")
        .w_full()
        .gap(space::S)
        .center_y()
        .pt(space::S)
        .child(kit::spinner_ring(theme, 12.0, theme.accent, reduced_motion))
        .child(words)
        .child(cancel)
}

fn joined(first: &str, then: String) -> String {
    if first.trim().is_empty() {
        then
    } else if then.trim().is_empty() {
        first.to_owned()
    } else {
        format!("{first}\n{then}")
    }
}

impl State {
    /// Whether the session's earlier conversation is being summarized for a new model.
    fn summarizing(&self, session_id: &str) -> bool {
        self.bots
            .iter()
            .any(|b| b.session_id == session_id && b.summarizing)
            || self
                .overview
                .store
                .session(session_id)
                .is_some_and(|s| s.summarizing)
    }

    /// Whether a message of the session is still being checked with the daemon. Nothing else is
    /// sent meanwhile, as the web's composer waits for the send before it.
    pub(super) fn checking(&self, session_id: &str) -> bool {
        self.outbox
            .of(session_id)
            .any(|m| m.state == SendState::Sending && self.previewing.contains_key(&m.id))
    }

    /// Whether the choice of the session's open question is on its way.
    pub(super) fn submitting(&self, session_id: &str) -> bool {
        self.chats
            .get(session_id)
            .and_then(|c| c.switch.as_ref())
            .is_some_and(|s| s.submitting)
    }

    /// Lets go of the files held for a message that is not coming back to the box.
    pub(super) fn forget_held(&mut self, message_id: &str) {
        if let Some(held) = self.held_files.remove(message_id) {
            for item in held.items {
                self.composer_thumbs.evict(&item.id);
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
        // Dropped with its question, or already failed, in the meantime.
        let Some(model) = self.previewing.remove(message_id) else {
            return;
        };
        if !self
            .outbox
            .get(message_id)
            .is_some_and(|m| m.state == SendState::Sending)
        {
            return;
        }
        let Some(preview) = preview.ok().filter(|p| p.required) else {
            self.dispatch(message_id);
            return;
        };
        // Its files came in after the chat was left: nobody is there to ask.
        if self.chat_id().as_deref() != Some(session_id) || !self.chats.contains_key(session_id) {
            self.put_back(message_id);
            return;
        }
        // One question at a time: what an earlier one held goes back into the box.
        let earlier = self.chats.get_mut(session_id).and_then(|c| c.switch.take());
        if let Some(earlier) = earlier {
            self.put_back(&earlier.message_id);
        }
        let summarize = preview.summary_available;
        if let Some(chat) = self.chats.get_mut(session_id) {
            chat.switch = Some(Switch {
                message_id: message_id.to_owned(),
                model,
                summarize,
                preview,
                submitting: false,
                error: None,
            });
        }
        if let Some(message) = self.outbox.get_mut(message_id) {
            message.state = SendState::Held;
        }
        self.focus_question(summarize);
        self.rebuild(session_id);
        self.save();
    }

    /// The question takes the keyboard: it replaces what Enter was about to do.
    fn focus_question(&mut self, summarize: bool) {
        self.switch_focus = Some(format!("switch-{}", u8::from(!summarize)));
    }

    /// Takes the keyboard where the last change asked for, unless something lies over the chat.
    pub(super) fn poll_switch_focus(&mut self, tx: &mut Tx) -> bool {
        let Some(key) = self.switch_focus.take() else {
            return false;
        };
        // A phone's keyboard does not come up by itself.
        let typing = key == "draft" && self.drawer.window_width() < NARROW;
        if typing || self.overlay_open() {
            return false;
        }
        tx.focus_when_shown(key, false);
        true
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
        if self.session_locked(&session_id) {
            return;
        }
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
        let model = switch.model.clone();
        self.ask(Request::SetModel {
            session_id,
            previous: Some(model.clone()),
            model,
            strategy: Some(strategy),
        });
        self.follow(tx);
    }

    /// The choice was saved, or refused. Only the question that is still waiting for it moves.
    pub(super) fn switch_saved(
        &mut self,
        session_id: &str,
        model: &str,
        result: Result<(), String>,
    ) {
        let Some(chat) = self.chats.get_mut(session_id) else {
            return;
        };
        let Some(switch) = chat
            .switch
            .as_mut()
            .filter(|s| s.submitting && s.model == model)
        else {
            return;
        };
        match result {
            Ok(()) => {
                let id = switch.message_id.clone();
                chat.switch = None;
                self.dispatch(&id);
                self.switch_focus = Some("draft".to_owned());
            }
            Err(error) => {
                switch.submitting = false;
                switch.error = Some(if error.is_empty() {
                    "Failed to update session".to_owned()
                } else {
                    error
                });
                let summarize = switch.summarize;
                if self.chat_id().as_deref() == Some(session_id) {
                    self.focus_question(summarize);
                }
            }
        }
    }

    /// Cancel and Escape: the message goes back into the box. A choice on its way stays.
    pub fn cancel_switch(&mut self) {
        if let Some(id) = self.chat_id()
            && self
                .chats
                .get(&id)
                .and_then(|c| c.switch.as_ref())
                .is_some_and(|s| !s.submitting)
        {
            self.drop_switch(&id);
        }
    }

    /// Forgets the session's open question and every answer still on its way for it. What was
    /// held goes back into the session's box, unsent.
    pub(super) fn drop_switch(&mut self, session_id: &str) {
        let asked = self
            .chats
            .get_mut(session_id)
            .and_then(|c| c.switch.take())
            .map(|s| s.message_id);
        let waiting: Vec<String> = self
            .outbox
            .of(session_id)
            .filter(|m| self.previewing.contains_key(&m.id))
            .map(|m| m.id.clone())
            .collect();
        for id in asked.into_iter().chain(waiting) {
            self.put_back(&id);
        }
    }

    /// [`Self::drop_switch`] for every chat, before the connection goes.
    pub(super) fn drop_all_switches(&mut self) {
        let mut ids: Vec<String> = self
            .chats
            .iter()
            .filter(|(_, c)| c.switch.is_some())
            .map(|(id, _)| id.clone())
            .collect();
        ids.extend(
            self.previewing
                .keys()
                .filter_map(|id| self.outbox.get(id).map(|m| m.session_id.clone())),
        );
        for id in ids {
            self.drop_switch(&id);
        }
    }

    fn put_back(&mut self, message_id: &str) {
        self.previewing.remove(message_id);
        let Some(message) = self.outbox.take(message_id) else {
            return;
        };
        let session_id = message.session_id;
        let text = match self.held_files.remove(message_id) {
            Some(held) => {
                let entry = self.attachments.entry(session_id.clone()).or_default();
                entry.items.splice(0..0, held.items);
                held.text
            }
            None => message.text,
        };
        if self.chat_id().as_deref() == Some(session_id.as_str()) {
            let text = joined(&text, self.draft.text.clone());
            self.draft = rune::TextEdit::new(text);
        } else {
            let before = self.drafts.remove(&session_id).unwrap_or_default();
            let text = joined(&text, before);
            if !text.is_empty() {
                self.drafts.insert(session_id.clone(), text);
            }
        }
        self.rebuild(&session_id);
        self.save();
    }

    /// Reads the headline and the clock of the open chat's summary, once, when no event has
    /// told them: the chat was opened, or reconnected, in the middle of it.
    pub(super) fn ask_summary(&mut self) {
        let Some(id) = self.chat_id() else {
            return;
        };
        if !self.online || !self.summarizing(&id) || self.session_private(&id) {
            return;
        }
        let chat = self.chats.entry(id.clone()).or_default();
        if chat.summary_asked
            || chat.summary_headline.is_some()
            || self.clock_now < chat.summary_retry_at
        {
            return;
        }
        chat.summary_asked = true;
        self.ask(Request::Migration { session_id: id });
    }

    pub(super) fn summary_read(
        &mut self,
        session_id: &str,
        record: Result<MigrationRecord, String>,
    ) {
        // Over, or told by an event, while the answer was on its way.
        if !self.summarizing(session_id) {
            return;
        }
        let Some(chat) = self.chats.get_mut(session_id) else {
            return;
        };
        // A failed read is tried again, a little later.
        let Ok(record) = record else {
            chat.summary_asked = false;
            chat.summary_retry_at = self.clock_now + SUMMARY_RETRY_SECS;
            return;
        };
        if chat.summary_headline.is_some() {
            return;
        }
        let Some(migration) = record.migration else {
            chat.summary_started_at_ms = None;
            if let Some(bot) = self.bot_of(session_id) {
                bot.summarizing = false;
            }
            if let Some(session) = self.overview.store.session_mut(session_id) {
                session.summarizing = false;
            }
            return;
        };
        chat.summary_headline = Some(migration.headline).filter(|h| !h.is_empty());
        if let Some(snapshot) = &record.summary_progress {
            chat.merge_summary(snapshot, snapshot.migration_ms);
        }
    }
}
