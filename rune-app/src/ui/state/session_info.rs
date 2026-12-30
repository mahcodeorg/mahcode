//! What the window knows about a session: whose it is, whether it takes input, its model.

use super::*;

/// What a session is to this window. `None` from [`State::session_role`] means it is not known
/// yet (not a bot's and not in the loaded sessions), so it must not take input.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Role {
    /// A bot's own session.
    Bot,
    /// A worker or normal session that takes input like a bot chat.
    Worker,
    /// A subagent's session: view-only.
    Child,
}

impl State {
    /// Session id of the active tab in the focused layout group, if it is a session tab.
    pub fn focused_session_id(&self) -> Option<&str> {
        crate::model::layout::ops::focused_session_id(self.layout.as_ref())
    }

    /// Kind of the active tab in the focused layout group, if any.
    pub fn focused_tab_kind(&self) -> Option<crate::model::layout::TabKind> {
        crate::model::layout::ops::focused_tab_kind(self.layout.as_ref())
    }

    /// Id of the open non-bot session (managed or standalone), if any.
    pub fn managed_session_id(&self) -> Option<&str> {
        let sid = self.focused_session_id()?;
        (!self.bots.iter().any(|b| b.session_id == sid)).then_some(sid)
    }

    /// Id of the active bot, or the bot underneath an open managed session in the active group.
    pub fn selected_bot_id(&self) -> Option<&str> {
        let sid = self.focused_session_id()?;
        if let Some(bot) = self.bots.iter().find(|b| b.session_id == sid) {
            return Some(bot.id.as_str());
        }
        let layout = self.layout.as_ref()?;
        let group = layout.groups.get(&layout.active_group_id)?;
        for tab_id in &group.mru {
            if group.active_tab_id.as_deref() == Some(tab_id.as_str()) {
                continue;
            }
            if let Some(tab) = layout.tabs.get(tab_id)
                && tab.kind == crate::model::layout::TabKind::Session
                && let Some(bot) = self.bots.iter().find(|b| b.session_id == tab.ref_id)
            {
                return Some(bot.id.as_str());
            }
        }
        None
    }

    /// The selected bot's own session: where its draft, sending and Stop go.
    pub fn own_session_id(&self) -> Option<String> {
        self.bot().map(|b| b.session_id.clone())
    }

    /// The session whose transcript is in front.
    pub fn chat_id(&self) -> Option<String> {
        self.focused_session_id().map(str::to_owned)
    }

    pub fn running(&self, session_id: &str) -> bool {
        is_running(session_id, &self.bots, &self.outbox, &self.overview.store)
    }

    pub(crate) fn session_role(&self, session_id: &str) -> Option<Role> {
        if self.bots.iter().any(|b| b.session_id == session_id) {
            return Some(Role::Bot);
        }
        let session = self.overview.store.session(session_id)?;
        Some(if session.parent_session_id.is_some() {
            Role::Child
        } else {
            Role::Worker
        })
    }

    /// The web blocks input while the role is unknown (`roleUnknown`) and for subagents.
    pub(crate) fn input_blocked(&self, session_id: &str) -> bool {
        !matches!(
            self.session_role(session_id),
            Some(Role::Bot | Role::Worker)
        )
    }

    pub(crate) fn session_private(&self, session_id: &str) -> bool {
        self.bots
            .iter()
            .find(|b| b.session_id == session_id)
            .map_or_else(
                || {
                    self.overview
                        .store
                        .session(session_id)
                        .is_some_and(|s| s.private)
                },
                |b| b.private,
            )
    }

    pub(crate) fn is_child_session(&self, session_id: &str) -> bool {
        self.overview
            .store
            .session(session_id)
            .is_some_and(|s| s.parent_session_id.is_some())
    }

    pub(crate) fn session_model_ref(&self, session_id: &str) -> Option<&str> {
        self.bots
            .iter()
            .find(|b| b.session_id == session_id)
            .and_then(|b| b.selected_model.as_deref())
            .or_else(|| {
                self.overview
                    .store
                    .session(session_id)
                    .and_then(|s| s.selected_model.as_deref())
            })
    }

    pub(crate) fn session_model(&self, session_id: &str) -> Option<String> {
        self.session_model_ref(session_id).map(str::to_owned)
    }
}
