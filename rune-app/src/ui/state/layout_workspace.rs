//! Which workspace's tab layout the window shows, and what happens when it changes
//! (`frontend/src/workspace/layoutAnchor.ts`, `useLayoutShell.ts`).

use super::State;

impl State {
    pub(in crate::ui) fn session_workspace(&self, session_id: &str) -> Option<&str> {
        self.overview
            .store
            .session(session_id)
            .and_then(|s| s.workspace_id.as_deref())
    }

    /// Which workspace's layout goes with `front` on screen. The one already shown is the anchor,
    /// so a foreign session that is a tab of it does not swap it away (`layoutAnchor.ts`).
    fn layout_target(&self, front: Option<&str>) -> Option<String> {
        let anchor = self.layout_sync.workspace_id.as_deref().or(self
            .sidebar
            .store
            .ui_state
            .active_workspace_id
            .as_deref());
        let layout_sids: std::collections::HashSet<String> = self
            .layout
            .as_ref()
            .map(|l| {
                crate::model::layout::ops::session_refs(l)
                    .into_iter()
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default();
        crate::model::layout::sync::resolve_layout_workspace_id(
            anchor,
            front,
            front.and_then(|sid| self.session_workspace(sid)),
            &layout_sids,
        )
    }

    /// Saves what is unsent for the shown workspace and asks for `target`'s layout.
    /// Returns whether a shown workspace was left, so its layout must not stay on screen.
    fn switch_layout_workspace(&mut self, target: Option<&str>) -> bool {
        if self.layout_sync.workspace_id.as_deref() == target {
            return false;
        }
        if let Some((workspace_id, seq, request)) = self.layout_sync.flush_now(self.layout.as_ref())
        {
            self.ask(crate::ui::Request::SaveWorkspaceLayout {
                workspace_id,
                seq,
                request,
            });
        }
        let left = self.layout_sync.workspace_id.is_some();
        if let Some((workspace_id, seq)) = self.layout_sync.ensure_workspace(target) {
            self.ask(crate::ui::Request::WorkspaceLayout { workspace_id, seq });
        }
        if left {
            self.tab_ui.closed_tabs.clear();
            self.overview.sheet.close_now();
            self.telemetry.close();
        }
        left
    }

    /// Called before `session_id` is opened: if it belongs to another workspace, the open
    /// must land in that workspace's layout, not in the one shown.
    pub(in crate::ui) fn follow_workspace(&mut self, session_id: &str) {
        let target = self.layout_target(Some(session_id));
        if self.switch_layout_workspace(target.as_deref()) {
            self.layout = None;
        }
    }

    /// Re-resolves the layout workspace after the focus or what is known about it changed.
    pub(in crate::ui) fn sync_layout_workspace(&mut self) {
        let front = self.focused_session_id().map(str::to_owned);
        let target = self.layout_target(front.as_deref());
        if self.switch_layout_workspace(target.as_deref()) {
            // Only what is on screen stays until the new layout arrives.
            let now_ms = chrono::Utc::now().timestamp_millis().max(0) as u64;
            self.layout = front.map(|sid| {
                crate::model::layout::create_default_session_layout(
                    &sid,
                    &format!("tab-{sid}"),
                    "group-1",
                    now_ms,
                )
            });
        }
    }

    /// The loaded layout takes over, keeping the chat that is on screen in front
    /// (`useLayoutShell.ts`: the route's session is opened in the layout once it is ready).
    pub(super) fn adopt_layout(
        &mut self,
        workspace_id: &str,
        saved: bool,
        mut next: crate::model::layout::WorkspaceLayout,
        now_ms: u64,
    ) {
        use crate::model::layout::{self, TabKind, sync::LayoutSyncOp};
        let prev_sid = self.focused_session_id().map(str::to_owned);
        if saved
            && let Some(front) = prev_sid.as_deref()
            && layout::ops::focused_session_id(Some(&next)) != Some(front)
        {
            let found = layout::find_tab_by_ref(&next, &TabKind::Session, front)
                .map(|(tab, group)| (tab.to_owned(), group.to_owned()));
            let op = if let Some((tab_id, group_id)) = found {
                Some(LayoutSyncOp::ActivateTab { group_id, tab_id })
            } else if self
                .session_workspace(front)
                .is_none_or(|own| own == workspace_id)
            {
                let ids = self.next_layout_ids();
                Some(LayoutSyncOp::ReplacePreviewSession {
                    session_id: front.to_owned(),
                    tab_id: ids.tab_id,
                    group_id: ids.group_id,
                    split: false,
                    target_group_id: None,
                    pinned_session_ids: self.pinned_session_ids(),
                    now_ms,
                })
            } else {
                None
            };
            if let Some(op) = op {
                next = op.apply(next);
                self.layout_sync.record_op(op, self.clock_now);
            }
        }
        let next_sid = layout::ops::focused_session_id(Some(&next)).map(str::to_owned);
        self.layout = Some(next);
        self.after_tab_focus_change(prev_sid, next_sid);
        self.prune_stale_session_tabs();
    }

    /// Closes stale session tabs once per workspace once the sessions list is loaded.
    pub(in crate::ui) fn prune_stale_session_tabs(&mut self) {
        let Some(ws_id) = self.layout_sync.workspace_id.clone() else {
            return;
        };
        // Bot sessions are live too: without the bot list their tabs would look stale.
        if !self.layout_sync.ready || !self.bots_loaded || self.pruned_workspaces.contains(&ws_id) {
            return;
        }
        let Some(sessions) = self.overview.store.sessions().data else {
            return;
        };
        self.pruned_workspaces.insert(ws_id);
        let live_ids: std::collections::HashSet<&str> = sessions
            .iter()
            .map(|s| s.id.as_str())
            .chain(self.bots.iter().map(|b| b.session_id.as_str()))
            .collect();
        let Some(layout) = self.layout.as_ref() else {
            return;
        };
        let stale: Vec<String> = layout
            .tabs
            .values()
            .filter(|t| {
                t.kind == crate::model::layout::TabKind::Session
                    && !live_ids.contains(t.ref_id.as_str())
            })
            .map(|t| t.ref_id.clone())
            .collect();
        for sid in stale {
            self.on_session_deleted(&sid, true);
            // Saved, as the web saves what it prunes on load.
            self.layout_sync.record_op(
                crate::model::layout::sync::LayoutSyncOp::CloseSession { session_id: sid },
                self.clock_now,
            );
        }
    }
}
