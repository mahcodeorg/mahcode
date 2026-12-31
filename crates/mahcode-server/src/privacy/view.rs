//! What one viewer may not see: the private bots and everything that is theirs.

use std::str::FromStr;

use mahcode_core::SessionId;

use crate::ServerError;
use crate::db::Database;

use super::store::PrivateBot;

/// Longest parent chain followed; far above any real subagent depth.
const MAX_DEPTH: usize = 32;

/// The private bots hidden from a viewer. Empty while nothing is private.
pub(crate) struct Hidden<'a> {
    db: &'a Database,
    bots: Vec<PrivateBot>,
}

impl<'a> Hidden<'a> {
    /// Hidden from the apps: every private bot.
    pub(crate) fn from_app(db: &'a Database) -> Self {
        Self::except(db, None)
    }

    /// Hidden from the personal bot `viewer`: every private bot but itself.
    pub(crate) fn except(db: &'a Database, viewer: Option<&str>) -> Self {
        let bots = db.private_bots().unwrap_or_else(|error| {
            tracing::warn!(%error, "could not read which bots are private");
            Vec::new()
        });
        let bots = bots
            .into_iter()
            .filter(|bot| Some(bot.bot_id.as_str()) != viewer)
            .collect();
        Self { db, bots }
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.bots.is_empty()
    }

    pub(crate) fn bot(&self, bot_id: &str) -> bool {
        self.bots.iter().any(|bot| bot.bot_id == bot_id)
    }

    pub(crate) fn project(&self, project_id: &str) -> bool {
        self.bots.iter().any(|bot| bot.project_id == project_id)
    }

    /// The private bot `session_id` belongs to: its own chat, a session in its
    /// project, one it started, or a subagent of any of those.
    pub(crate) fn owner(&self, session_id: SessionId) -> Option<&PrivateBot> {
        self.try_owner(session_id).ok().flatten()
    }

    /// Whether `session_id` is private, for a caller that must not take an
    /// error for "no": [`Self::from_app`] does.
    pub(crate) fn check_session(
        db: &'a Database,
        session_id: SessionId,
    ) -> Result<bool, ServerError> {
        let bots = db.private_bots()?;
        Ok(Self { db, bots }.try_owner(session_id)?.is_some())
    }

    fn try_owner(&self, session_id: SessionId) -> Result<Option<&PrivateBot>, ServerError> {
        if self.is_empty() {
            return Ok(None);
        }
        let mut next = Some(session_id);
        for _ in 0..MAX_DEPTH {
            let Some(current) = next else { break };
            let text = current.to_string();
            if let Some(bot) = self.bots.iter().find(|bot| bot.session_id == text) {
                return Ok(Some(bot));
            }
            let Some(lineage) = self.db.session_lineage(&current)? else {
                break;
            };
            let found = self.bots.iter().find(|bot| {
                lineage.restricted_by.as_deref() == Some(bot.bot_id.as_str())
                    || bot.project_id == lineage.project
            });
            if found.is_some() {
                return Ok(found);
            }
            next = lineage.parent;
        }
        Ok(None)
    }

    pub(crate) fn session(&self, session_id: SessionId) -> bool {
        self.owner(session_id).is_some()
    }

    /// [`Self::session`] for an id as it appears in a request or a response.
    pub(crate) fn session_text(&self, raw: &str) -> bool {
        SessionId::from_str(raw.trim()).is_ok_and(|id| self.session(id))
    }

    /// The title shown for a hidden session: the bot's name for its own chat,
    /// nothing from the chat for the rest.
    pub(crate) fn title(&self, session_id: SessionId) -> Option<String> {
        let bot = self.owner(session_id)?;
        Some(if bot.session_id == session_id.to_string() {
            bot.name.clone()
        } else {
            "Private chat".to_string()
        })
    }

    pub(crate) fn workspace(&self, workspace_id: &str) -> bool {
        !self.is_empty()
            && self
                .db
                .get_workspace(workspace_id)
                .ok()
                .flatten()
                .is_some_and(|workspace| self.project(&workspace.project_id))
    }

    pub(crate) fn memory(&self, memory_id: &str) -> bool {
        if self.is_empty() {
            return false;
        }
        let written_by = self.db.bot_of_memory(memory_id).ok().flatten();
        if written_by.is_some_and(|bot| self.bot(&bot)) {
            return true;
        }
        self.db
            .get_memory(memory_id)
            .ok()
            .flatten()
            .and_then(|memory| memory.project_id)
            .is_some_and(|project| self.project(&project))
    }

    pub(crate) fn automation(&self, automation_id: &str) -> bool {
        !self.is_empty()
            && self
                .db
                .get_automation(automation_id)
                .ok()
                .flatten()
                .is_some_and(|record| {
                    self.project(&record.project_id)
                        || record.target_bot_id.is_some_and(|bot| self.bot(&bot))
                })
    }

    pub(crate) fn private_bots(&self) -> &[PrivateBot] {
        &self.bots
    }

    pub(crate) fn db(&self) -> &Database {
        self.db
    }
}
