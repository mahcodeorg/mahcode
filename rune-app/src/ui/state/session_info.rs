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
    /// The selected bot's own session: where its draft, sending and Stop go.
    pub fn own_session_id(&self) -> Option<String> {
        self.bot().map(|b| b.session_id.clone())
    }

    /// The session whose transcript is in front.
    pub fn chat_id(&self) -> Option<String> {
        self.managed.clone().or_else(|| self.own_session_id())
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
