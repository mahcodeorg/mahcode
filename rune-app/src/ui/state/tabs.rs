//! Tab strip, pinned tabs, closed-tab stack, and keyboard shortcut actions on [`State`].

use std::collections::HashSet;

use rune::{Key, Mods, Tx};

use super::State;
use crate::model::layout::ops::{
    ClosedTab, close_focused_op, close_session_op, closed_tab_of, cycle_tab_op, focused_session_id,
    open_session_op, replace_preview_session_op,
};
use crate::model::layout::pinned::{
    create_session_pinned_tab, is_tab_pinned, pin_tab, remove_pinned_session, reorder_pinned_tab,
    unpin_tab,
};
use crate::model::layout::sync::{LayoutSyncOp, SYNC_DEBOUNCE_SECS};
use crate::model::layout::{TabKind, activate_tab, close_tab, move_tab};
use crate::model::settings::types::UiStateSaveOrigin;
use crate::model::sidebar::types::PinnedTabItem;
use crate::ui::kit::MenuAnchor;

const CLOSED_STACK_LIMIT: usize = 20;

#[derive(Clone, Debug, PartialEq)]
pub struct OpenTabMenu {
    pub tab_id: String,
    pub kind: TabKind,
    pub target_ref: String,
    pub is_pinned: bool,
    pub pin_id: Option<String>,
    pub anchor: MenuAnchor,
    pub return_focus: Option<String>,
}

#[derive(Debug, Default)]
pub struct TabUiState {
    pub closed_tabs: Vec<ClosedTab>,
    pub pinned_sync_due: Option<f64>,
    pub pinned_in_flight: bool,
    pub pinned_409_retry_pending: bool,
    pub pinned_409_retried: bool,
    pub confirmed_pinned_tabs: Option<Vec<PinnedTabItem>>,
    pub menu: Option<OpenTabMenu>,
    pub hovered_tab: Option<String>,
    pub hovered_pinned: Option<String>,
    /// The menu of the strip's "+".
    pub new_menu: bool,
}

impl TabUiState {
    pub fn reset(&mut self) {
        self.closed_tabs.clear();
        self.pinned_sync_due = None;
        self.pinned_in_flight = false;
        self.pinned_409_retry_pending = false;
        self.pinned_409_retried = false;
        self.confirmed_pinned_tabs = None;
        self.menu = None;
        self.new_menu = false;
        self.hovered_tab = None;
        self.hovered_pinned = None;
    }
}

impl State {
    pub fn pinned_tabs(&self) -> &[PinnedTabItem] {
        &self.sidebar.store.ui_state.pinned_tabs
    }

    pub fn pinned_session_ids(&self) -> HashSet<String> {
        self.pinned_tabs()
            .iter()
            .filter(|t| t.kind_str() == "session")
            .map(|t| t.target_str().to_owned())
            .collect()
    }

    fn schedule_pinned_sync(&mut self) {
        self.tab_ui.pinned_409_retried = false;
        self.tab_ui.pinned_409_retry_pending = false;
        self.tab_ui.pinned_sync_due = Some(self.clock_now + SYNC_DEBOUNCE_SECS);
    }

    pub(in crate::ui) fn poll_pinned_sync(&mut self, clock: f64, tx: &mut Tx) -> bool {
        let Some(due) = self.tab_ui.pinned_sync_due else {
            return false;
        };
        if clock >= due {
            self.tab_ui.pinned_sync_due = None;
            self.tab_ui.pinned_in_flight = true;
            let items = self.sidebar.store.ui_state.pinned_tabs.clone();
            self.put_ui_state_from(
                serde_json::json!({ "pinned_tabs": items }),
                UiStateSaveOrigin::Tabs,
            );
            return false;
        }
        tx.wake_at_key(crate::ui::PINNED_SYNC_WAKE, due);
        false
    }

    pub fn session_tab_label(&self, session_id: &str) -> String {
        if let Some(bot) = self.bots.iter().find(|b| b.session_id == session_id) {
            return bot.name.clone();
        }
        if let Some(session) = self.overview.store.session(session_id) {
            return session.label();
        }
        session_id.to_owned()
    }

    pub(in crate::ui) fn is_known_session(&self, session_id: &str) -> bool {
        self.bots.iter().any(|b| b.session_id == session_id)
            || self.overview.store.session(session_id).is_some()
    }

    /// Opens a session in the preview slot without overwriting any pinned tab.
    pub fn open_session_in_preview(&mut self, session_id: &str) {
        self.close_draft();
        if let Some(bot) = self.bots.iter().find(|b| b.session_id == session_id) {
            let bot_id = bot.id.clone();
            self.select(&bot_id);
            return;
        }
        let private = self.session_private(session_id);
        self.open_managed_as_preview(session_id, private);
    }

    pub(in crate::ui) fn open_managed_as_preview(&mut self, session_id: &str, private: bool) {
        let prev_sid = self.chat_id();
        if prev_sid.as_deref() != Some(session_id) {
            self.composer_menu.close_for_chat_switch();
            self.close_status_bar_overlays();
        }
        let now_ms = chrono::Utc::now().timestamp_millis().max(0) as u64;
        self.follow_workspace(session_id);
        let ids = self.next_layout_ids();
        let pinned = self.pinned_session_ids();
        let op = LayoutSyncOp::ReplacePreviewSession {
            session_id: session_id.to_owned(),
            tab_id: ids.tab_id.clone(),
            group_id: ids.group_id.clone(),
            split: false,
            target_group_id: None,
            pinned_session_ids: pinned.clone(),
            now_ms,
        };
        let next = match self.layout.take() {
            Some(layout) => replace_preview_session_op(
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
        };
        self.layout = Some(next);
        self.layout_sync.record_op(op, self.clock_now);
        if prev_sid.as_deref() != Some(session_id) {
            let held = prev_sid.as_deref().map(|_| self.draft.text.clone());
            if let (Some(old), Some(text)) = (prev_sid, held) {
                // The draft first: what the closing question held is added to it.
                self.drafts.insert(old.clone(), text);
                self.drop_switch(&old);
            }
            let text = self.drafts.remove(session_id).unwrap_or_default();
            self.draft = rune::TextEdit::new(text);
        }
        if !private {
            let chat = self.chats.entry(session_id.to_owned()).or_default();
            chat.at_bottom = true;
            chat.unseen = false;
            self.ask(super::Request::Branch {
                session_id: session_id.to_owned(),
            });
            self.fetch_session_permission(session_id);
            self.ask_handoff(session_id);
            self.read_chat(session_id);
            self.load_processes(session_id);
        }
        self.watch();
        self.mark_read_if_unread();
        self.sync_layout_workspace();
    }

    pub fn pin_session(&mut self, session_id: &str, index: Option<usize>) {
        if !self.sidebar.store.ui_state_loaded || !self.is_known_session(session_id) {
            return;
        }
        if self.tab_ui.confirmed_pinned_tabs.is_none() {
            self.tab_ui.confirmed_pinned_tabs =
                Some(self.sidebar.store.ui_state.pinned_tabs.clone());
        }
        let title = self.session_tab_label(session_id);
        let (ws_id, proj_id) = self
            .overview
            .store
            .session(session_id)
            .map(|s| (s.workspace_id.clone(), Some(s.project_id.clone())))
            .unwrap_or((None, None));
        let item = create_session_pinned_tab(
            session_id,
            Some(&title),
            ws_id.as_deref(),
            proj_id.as_deref(),
        );
        let next = pin_tab(self.pinned_tabs(), item, index);
        if next != self.sidebar.store.ui_state.pinned_tabs {
            self.sidebar.store.ui_state.pinned_tabs = next;
            self.schedule_pinned_sync();
        }
    }

    pub fn unpin_tab(&mut self, pin_id: &str) {
        if !self.sidebar.store.ui_state_loaded {
            return;
        }
        if self.tab_ui.confirmed_pinned_tabs.is_none() {
            self.tab_ui.confirmed_pinned_tabs =
                Some(self.sidebar.store.ui_state.pinned_tabs.clone());
        }
        let next = unpin_tab(self.pinned_tabs(), pin_id);
        if next != self.sidebar.store.ui_state.pinned_tabs {
            self.sidebar.store.ui_state.pinned_tabs = next;
            self.schedule_pinned_sync();
        }
    }

    pub fn reorder_pinned_tab(&mut self, pin_id: &str, target_index: usize) {
        if !self.sidebar.store.ui_state_loaded {
            return;
        }
        if self.tab_ui.confirmed_pinned_tabs.is_none() {
            self.tab_ui.confirmed_pinned_tabs =
                Some(self.sidebar.store.ui_state.pinned_tabs.clone());
        }
        let next = reorder_pinned_tab(self.pinned_tabs(), pin_id, target_index);
        if next != self.sidebar.store.ui_state.pinned_tabs {
            self.sidebar.store.ui_state.pinned_tabs = next;
            self.schedule_pinned_sync();
        }
    }

    pub fn activate_pinned_tab(&mut self, item: &PinnedTabItem) {
        match item.kind_str() {
            "session" => self.open_session_in_preview(item.target_str()),
            "memories" => self.open_memories_page(),
            "automations" => self.open_automations_page(),
            _ => {}
        }
    }

    pub fn activate_layout_tab(&mut self, group_id: &str, tab_id: &str) {
        self.close_draft();
        let prev_sid = self.chat_id();
        let Some(layout) = self.layout.take() else {
            return;
        };
        let next = activate_tab(layout, group_id, tab_id);
        let next_sid = focused_session_id(Some(&next)).map(str::to_owned);
        self.layout = Some(next);
        self.layout_sync.record_op(
            LayoutSyncOp::ActivateTab {
                group_id: group_id.to_owned(),
                tab_id: tab_id.to_owned(),
            },
            self.clock_now,
        );
        self.after_tab_focus_change(prev_sid, next_sid);
        self.sync_layout_workspace();
    }

    pub fn close_layout_tab(&mut self, tab_id: &str) {
        let prev_sid = self.chat_id();
        let Some(layout) = self.layout.take() else {
            return;
        };
        if let Some(closed) = closed_tab_of(&layout, tab_id) {
            self.push_closed_tab(closed);
        }
        let next = close_tab(layout, tab_id);
        let next_sid = focused_session_id(Some(&next)).map(str::to_owned);
        self.layout = Some(next);
        self.layout_sync.record_op(
            LayoutSyncOp::CloseTab {
                tab_id: tab_id.to_owned(),
            },
            self.clock_now,
        );
        self.after_tab_focus_change(prev_sid, next_sid);
        self.sync_layout_workspace();
    }

    pub fn close_focused_tab(&mut self) {
        let prev_sid = self.chat_id();
        let Some(layout) = self.layout.take() else {
            return;
        };
        if let Some(active_id) = layout
            .groups
            .get(&layout.active_group_id)
            .and_then(|g| g.active_tab_id.as_deref())
            && let Some(closed) = closed_tab_of(&layout, active_id)
        {
            self.push_closed_tab(closed);
        }
        let next = close_focused_op(layout);
        let next_sid = focused_session_id(Some(&next)).map(str::to_owned);
        self.layout = Some(next);
        self.layout_sync
            .record_op(LayoutSyncOp::CloseFocused, self.clock_now);
        self.after_tab_focus_change(prev_sid, next_sid);
        self.sync_layout_workspace();
    }

    pub fn reopen_closed_tab(&mut self) {
        let Some(closed) = self.tab_ui.closed_tabs.pop() else {
            return;
        };
        if closed.kind == TabKind::Session {
            let prev_sid = self.chat_id();
            let now_ms = chrono::Utc::now().timestamp_millis().max(0) as u64;
            let ids = self.next_layout_ids();
            let op = LayoutSyncOp::OpenSession {
                session_id: closed.ref_id.clone(),
                tab_id: ids.tab_id.clone(),
                group_id: ids.group_id.clone(),
                split: false,
                target_group_id: None,
                now_ms,
            };
            let next = match self.layout.take() {
                Some(layout) => open_session_op(layout, &closed.ref_id, ids, false, None, now_ms),
                None => crate::model::layout::create_default_session_layout(
                    &closed.ref_id,
                    &ids.tab_id,
                    "group-1",
                    now_ms,
                ),
            };
            let next_sid = focused_session_id(Some(&next)).map(str::to_owned);
            self.layout = Some(next);
            self.layout_sync.record_op(op, self.clock_now);
            self.after_tab_focus_change(prev_sid, next_sid);
            self.sync_layout_workspace();
        }
    }

    pub fn cycle_tab(&mut self, delta: isize) {
        let prev_sid = self.chat_id();
        let Some(layout) = self.layout.take() else {
            return;
        };
        let next = cycle_tab_op(layout, delta);
        let active_gid = next.active_group_id.clone();
        let active_tid = next
            .groups
            .get(&active_gid)
            .and_then(|g| g.active_tab_id.clone());
        let next_sid = focused_session_id(Some(&next)).map(str::to_owned);
        self.layout = Some(next);
        if let Some(tid) = active_tid {
            self.layout_sync.record_op(
                LayoutSyncOp::ActivateTab {
                    group_id: active_gid,
                    tab_id: tid,
                },
                self.clock_now,
            );
        }
        self.after_tab_focus_change(prev_sid, next_sid);
        self.sync_layout_workspace();
    }

    pub fn reorder_tab(&mut self, tab_id: &str, group_id: &str, index: usize) {
        let Some(layout) = self.layout.take() else {
            return;
        };
        let next = move_tab(layout, tab_id, group_id, Some(index));
        self.layout = Some(next);
        self.layout_sync.record_op(
            LayoutSyncOp::MoveTab {
                tab_id: tab_id.to_owned(),
                target_group_id: group_id.to_owned(),
                index: Some(index),
            },
            self.clock_now,
        );
    }

    /// Removes any pinned tab and layout tab referencing a deleted session.
    /// `remote == true` (live WS event) closes locally without writing back to the server.
    pub(in crate::ui) fn on_session_deleted(&mut self, session_id: &str, remote: bool) {
        self.forget_new_session(session_id);
        if self.reopen_managed.as_deref() == Some(session_id) {
            self.reopen_managed = None;
        }
        if !remote {
            let next_pins = remove_pinned_session(self.pinned_tabs(), session_id);
            if next_pins != self.sidebar.store.ui_state.pinned_tabs {
                if self.tab_ui.confirmed_pinned_tabs.is_none() {
                    self.tab_ui.confirmed_pinned_tabs =
                        Some(self.sidebar.store.ui_state.pinned_tabs.clone());
                }
                self.sidebar.store.ui_state.pinned_tabs = next_pins;
                self.schedule_pinned_sync();
            }
        }
        if let Some(layout) = self.layout.take() {
            let prev_sid = focused_session_id(Some(&layout)).map(str::to_owned);
            let next = close_session_op(layout, session_id);
            let next_sid = focused_session_id(Some(&next)).map(str::to_owned);
            self.layout = Some(next);
            if !remote {
                self.layout_sync.record_op(
                    LayoutSyncOp::CloseSession {
                        session_id: session_id.to_owned(),
                    },
                    self.clock_now,
                );
            }
            if prev_sid != next_sid {
                self.after_tab_focus_change(prev_sid, next_sid);
            }
        }
    }

    pub fn open_tab_menu(
        &mut self,
        tab_id: String,
        kind: TabKind,
        target_ref: String,
        anchor: MenuAnchor,
        return_focus: Option<String>,
    ) {
        let is_pinned = is_tab_pinned(self.pinned_tabs(), kind.as_str(), &target_ref);
        let pin_id = self
            .pinned_tabs()
            .iter()
            .find(|p| p.kind_str() == kind.as_str() && p.target_str() == target_ref)
            .map(|p| p.id.clone());
        self.tab_ui.menu = Some(OpenTabMenu {
            tab_id,
            kind,
            target_ref,
            is_pinned,
            pin_id,
            anchor,
            return_focus,
        });
    }

    pub fn close_tab_menu(&mut self, tx: &mut Tx, restore_focus: bool) {
        let Some(open) = self.tab_ui.menu.take() else {
            return;
        };
        if restore_focus && let Some(key) = open.return_focus {
            tx.return_focus(key, tx.by_keys());
        }
    }

    pub(in crate::ui) fn handle_tab_shortcut(&mut self, key: &Key, mods: Mods) -> bool {
        if self.active_page == crate::ui::ActivePage::NewSession {
            // Over a draft, close leaves the draft; any other tab key leaves it on its way.
            let close = (mods.cmd || mods.ctrl)
                && !mods.alt
                && !mods.shift
                && matches!(key, Key::Text(s) if s.eq_ignore_ascii_case("w"));
            let other = matches!(key, Key::Tab) && mods.ctrl && !mods.cmd && !mods.alt;
            if close || other {
                self.close_draft();
            }
            if close {
                return true;
            }
        }
        if matches!(key, Key::Tab) && mods.ctrl && !mods.cmd && !mods.alt {
            self.cycle_tab(if mods.shift { -1 } else { 1 });
            return true;
        }
        let mod_key = if cfg!(target_os = "macos") {
            mods.cmd && !mods.ctrl
        } else {
            mods.ctrl && !mods.cmd
        };
        if !mod_key || mods.alt {
            return false;
        }
        match key {
            Key::Text(s) if s.eq_ignore_ascii_case("w") && !mods.shift => {
                let has_closable = self.layout.as_ref().is_some_and(|l| {
                    l.groups
                        .get(&l.active_group_id)
                        .is_some_and(|g| g.active_tab_id.is_some() || l.groups.len() > 1)
                });
                if has_closable {
                    self.close_focused_tab();
                    true
                } else {
                    false
                }
            }
            Key::Text(s)
                if s.eq_ignore_ascii_case("t")
                    && mods.shift
                    && !self.tab_ui.closed_tabs.is_empty() =>
            {
                self.reopen_closed_tab();
                true
            }
            _ => false,
        }
    }

    fn push_closed_tab(&mut self, tab: ClosedTab) {
        self.tab_ui.closed_tabs.retain(|t| t != &tab);
        self.tab_ui.closed_tabs.push(tab);
        if self.tab_ui.closed_tabs.len() > CLOSED_STACK_LIMIT {
            self.tab_ui.closed_tabs.remove(0);
        }
    }

    pub(in crate::ui) fn after_tab_focus_change(
        &mut self,
        prev_sid: Option<String>,
        next_sid: Option<String>,
    ) {
        if prev_sid != next_sid {
            self.overview.sheet.close_now();
            self.telemetry.close();
            self.close_overlays();
            if let Some(id) = self.chat_id() {
                self.child_log.reset_for(&id);
            }
            if let Some(old) = prev_sid {
                // The draft first: what the closing question held is added to it.
                self.drafts.insert(old.clone(), self.draft.text.clone());
                self.drop_switch(&old);
            }
            let text = next_sid
                .as_deref()
                .and_then(|id| self.drafts.remove(id))
                .unwrap_or_default();
            self.draft = rune::TextEdit::new(text);
            if let Some(sid) = &next_sid
                && !self.session_private(sid)
            {
                self.read_chat(sid);
                self.load_processes(sid);
            }
            self.watch();
            self.count_session_in_front();
            self.mark_read_if_unread();
        }
    }
}
