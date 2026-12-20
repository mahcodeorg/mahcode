//! Persistence, migration, and engine-capability helpers for session
//! permission modes (`sessions.permission_mode` and `default_permission_mode`).

use mahcode_core::SessionId;
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};

use crate::db::{Database, SessionRecord, db_migrations::session_column_exists};
use crate::dispatch_external::{ExternalEngineKind, detect_external_engine};
use crate::error::ServerError;

/// Key in `app_preferences` storing the workspace-wide fallback permission mode.
pub const DEFAULT_PERMISSION_MODE_KEY: &str = "default_permission_mode";

/// Per-session tool/write approval mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum PermissionMode {
    #[serde(rename = "ask")]
    Ask,
    #[serde(rename = "accept-edits")]
    AcceptEdits,
    #[serde(rename = "full-access")]
    #[default]
    FullAccess,
}

impl PermissionMode {
    /// Wire/SQL string representation (`ask` | `accept-edits` | `full-access`).
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Ask => "ask",
            Self::AcceptEdits => "accept-edits",
            Self::FullAccess => "full-access",
        }
    }

    /// Parse a stored or wire permission mode string.
    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "ask" => Some(Self::Ask),
            "accept-edits" => Some(Self::AcceptEdits),
            "full-access" => Some(Self::FullAccess),
            _ => None,
        }
    }
}

/// Idempotent schema migration adding nullable `sessions.permission_mode`.
///
/// `NULL` means inherit `default_permission_mode` (no SQL default so changing
/// the app setting applies to existing sessions without backfill).
pub(crate) fn migrate_permissions(conn: &Connection) -> Result<(), ServerError> {
    if !session_column_exists(conn, "permission_mode")? {
        conn.execute("ALTER TABLE sessions ADD COLUMN permission_mode TEXT", [])?;
    }
    Ok(())
}

/// Determine whether a session currently targets Codex (which does not support
/// interactive `ask` in `codex exec`), or an engine supporting all three modes.
pub(crate) fn is_codex_session(session: &SessionRecord) -> bool {
    if let Some(model) = session.selected_model.as_deref() {
        return matches!(
            detect_external_engine(Some(model), &session.agent, None),
            Some(ExternalEngineKind::Codex)
        );
    }
    if let Some(last_engine) = session.last_engine.as_deref() {
        return matches!(
            last_engine.to_ascii_lowercase().as_str(),
            "codex" | "codex-cli"
        );
    }
    matches!(
        detect_external_engine(None, &session.agent, None),
        Some(ExternalEngineKind::Codex)
    )
}

/// Return the permission modes supported by `session`'s engine.
pub fn supported_permission_modes(session: &SessionRecord) -> Vec<PermissionMode> {
    if is_codex_session(session) {
        vec![PermissionMode::AcceptEdits, PermissionMode::FullAccess]
    } else {
        vec![
            PermissionMode::Ask,
            PermissionMode::AcceptEdits,
            PermissionMode::FullAccess,
        ]
    }
}

/// Resolve the effective permission mode for `session` given the app default.
pub fn resolve_effective_permission_mode(
    session: &SessionRecord,
    default_mode: PermissionMode,
) -> PermissionMode {
    session.permission_mode.unwrap_or(default_mode)
}

impl Database {
    /// Read `default_permission_mode` from `app_preferences`, defaulting to `full-access`.
    pub fn get_default_permission_mode(&self) -> Result<PermissionMode, ServerError> {
        let raw = self.get_preference(DEFAULT_PERMISSION_MODE_KEY)?;
        Ok(raw
            .as_deref()
            .and_then(PermissionMode::parse)
            .unwrap_or(PermissionMode::FullAccess))
    }

    /// Persist `default_permission_mode` into `app_preferences`.
    pub fn set_default_permission_mode(&self, mode: PermissionMode) -> Result<(), ServerError> {
        self.set_preference(DEFAULT_PERMISSION_MODE_KEY, mode.as_str())
    }

    /// Read the raw stored `sessions.permission_mode` for `id` (`None` = inherit).
    pub fn get_session_permission_mode(
        &self,
        id: &SessionId,
    ) -> Result<Option<PermissionMode>, ServerError> {
        let conn = self.lock();
        let raw: Option<Option<String>> = conn
            .query_row(
                "SELECT permission_mode FROM sessions WHERE id = ?1",
                params![id.0],
                |row| row.get(0),
            )
            .optional()?;
        Ok(raw.flatten().as_deref().and_then(PermissionMode::parse))
    }

    /// Update `sessions.permission_mode` for `id` (`None` resets to inherit).
    pub fn set_session_permission_mode(
        &self,
        id: &SessionId,
        mode: Option<PermissionMode>,
    ) -> Result<(), ServerError> {
        let conn = self.lock();
        conn.execute(
            "UPDATE sessions SET permission_mode = ?1 WHERE id = ?2",
            params![mode.map(PermissionMode::as_str), id.0],
        )?;
        Ok(())
    }
}
