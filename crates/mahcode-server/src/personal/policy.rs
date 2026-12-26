//! Which sessions are restricted, and what their bot allows.

use std::path::PathBuf;

use mahcode_core::SessionId;
use rusqlite::{OptionalExtension, params};

use crate::db::Database;
use crate::error::ServerError;

use super::permissions::{BotKind, BotPermissions, Permission};
use super::turn_limit::TurnLimit;

/// The restrictions on one session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Policy {
    pub bot_id: String,
    /// The bot's own chat session (absent once the bot is deleted).
    pub bot_session: Option<SessionId>,
    pub project_id: String,
    /// The bot's folder.
    pub folder: PathBuf,
    pub permissions: BotPermissions,
    /// Set while the turn answers another bot; `permissions` already has it.
    pub bot_turn: Option<TurnLimit>,
}

impl Policy {
    pub fn allows(&self, permission: Permission) -> bool {
        self.permissions.allows(permission)
    }

    pub fn locked(&self) -> bool {
        self.permissions.locked()
    }
}

impl Database {
    /// The personal bot that governs `session_id`: its own chat, a session in
    /// its project, or one it (transitively) created.
    pub(crate) fn governing_bot(&self, session_id: &SessionId) -> Result<Option<String>, ServerError> {
        let conn = self.lock();
        conn.query_row(
            "SELECT COALESCE(
                (SELECT restricted_by_bot_id FROM sessions WHERE id = ?1),
                (SELECT id FROM bots WHERE session_id = ?1 AND kind <> 'project'),
                (SELECT b.id FROM sessions s JOIN bots b ON b.project_id = s.project_id
                  WHERE s.id = ?1 AND b.kind <> 'project'))",
            params![session_id.0],
            |row| row.get::<_, Option<String>>(0),
        )
        .optional()
        .map(Option::flatten)
        .map_err(Into::into)
    }

    /// Restrict `session_id` to what `bot_id` allows.
    pub(crate) fn restrict_session(
        &self,
        session_id: &SessionId,
        bot_id: &str,
    ) -> Result<(), ServerError> {
        self.lock().execute(
            "UPDATE sessions SET restricted_by_bot_id = ?1 WHERE id = ?2",
            params![bot_id, session_id.0],
        )?;
        Ok(())
    }
}

impl Database {
    /// The folders of all personal bots.
    pub(crate) fn personal_folders(&self) -> Result<Vec<String>, ServerError> {
        let conn = self.lock();
        let mut stmt = conn.prepare("SELECT path FROM projects WHERE kind <> 'project'")?;
        let rows = stmt.query_map([], |row| row.get(0))?;
        rows.collect::<rusqlite::Result<_>>().map_err(Into::into)
    }

    /// Every session `bot_id` governs.
    pub(crate) fn sessions_of_bot(&self, bot_id: &str) -> Result<Vec<SessionId>, ServerError> {
        let conn = self.lock();
        let mut stmt = conn.prepare(
            "SELECT s.id FROM sessions s WHERE s.restricted_by_bot_id = ?1
              OR s.project_id = (SELECT project_id FROM bots WHERE id = ?1)",
        )?;
        let rows = stmt.query_map(params![bot_id], |row| row.get::<_, String>(0))?;
        Ok(rows.filter_map(|id| id.ok()?.parse().ok()).collect())
    }
}

/// Locking also stops the background commands the bot left running: they were
/// started without the sandbox.
pub(crate) fn stop_processes(state: &crate::AppState, bot_id: &str) {
    use mahcode_core::ProcessHost as _;
    let sessions = state.db.sessions_of_bot(bot_id).unwrap_or_default();
    for process in sessions.into_iter().flat_map(|id| state.processes.list(id)) {
        if process.killable
            && process.status == mahcode_core::ProcessStatus::Running
            && let Err(error) = state.processes.kill(&process.id)
        {
            tracing::warn!(%error, "could not stop a command when locking a bot");
        }
    }
}

/// The restrictions on `session_id`; `None` for unrestricted sessions.
///
/// A failed lookup, or a session whose bot is gone, gets nothing at all.
pub(crate) fn policy_for(db: &Database, session_id: SessionId) -> Option<Policy> {
    let denied = |bot_id: String| Policy {
        bot_id,
        bot_session: None,
        project_id: String::new(),
        folder: PathBuf::from("/nonexistent"),
        permissions: BotPermissions::default(),
        bot_turn: None,
    };
    let bot_id = match db.governing_bot(&session_id) {
        Ok(Some(id)) => id,
        Ok(None) => return None,
        Err(error) => {
            tracing::warn!(%session_id, %error, "could not resolve session restrictions");
            return Some(denied(String::new()));
        }
    };
    let Ok(Some(bot)) = db.get_bot(&bot_id) else {
        return Some(denied(bot_id));
    };
    if bot.kind == BotKind::Project {
        return Some(denied(bot_id));
    }
    let Ok(Some(project)) = db.get_project_by_id(&bot.project_id) else {
        return Some(denied(bot_id));
    };
    let Ok(bot_turn) = db.turn_limit(&session_id) else {
        return Some(denied(bot.id));
    };
    let mut permissions = bot.permissions.unwrap_or_default().effective();
    if let Some(limit) = &bot_turn {
        permissions = limit.apply(permissions);
    }
    Some(Policy {
        bot_id: bot.id,
        bot_session: Some(bot.session_id),
        project_id: bot.project_id,
        folder: PathBuf::from(project.path),
        permissions,
        bot_turn,
    })
}
