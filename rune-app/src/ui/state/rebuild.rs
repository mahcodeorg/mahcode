//! Rebuilding a chat's rows, diff prefetch and fold toggles.

use super::*;

impl State {
    pub(in crate::ui) fn rebuild(&mut self, session_id: &str) {
        if let Some(chat) = self.chats.get_mut(session_id) {
            let links_changed = chat.subagents_dirty;
            chat.rebuild(session_id, &self.bots, &self.outbox, &self.overview.store);
            if links_changed {
                super::super::subagent_overlay::register_transcript_children(
                    &mut self.child_log,
                    session_id,
                    chat,
                );
            }
        }
        if self.chat_id().as_deref() == Some(session_id) {
            self.prefetch_diffs(session_id);
            self.session_card_counted(session_id);
        }
    }

    /// Queues all diff calls in `session_id`'s open turns that are not ready yet,
    /// ordered nearest to the currently visible rows first.
    pub(in crate::ui) fn prefetch_diffs(&self, session_id: &str) {
        if self.diff_ui.disabled {
            return;
        }
        let Some(chat) = self.chats.get(session_id) else {
            return;
        };
        let anchor = chat
            .visible_rows
            .as_ref()
            .map(|r| r.start + r.end.saturating_sub(r.start) / 2)
            .unwrap_or_else(|| chat.rows.len().saturating_sub(1));
        let cache = self.diff_ui.cache.borrow();
        let mut items: Vec<(usize, crate::ui::transcript::diff::PrefetchItem)> = Vec::new();
        for (idx, row) in chat.rows.iter().enumerate() {
            if let crate::model::rows::RowKind::Tool { call, .. } = &row.kind
                && crate::ui::transcript::diff::is_diff_tool_name(&call.tool_name)
            {
                let call_id = if call.id.is_empty() {
                    row.key.as_str()
                } else {
                    call.id.as_str()
                };
                if !cache.needs_prepare(call_id) {
                    continue;
                }
                items.push((
                    idx.abs_diff(anchor),
                    crate::ui::transcript::diff::PrefetchItem {
                        call_id: call_id.to_owned(),
                        tool_name: call.tool_name.clone(),
                        args: call.arguments.clone(),
                    },
                ));
            }
        }
        drop(cache);
        if items.is_empty() {
            return;
        }
        items.sort_by_key(|(dist, _)| *dist);
        self.diff_ui
            .prefetch(items.into_iter().map(|(_, item)| item).collect());
    }

    /// Rebuilds the chats whose running state is no longer what their rows were built from.
    pub(in crate::ui) fn settle_running(&mut self) {
        for (session_id, chat) in &mut self.chats {
            let store = &self.overview.store;
            if chat.loaded
                && chat.running != is_running(session_id, &self.bots, &self.outbox, store)
            {
                chat.rebuild(session_id, &self.bots, &self.outbox, store);
            }
        }
    }

    /// Opens or folds a turn's steps.
    pub fn toggle_turn(&mut self, fold: &str) {
        if let Some(overlay) = self.child_overlay.as_mut() {
            if !overlay.chat.open_turns.remove(fold) {
                overlay.chat.open_turns.insert(fold.to_owned());
            }
            let sid = overlay.session_id.clone();
            overlay
                .chat
                .rebuild_rows(&sid, &self.bots, &self.outbox, &self.overview.store);
            return;
        }
        let Some(session_id) = self.chat_id() else {
            return;
        };
        if let Some(chat) = self.chats.get_mut(&session_id)
            && !chat.open_turns.remove(fold)
        {
            chat.open_turns.insert(fold.to_owned());
        }
        self.rebuild(&session_id);
    }

    pub fn toggle(&mut self, key: &str) {
        if !self.expanded.remove(key) {
            self.expanded.insert(key.to_owned());
        }
    }
}
