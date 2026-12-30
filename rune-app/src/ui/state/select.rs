//! Opening, closing and paging chats: bots, managed sessions, drafts.

use super::*;

impl State {
    /// Parks the open chat's draft and takes up `session_id`'s.
    pub(in crate::ui) fn swap_draft(&mut self, session_id: Option<&str>) {
        if let Some(open) = self.chat_id() {
            self.drafts.insert(open, self.draft.text.clone());
        }
        let text = session_id.and_then(|id| self.drafts.remove(id));
        self.draft = TextEdit::new(text.unwrap_or_default());
    }

    /// Opens a bot's chat and reads its latest page; an already loaded chat shows meanwhile.
    pub fn select(&mut self, bot_id: &str) {
        let Some(bot) = self.bots.iter().find(|b| b.id == bot_id) else {
            return;
        };
        let (session_id, private) = (bot.session_id.clone(), bot.private);
        let opened = self.selected.as_deref() != Some(bot_id);
        // The Automations page covers the chat, like a managed session does.
        let was_covered = std::mem::take(&mut self.automations.open);
        let was_managed = self.managed.is_some() || was_covered;
        if self.chat_id().as_deref() != Some(&session_id) {
            self.swap_draft(Some(&session_id));
        }
        self.managed = None;
        if opened {
            self.overview.list_open = false;
            self.overview.deleting = None;
            self.close_compaction_live();
            self.close_process_log();
            self.picker.open = false;
            self.diff_ui.clear();
            self.rail.reset();
            self.composer_dragging = false;
            self.selected = Some(bot_id.to_owned());
        } else if was_managed {
            self.picker.open = false;
            self.rail.reset();
            self.composer_dragging = false;
        }
        // A private chat is never asked for.
        if private {
            self.watch();
            return;
        }
        if opened {
            if self.bot().is_some_and(Bot::personal) {
                self.ask(Request::Access {
                    bot_id: bot_id.to_owned(),
                    session_id: session_id.clone(),
                });
            }
            self.ask(Request::Branch {
                session_id: session_id.clone(),
            });
        }
        let chat = self.chats.entry(session_id.clone()).or_default();
        if opened {
            chat.at_bottom = true;
            chat.unseen = false;
        }
        if opened || !chat.loaded || chat.error.is_some() {
            chat.error = None;
            self.reload(&session_id);
        }
        if opened {
            self.load_processes(&session_id);
        }
        if opened || was_managed {
            self.watch();
            self.mark_read_if_unread();
        }
    }

    /// Opens a managed or standalone session over the bot's chat, which keeps its place underneath.
    pub fn open_managed(&mut self, session_id: &str) {
        let Some(private) = self.overview.store.session(session_id).map(|s| s.private) else {
            return;
        };
        self.automations.open = false;
        let switching = self.chat_id().as_deref() != Some(session_id);
        if switching {
            self.swap_draft(Some(session_id));
        }
        self.overview.list_open = false;
        self.close_process_log();
        // A panel over the chat would hide what was asked for.
        self.overview.set_open(overview::Place::Over, false);
        self.managed = Some(session_id.to_owned());
        self.rail.reset();
        self.picker.open = false;
        self.composer_dragging = false;
        // A private chat is never asked for.
        if !private {
            if switching {
                let chat = self.chats.entry(session_id.to_owned()).or_default();
                chat.at_bottom = true;
                chat.unseen = false;
                self.ask(Request::Branch {
                    session_id: session_id.to_owned(),
                });
            }
            self.read_chat(session_id);
            self.load_processes(session_id);
        }
        self.watch();
    }

    /// Back to the bot.
    pub fn close_managed(&mut self) {
        let back_to = self.own_session_id();
        if self.chat_id() != back_to {
            self.swap_draft(back_to.as_deref());
        }
        self.managed = None;
        self.picker.open = false;
        self.composer_dragging = false;
        self.rail.reset();
        self.watch();
        self.mark_read_if_unread();
    }

    /// Reads a chat's latest page; what is loaded shows meanwhile.
    pub(in crate::ui) fn read_chat(&mut self, session_id: &str) {
        let chat = self.chats.entry(session_id.to_owned()).or_default();
        chat.error = None;
        self.reload(session_id);
    }

    pub fn reload_chat(&mut self) {
        if let Some(id) = self.chat_id() {
            self.read_chat(&id);
        }
    }

    /// Loads running background processes for `session_id`, at most one request at a time.
    pub(in crate::ui) fn load_processes(&mut self, session_id: &str) {
        let chat = self.chats.entry(session_id.to_owned()).or_default();
        if chat.loading_processes {
            return;
        }
        chat.loading_processes = true;
        chat.processes_requested_at_ms = Some(chrono::Utc::now().timestamp_millis() - 5_000);
        self.ask(Request::Processes {
            session_id: session_id.to_owned(),
        });
    }

    /// Reads a chat's latest page again.
    pub(in crate::ui) fn reload(&mut self, session_id: &str) {
        let Some(chat) = self.chats.get_mut(session_id) else {
            return;
        };
        if chat.loading {
            chat.stale = true;
            return;
        }
        chat.loading = true;
        self.ask(Request::Messages {
            session_id: session_id.to_owned(),
            before: None,
        });
    }

    /// Back to the list, in the one-column layout.
    pub fn deselect(&mut self) {
        self.close_compaction_live();
        self.close_process_log();
        self.picker.open = false;
        self.swap_draft(None);
        self.selected = None;
        self.managed = None;
        self.diff_ui.clear();
        self.rail.reset();
        self.watch();
    }

    /// Asks for the page before the oldest loaded message, once at a time.
    pub fn load_older(&mut self) -> bool {
        self.chat_id().is_some_and(|id| self.load_older_of(&id))
    }

    /// The same for one chat: the bot's stays laid out under a managed session.
    pub(in crate::ui) fn load_older_of(&mut self, session_id: &str) -> bool {
        let Some(chat) = self.chats.get_mut(session_id) else {
            return false;
        };
        if chat.loading || !chat.loaded || chat.error.is_some() || !chat.transcript.has_more {
            return false;
        }
        let before = chat.transcript.oldest_id().map(str::to_owned);
        chat.loading = true;
        self.ask(Request::Messages {
            session_id: session_id.to_owned(),
            before,
        });
        true
    }

    /// Retries an older page that failed.
    pub fn retry_older(&mut self) {
        if let Some(chat) = self.chat_id().and_then(|id| self.chats.get_mut(&id)) {
            chat.error = None;
        }
        self.load_older();
    }

    /// Opens the chat of the bot that owns `session_id`, as a card's arrow does.
    pub fn open_session(&mut self, session_id: &str) {
        if let Some(id) = self
            .bots
            .iter()
            .find(|b| b.session_id == session_id)
            .map(|b| b.id.clone())
        {
            self.select(&id);
        } else {
            self.open_managed(session_id);
        }
    }
}
