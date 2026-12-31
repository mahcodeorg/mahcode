//! Opening, closing and paging chats: bots, managed sessions, drafts.

use super::*;

impl State {
    pub(in crate::ui) fn next_layout_ids(&mut self) -> crate::model::layout::ops::NewIds {
        self.layout_seq += 1;
        let u = uuid::Uuid::new_v4().simple().to_string();
        let short = &u[..12];
        crate::model::layout::ops::NewIds::new(format!("tab-{short}"), format!("group-{short}"))
    }

    fn set_preview_session(&mut self, session_id: &str) {
        let now_ms = chrono::Utc::now().timestamp_millis().max(0) as u64;
        let ids = self.next_layout_ids();
        let pinned = self.pinned_session_ids();
        let op = crate::model::layout::sync::LayoutSyncOp::ReplacePreviewSession {
            session_id: session_id.to_owned(),
            tab_id: ids.tab_id.clone(),
            group_id: ids.group_id.clone(),
            split: false,
            target_group_id: None,
            pinned_session_ids: pinned.clone(),
            now_ms,
        };
        self.layout = Some(match self.layout.take() {
            Some(layout) => crate::model::layout::ops::replace_preview_session_op(
                layout,
                session_id,
                ids,
                false,
                None,
                Some(&pinned),
                now_ms,
            ),
            None => crate::model::layout::create_default_session_layout(
                session_id,
                &ids.tab_id,
                "group-1",
                now_ms,
            ),
        });
        self.layout_sync.record_op(op, self.clock_now);
    }

    /// Parks the open chat's draft and takes up `session_id`'s.
    pub(in crate::ui) fn swap_draft(&mut self, session_id: Option<&str>) {
        self.composer_menu.close_for_chat_switch();
        if let Some(open) = self.chat_id() {
            // Leaving a chat closes its question, as in the web.
            self.drop_switch(&open);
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
        let opened = self.selected_bot_id() != Some(bot_id);
        // Picking a chat is the user's word: no reconnect may pull them out of it afterwards.
        self.reopen_managed = None;
        self.close_all_child_overlays(None);
        self.reset_drawer();
        self.overview.sheet.close_now();
        self.telemetry.close();
        let was_covered = self.close_pages();
        let was_managed = self.managed_session_id().is_some() || was_covered;
        if self.chat_id().as_deref() != Some(&session_id) {
            self.swap_draft(Some(&session_id));
        }
        self.follow_workspace(&session_id);
        if !opened
            && self.managed_session_id().is_some()
            && let Some(layout) = self.layout.take()
        {
            self.layout = Some(crate::model::layout::ops::close_focused_op(layout));
            self.layout_sync.record_op(
                crate::model::layout::sync::LayoutSyncOp::CloseFocused,
                self.clock_now,
            );
        }
        if opened || was_managed {
            self.close_status_bar_overlays();
        }
        if opened {
            self.overview.list_open = false;
            self.overview.deleting = None;
            self.close_compaction_live();
            self.close_process_log();
            self.picker.open = false;
            self.permission_picker.open = false;
            self.composer_more = None;
            self.close_overlays();
            self.child_log.reset_for(&session_id);
            self.diff_ui.clear();
            self.rail.reset();
            self.composer_dragging = false;
            self.set_preview_session(&session_id);
        } else if was_managed {
            self.picker.open = false;
            self.permission_picker.open = false;
            self.composer_more = None;
            self.close_overlays();
            self.child_log.reset_for(&session_id);
            self.rail.reset();
            self.composer_dragging = false;
            if self.focused_session_id() != Some(session_id.as_str()) {
                self.set_preview_session(&session_id);
            }
        }
        if opened || was_managed {
            self.count_session_in_front();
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
            self.ask_handoff(&session_id);
            self.fetch_session_permission(&session_id);
        }
        let chat = self.chats.entry(session_id.clone()).or_default();
        if opened {
            chat.at_bottom = true;
            chat.unseen = false;
            chat.entering.clear();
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
        self.sync_layout_workspace();
    }

    /// Opens a managed or standalone session over the bot's chat, which keeps its place underneath.
    pub fn open_managed(&mut self, session_id: &str) {
        let Some(private) = self.overview.store.session(session_id).map(|s| s.private) else {
            return;
        };
        self.open_managed_as(session_id, private);
    }

    /// Opens a session the sessions list does not hold (yet). It shows no composer and loads
    /// nothing, as for a private chat, until the list arrives.
    pub fn open_unlisted(&mut self, session_id: &str) {
        self.open_managed_as(session_id, true);
    }

    fn open_managed_as(&mut self, session_id: &str, private: bool) {
        self.reopen_managed = None;
        self.reset_drawer();
        self.close_pages();
        let switching = self.chat_id().as_deref() != Some(session_id);
        if switching {
            self.swap_draft(Some(session_id));
        }
        self.overview.list_open = false;
        self.close_process_log();
        // A panel over the chat would hide what was asked for.
        self.overview.set_open(overview::Place::Over, false);
        self.overview.sheet.close_now();
        self.telemetry.close();
        let now_ms = chrono::Utc::now().timestamp_millis().max(0) as u64;
        self.follow_workspace(session_id);
        let ids = self.next_layout_ids();
        let pinned = self.pinned_session_ids();
        let over_bot = self.selected_bot_id().is_some() && self.managed_session_id().is_none();
        let op = if over_bot && self.layout.is_some() {
            crate::model::layout::sync::LayoutSyncOp::OpenSession {
                session_id: session_id.to_owned(),
                tab_id: ids.tab_id.clone(),
                group_id: ids.group_id.clone(),
                split: false,
                target_group_id: None,
                now_ms,
            }
        } else {
            crate::model::layout::sync::LayoutSyncOp::ReplacePreviewSession {
                session_id: session_id.to_owned(),
                tab_id: ids.tab_id.clone(),
                group_id: ids.group_id.clone(),
                split: false,
                target_group_id: None,
                pinned_session_ids: pinned.clone(),
                now_ms,
            }
        };
        self.layout = Some(match self.layout.take() {
            Some(layout) if over_bot => crate::model::layout::ops::open_session_op(
                layout, session_id, ids, false, None, now_ms,
            ),
            Some(layout) => crate::model::layout::ops::replace_preview_session_op(
                layout,
                session_id,
                ids,
                false,
                None,
                Some(&pinned),
                now_ms,
            ),
            None => crate::model::layout::create_default_session_layout(
                session_id,
                &ids.tab_id,
                "group-1",
                now_ms,
            ),
        });
        self.layout_sync.record_op(op, self.clock_now);
        if switching {
            self.close_status_bar_overlays();
        }
        self.rail.reset();
        self.picker.open = false;
        self.permission_picker.open = false;
        self.composer_more = None;
        self.close_overlays();
        self.child_log.reset_for(session_id);
        // A private chat is never asked for.
        if !private {
            if switching {
                let chat = self.chats.entry(session_id.to_owned()).or_default();
                chat.at_bottom = true;
                chat.unseen = false;
                self.ask(Request::Branch {
                    session_id: session_id.to_owned(),
                });
                self.ask_handoff(session_id);
                self.fetch_session_permission(session_id);
            }
            self.read_chat(session_id);
            self.load_processes(session_id);
        }
        self.watch();
        self.count_session_in_front();
        self.sync_layout_workspace();
    }

    /// Opens again the session that was open over the chat before a reconnect, once the
    /// sessions list holds it. `ask` fetches the list when it does not yet.
    pub(in crate::ui) fn reopen_managed_session(&mut self, ask: bool) {
        let Some(id) = self.reopen_managed.clone() else {
            return;
        };
        if self.overview.store.session(&id).is_some() {
            self.reopen_managed = None;
            let reopen_child = self.reopen_child.take();
            self.open_managed(&id);
            self.reopen_child = reopen_child;
            self.reopen_child_when_ready();
        } else if ask {
            self.request(crate::model::overview::api::Want::Sessions);
        }
    }

    /// A session was deleted: nothing of it is kept, neither its draft nor its files nor
    /// anything still waiting to be sent. Call after the chat has been left, so leaving does not
    /// park its draft again.
    pub(in crate::ui) fn forget_session(&mut self, session_id: &str) {
        self.drafts.remove(session_id);
        if self.composer_menu.prompt_history.remove(session_id) {
            self.save_history();
        }
        self.pending_send.remove(session_id);
        let held: Vec<String> = self
            .held_files
            .iter()
            .filter(|(_, h)| h.session_id == session_id)
            .map(|(id, _)| id.clone())
            .collect();
        for id in held {
            self.forget_held(&id);
        }
        self.outbox.items.retain(|m| m.session_id != session_id);
        if let Some(entry) = self.attachments.remove(session_id) {
            for item in entry.items {
                self.composer_thumbs.evict(&item.id);
                if let Some(tx) = &self.upload_tx {
                    let _ = tx.send(crate::model::uploads::UploadCommand::Cancel {
                        session_id: session_id.to_owned(),
                        attachment_id: item.id,
                        upload_id: item.upload_id,
                    });
                }
            }
        }
        self.save();
    }

    /// Back to the bot (or next MRU tab).
    pub fn close_managed(&mut self) {
        let prev_sid = self.chat_id();
        let next_sid = if self.managed_session_id().is_some()
            && let Some(layout) = self.layout.take()
        {
            let next = crate::model::layout::ops::close_focused_op(layout);
            let sid = crate::model::layout::ops::focused_session_id(Some(&next)).map(str::to_owned);
            self.layout = Some(next);
            self.layout_sync.record_op(
                crate::model::layout::sync::LayoutSyncOp::CloseFocused,
                self.clock_now,
            );
            sid
        } else {
            prev_sid.clone()
        };
        self.reopen_managed = None;
        self.picker.open = false;
        self.permission_picker.open = false;
        self.composer_more = None;
        self.close_overlays();
        if let Some(id) = &next_sid {
            self.child_log.reset_for(id);
        }
        self.rail.reset();
        self.after_tab_focus_change(prev_sid, next_sid);
        self.sync_layout_workspace();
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
        // Back to the list is the user's word too: a reconnect must not reopen a session.
        self.reopen_managed = None;
        self.close_compaction_live();
        self.close_process_log();
        self.picker.open = false;
        self.permission_picker.open = false;
        self.composer_more = None;
        self.close_overlays();
        if let Some(id) = self.chat_id() {
            self.child_log.reset_for(&id);
        }
        let prev_sid = self.chat_id();
        if let Some(layout) = self.layout.take() {
            let next = crate::model::layout::ops::close_focused_op(layout);
            self.layout = Some(next);
            self.layout_sync.record_op(
                crate::model::layout::sync::LayoutSyncOp::CloseFocused,
                self.clock_now,
            );
        }
        let next_sid = self.chat_id();
        self.after_tab_focus_change(prev_sid, next_sid);
        self.composer_dragging = false;
        self.diff_ui.clear();
        self.rail.reset();
        self.watch();
        self.count_session_in_front();
        self.sync_layout_workspace();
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
