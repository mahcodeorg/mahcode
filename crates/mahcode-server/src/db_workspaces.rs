//! Persistence for first-class `workspaces` (§3.3), project workspace columns
//! (§3.2), and session workspace/read-state columns (§3.4).

use chrono::{DateTime, SecondsFormat, Utc};
use rusqlite::{Connection, Error, OptionalExtension, Row, params, types::Type};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use mahcode_core::SessionId;

use crate::db::Database;
use crate::error::ServerError;

const WORKSPACE_COLUMNS: &str = "id, project_id, path, kind, name, display_name, base_ref, \
    parent_workspace_id, created_by_session_id, note, setup_state, pinned_at, archived_at, \
    sort_order, last_activity_at, created_at";

const WORKSPACE_SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS workspaces (
    id TEXT PRIMARY KEY,
    project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    path TEXT NOT NULL UNIQUE,
    kind TEXT NOT NULL,
    name TEXT NOT NULL,
    display_name TEXT,
    base_ref TEXT,
    parent_workspace_id TEXT REFERENCES workspaces(id) ON DELETE SET NULL,
    created_by_session_id TEXT REFERENCES sessions(id) ON DELETE SET NULL,
    note TEXT NOT NULL DEFAULT '',
    setup_state TEXT NOT NULL DEFAULT 'none',
    pinned_at TEXT,
    archived_at TEXT,
    sort_order INTEGER,
    last_activity_at TEXT NOT NULL,
    created_at TEXT NOT NULL,
    UNIQUE(project_id, name)
);
CREATE INDEX IF NOT EXISTS idx_workspaces_project_id ON workspaces(project_id);
CREATE INDEX IF NOT EXISTS idx_workspaces_created_by_session ON workspaces(created_by_session_id);
";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WorkspaceKind {
    Primary,
    Managed,
    External,
}

impl WorkspaceKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Primary => "primary",
            Self::Managed => "managed",
            Self::External => "external",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "primary" => Some(Self::Primary),
            "managed" => Some(Self::Managed),
            "external" => Some(Self::External),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WorkspaceSetupState {
    None,
    Running,
    Ok,
    Failed,
}

impl WorkspaceSetupState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Running => "running",
            Self::Ok => "ok",
            Self::Failed => "failed",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "none" => Some(Self::None),
            "running" => Some(Self::Running),
            "ok" => Some(Self::Ok),
            "failed" => Some(Self::Failed),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkspaceGitSummary {
    pub branch: Option<String>,
    pub ahead: u32,
    pub behind: u32,
    pub dirty_files: u32,
    pub insertions: u32,
    pub deletions: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkspaceRecord {
    pub id: String,
    pub project_id: String,
    pub path: String,
    pub kind: WorkspaceKind,
    pub name: String,
    pub display_name: Option<String>,
    pub base_ref: Option<String>,
    pub parent_workspace_id: Option<String>,
    pub created_by_session_id: Option<String>,
    pub note: String,
    pub setup_state: WorkspaceSetupState,
    pub pinned_at: Option<String>,
    pub archived_at: Option<String>,
    pub sort_order: Option<i64>,
    pub last_activity_at: String,
    pub created_at: String,
    pub git: Option<WorkspaceGitSummary>,
}

/// `created_by_session_id` references `sessions(id)`, which stores UUIDs as
/// blobs; read it back (blob or legacy text) as the canonical string form.
fn session_ref_from_row(row: &rusqlite::Row<'_>, idx: usize) -> rusqlite::Result<Option<String>> {
    use rusqlite::types::ValueRef;
    Ok(match row.get_ref(idx)? {
        ValueRef::Null => None,
        ValueRef::Blob(bytes) => Uuid::from_slice(bytes).ok().map(|u| u.to_string()),
        ValueRef::Text(text) => Some(String::from_utf8_lossy(text).into_owned()),
        _ => None,
    })
}

pub struct NewWorkspace<'a> {
    pub project_id: &'a str,
    pub path: &'a str,
    pub kind: WorkspaceKind,
    pub name: &'a str,
    pub display_name: Option<&'a str>,
    pub base_ref: Option<&'a str>,
    pub parent_workspace_id: Option<&'a str>,
    pub created_by_session_id: Option<&'a str>,
    pub note: &'a str,
    pub setup_state: WorkspaceSetupState,
    pub sort_order: Option<i64>,
}

#[derive(Debug, Default)]
pub struct WorkspacePatch<'a> {
    pub display_name: Option<Option<&'a str>>,
    pub note: Option<&'a str>,
    pub pinned_at: Option<Option<&'a str>>,
    pub archived_at: Option<Option<&'a str>>,
    pub sort_order: Option<Option<i64>>,
    pub setup_state: Option<WorkspaceSetupState>,
    pub last_activity_at: Option<&'a str>,
}

fn now_ts() -> String {
    Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true)
}

fn column_exists(conn: &Connection, table: &str, column: &str) -> Result<bool, ServerError> {
    let mut stmt = conn.prepare(&format!("PRAGMA table_info({table})"))?;
    let cols = stmt.query_map([], |row| row.get::<_, String>(1))?;
    Ok(cols
        .collect::<rusqlite::Result<Vec<_>>>()?
        .iter()
        .any(|name| name == column))
}

fn add_column_if_missing(
    conn: &Connection,
    table: &str,
    column: &str,
    definition: &str,
) -> Result<(), ServerError> {
    if !column_exists(conn, table, column)? {
        conn.execute(
            &format!("ALTER TABLE {table} ADD COLUMN {column} {definition}"),
            [],
        )?;
    }
    Ok(())
}

/// Idempotent schema migration + backfill for workspaces (§3.2, §3.3, §3.4).
pub(crate) fn migrate_workspaces(conn: &Connection) -> Result<(), ServerError> {
    conn.execute_batch(WORKSPACE_SCHEMA)?;

    for (col, def) in [
        ("icon", "TEXT"),
        ("sort_order", "INTEGER"),
        ("base_ref", "TEXT"),
        ("setup_script", "TEXT"),
        ("hidden_at", "TEXT"),
        ("parent_project_id", "TEXT"),
    ] {
        add_column_if_missing(conn, "projects", col, def)?;
    }

    add_column_if_missing(
        conn,
        "sessions",
        "workspace_id",
        "TEXT REFERENCES workspaces(id) ON DELETE SET NULL",
    )?;
    add_column_if_missing(conn, "sessions", "last_read_at", "TEXT")?;
    add_column_if_missing(conn, "workspaces", "owned_branch", "TEXT")?;

    backfill_workspaces(conn)?;
    crate::db_layouts::migrate_layouts(conn)?;
    crate::db_message_origin::migrate_message_origin(conn)?;
    crate::db_migrations_permissions::migrate_permissions(conn)?;
    crate::db_migrations_review::migrate_review_notes(conn)?;
    crate::db_usage::migrate_usage(conn)?;
    Ok(())
}

fn slug_from_path(path: &str, fallback: &str) -> String {
    let base = std::path::Path::new(path)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or(fallback);
    let slug: String = base
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect();
    let trimmed = slug.trim_matches('-');
    if trimmed.is_empty() {
        fallback.to_string()
    } else {
        trimmed.to_string()
    }
}

fn unique_name_for_project(
    conn: &Connection,
    project_id: &str,
    base: &str,
) -> Result<String, ServerError> {
    let mut candidate = base.to_string();
    let mut idx = 2usize;
    loop {
        let taken: bool = conn
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM workspaces WHERE project_id = ?1 AND name = ?2)",
                params![project_id, candidate],
                |row| row.get(0),
            )
            .map_err(ServerError::Sqlite)?;
        if !taken {
            return Ok(candidate);
        }
        candidate = format!("{base}-{idx}");
        idx += 1;
    }
}

fn ensure_primary_row(
    conn: &Connection,
    project_id: &str,
    project_path: &str,
) -> Result<String, ServerError> {
    if let Some(existing) = conn
        .query_row(
            "SELECT id FROM workspaces WHERE project_id = ?1 AND kind = 'primary' LIMIT 1",
            params![project_id],
            |row| row.get::<_, String>(0),
        )
        .optional()?
    {
        return Ok(existing);
    }
    // `path` is globally UNIQUE: when another project already owns this directory
    // (a project registered at a worktree path), reuse that row rather than fail the
    // insert, which would break session creation and startup backfill.
    if let Some(existing) = conn
        .query_row(
            "SELECT id FROM workspaces WHERE path = ?1 \
             ORDER BY (project_id = ?2) DESC LIMIT 1",
            params![project_path, project_id],
            |row| row.get::<_, String>(0),
        )
        .optional()?
    {
        return Ok(existing);
    }

    let id = Uuid::new_v4().to_string();
    let base_name = slug_from_path(project_path, "primary");
    let name = unique_name_for_project(conn, project_id, &base_name)?;
    let now = now_ts();
    conn.execute(
        "INSERT INTO workspaces (id, project_id, path, kind, name, note, setup_state, \
         sort_order, last_activity_at, created_at) \
         VALUES (?1, ?2, ?3, 'primary', ?4, '', 'none', 0, ?5, ?5)",
        params![id, project_id, project_path, name, now],
    )?;
    Ok(id)
}

fn ensure_backfill_workspace(
    conn: &Connection,
    project_id: &str,
    working_dir: &str,
    fallback_id: &str,
) -> Result<String, ServerError> {
    if let Some(existing) = conn
        .query_row(
            "SELECT id FROM workspaces WHERE path = ?1 AND project_id = ?2 LIMIT 1",
            params![working_dir, project_id],
            |row| row.get::<_, String>(0),
        )
        .optional()?
    {
        return Ok(existing);
    }
    // `path` is globally unique: a directory already owned by another project's
    // workspace must not be claimed here, so the session lands in `fallback_id`.
    let owned_elsewhere: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM workspaces WHERE path = ?1)",
        params![working_dir],
        |row| row.get(0),
    )?;
    if owned_elsewhere {
        return Ok(fallback_id.to_string());
    }

    let id = Uuid::new_v4().to_string();
    let base_name = slug_from_path(working_dir, "workspace");
    let name = unique_name_for_project(conn, project_id, &base_name)?;
    let now = now_ts();
    conn.execute(
        "INSERT INTO workspaces (id, project_id, path, kind, name, note, setup_state, \
         last_activity_at, created_at) \
         VALUES (?1, ?2, ?3, 'managed', ?4, '', 'none', ?5, ?5)",
        params![id, project_id, working_dir, name, now],
    )?;
    Ok(id)
}

fn backfill_workspaces(conn: &Connection) -> Result<(), ServerError> {
    let projects: Vec<(String, String)> = {
        let mut stmt = conn.prepare("SELECT id, path FROM projects")?;
        stmt.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
            .collect::<rusqlite::Result<Vec<_>>>()?
    };

    for (project_id, project_path) in &projects {
        let primary_id = ensure_primary_row(conn, project_id, project_path)?;
        let sessions: Vec<(rusqlite::types::Value, Option<String>)> = {
            let mut stmt = conn.prepare(
                "SELECT id, working_dir FROM sessions WHERE project_id = ?1 AND workspace_id IS NULL",
            )?;
            stmt.query_map(params![project_id], |row| Ok((row.get(0)?, row.get(1)?)))?
                .collect::<rusqlite::Result<Vec<_>>>()?
        };
        for (session_id, working_dir) in sessions {
            let ws_id = match working_dir.as_deref().map(str::trim) {
                None | Some("") => primary_id.clone(),
                Some(dir) if dir == project_path => primary_id.clone(),
                Some(dir) => ensure_backfill_workspace(conn, project_id, dir, &primary_id)?,
            };
            conn.execute(
                "UPDATE sessions SET workspace_id = ?1 WHERE id = ?2 AND workspace_id IS NULL",
                params![ws_id, session_id],
            )?;
        }
    }
    Ok(())
}

fn workspace_from_row(row: &Row<'_>) -> rusqlite::Result<WorkspaceRecord> {
    let kind_raw: String = row.get(3)?;
    let kind = WorkspaceKind::parse(&kind_raw)
        .ok_or_else(|| Error::InvalidColumnType(3, "workspace_kind".into(), Type::Text))?;
    let setup_raw: String = row.get(10)?;
    let setup_state = WorkspaceSetupState::parse(&setup_raw)
        .ok_or_else(|| Error::InvalidColumnType(10, "setup_state".into(), Type::Text))?;
    let path: String = row.get(2)?;
    let display_name: Option<String> = row.get(5)?;
    let display_name = display_name.or_else(|| {
        (kind != WorkspaceKind::Managed)
            .then(|| crate::workspace_names::folder_display_name(&path))
            .flatten()
    });
    Ok(WorkspaceRecord {
        id: row.get(0)?,
        project_id: row.get(1)?,
        path,
        kind,
        name: row.get(4)?,
        display_name,
        base_ref: row.get(6)?,
        parent_workspace_id: row.get(7)?,
        created_by_session_id: session_ref_from_row(row, 8)?,
        note: row.get(9)?,
        setup_state,
        pinned_at: row.get(11)?,
        archived_at: row.get(12)?,
        sort_order: row.get(13)?,
        last_activity_at: row.get(14)?,
        created_at: row.get(15)?,
        git: None,
    })
}

impl Database {
    pub fn ensure_primary_workspace(&self, project_id: &str) -> Result<WorkspaceRecord, ServerError> {
        let conn = self.lock();
        let project_path: String = conn
            .query_row(
                "SELECT path FROM projects WHERE id = ?1",
                params![project_id],
                |row| row.get(0),
            )
            .optional()?
            .ok_or_else(|| ServerError::NotFoundProject(project_id.to_string()))?;
        let id = ensure_primary_row(&conn, project_id, &project_path)?;
        conn.query_row(
            &format!("SELECT {WORKSPACE_COLUMNS} FROM workspaces WHERE id = ?1"),
            params![id],
            workspace_from_row,
        )
        .map_err(ServerError::Sqlite)
    }

    pub fn list_workspaces(
        &self,
        project_id: &str,
        include_external: bool,
        include_archived: bool,
    ) -> Result<Vec<WorkspaceRecord>, ServerError> {
        let conn = self.lock();
        let mut clauses = vec!["project_id = ?1"];
        if !include_external {
            clauses.push("kind != 'external'");
        }
        if !include_archived {
            clauses.push("archived_at IS NULL");
        }
        let sql = format!(
            "SELECT {WORKSPACE_COLUMNS} FROM workspaces WHERE {} \
             ORDER BY CASE kind WHEN 'primary' THEN 0 ELSE 1 END, \
             COALESCE(sort_order, 2147483647), last_activity_at DESC",
            clauses.join(" AND ")
        );
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt
            .query_map(params![project_id], workspace_from_row)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    pub fn get_workspace(&self, id: &str) -> Result<Option<WorkspaceRecord>, ServerError> {
        let conn = self.lock();
        conn.query_row(
            &format!("SELECT {WORKSPACE_COLUMNS} FROM workspaces WHERE id = ?1"),
            params![id],
            workspace_from_row,
        )
        .optional()
        .map_err(ServerError::Sqlite)
    }

    pub fn insert_workspace(&self, new: &NewWorkspace<'_>) -> Result<WorkspaceRecord, ServerError> {
        let conn = self.lock();
        let id = Uuid::new_v4().to_string();
        let now = now_ts();
        conn.execute(
            "INSERT INTO workspaces (id, project_id, path, kind, name, display_name, base_ref, \
             parent_workspace_id, created_by_session_id, note, setup_state, sort_order, \
             last_activity_at, created_at) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?13)",
            params![
                id,
                new.project_id,
                new.path,
                new.kind.as_str(),
                new.name,
                new.display_name,
                new.base_ref,
                new.parent_workspace_id,
                new.created_by_session_id.and_then(|id| Uuid::parse_str(id).ok()),
                new.note,
                new.setup_state.as_str(),
                new.sort_order,
                now,
            ],
        )?;
        conn.query_row(
            &format!("SELECT {WORKSPACE_COLUMNS} FROM workspaces WHERE id = ?1"),
            params![id],
            workspace_from_row,
        )
        .map_err(ServerError::Sqlite)
    }

    pub fn update_workspace(
        &self,
        id: &str,
        patch: &WorkspacePatch<'_>,
    ) -> Result<Option<WorkspaceRecord>, ServerError> {
        let conn = self.lock();
        let current = conn
            .query_row(
                &format!("SELECT {WORKSPACE_COLUMNS} FROM workspaces WHERE id = ?1"),
                params![id],
                workspace_from_row,
            )
            .optional()?;
        let Some(mut row) = current else {
            return Ok(None);
        };
        if let Some(display_name) = patch.display_name {
            row.display_name = display_name.map(str::to_string);
        }
        if let Some(note) = patch.note {
            row.note = note.to_string();
        }
        if let Some(pinned_at) = patch.pinned_at {
            row.pinned_at = pinned_at.map(str::to_string);
        }
        if let Some(archived_at) = patch.archived_at {
            row.archived_at = archived_at.map(str::to_string);
        }
        if let Some(sort_order) = patch.sort_order {
            row.sort_order = sort_order;
        }
        if let Some(setup_state) = patch.setup_state {
            row.setup_state = setup_state;
        }
        if let Some(last_activity_at) = patch.last_activity_at {
            row.last_activity_at = last_activity_at.to_string();
        }
        conn.execute(
            "UPDATE workspaces SET display_name = ?1, note = ?2, pinned_at = ?3, archived_at = ?4, \
             sort_order = ?5, setup_state = ?6, last_activity_at = ?7 WHERE id = ?8",
            params![
                row.display_name,
                row.note,
                row.pinned_at,
                row.archived_at,
                row.sort_order,
                row.setup_state.as_str(),
                row.last_activity_at,
                id,
            ],
        )?;
        Ok(Some(row))
    }

    pub fn delete_workspace_row(
        &self,
        id: &str,
        detach_to: Option<&str>,
    ) -> Result<bool, ServerError> {
        let conn = self.lock();
        if let Some(target_id) = detach_to {
            // Move `working_dir` too, or backfill would resurrect a managed
            // workspace at the deleted path on the next restart.
            conn.execute(
                "UPDATE sessions SET workspace_id = ?1, \
                 working_dir = (SELECT path FROM workspaces WHERE id = ?1) \
                 WHERE workspace_id = ?2",
                params![target_id, id],
            )?;
        }
        let affected = conn.execute("DELETE FROM workspaces WHERE id = ?1", params![id])?;
        Ok(affected > 0)
    }

    /// Record the branch mahcode created for a managed workspace.
    pub fn set_workspace_owned_branch(&self, id: &str, branch: &str) -> Result<(), ServerError> {
        let conn = self.lock();
        conn.execute(
            "UPDATE workspaces SET owned_branch = ?1 WHERE id = ?2",
            params![branch, id],
        )?;
        Ok(())
    }

    /// Branch mahcode created for this workspace, if any (never exposed in the API).
    pub fn workspace_owned_branch(&self, id: &str) -> Result<Option<String>, ServerError> {
        let conn = self.lock();
        Ok(conn
            .query_row(
                "SELECT owned_branch FROM workspaces WHERE id = ?1",
                params![id],
                |row| row.get::<_, Option<String>>(0),
            )
            .optional()?
            .flatten())
    }

    /// Ids and statuses of every session assigned to the workspace.
    pub fn workspace_session_states(
        &self,
        workspace_id: &str,
    ) -> Result<Vec<(SessionId, String)>, ServerError> {
        let conn = self.lock();
        let mut stmt = conn.prepare("SELECT id, status FROM sessions WHERE workspace_id = ?1")?;
        let rows = stmt
            .query_map(params![workspace_id], |row| {
                Ok((SessionId(row.get::<_, Uuid>(0)?), row.get::<_, String>(1)?))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    pub fn set_session_read_at(
        &self,
        session_id: SessionId,
        at: Option<DateTime<Utc>>,
    ) -> Result<bool, ServerError> {
        let conn = self.lock();
        // Same precision as `status_changed_at`: truncating to milliseconds left a
        // session unread when it was read within the millisecond it changed.
        let formatted = at.map(|t| t.to_rfc3339_opts(SecondsFormat::Micros, true));
        let affected = conn.execute(
            "UPDATE sessions SET last_read_at = ?1 WHERE id = ?2",
            params![formatted, session_id.0],
        )?;
        Ok(affected > 0)
    }

    pub fn assign_session_to_workspace(
        &self,
        session_id: &SessionId,
        workspace_id: &str,
    ) -> Result<(), ServerError> {
        let conn = self.lock();
        conn.execute(
            "UPDATE sessions SET workspace_id = ?1 WHERE id = ?2",
            params![workspace_id, session_id.0],
        )?;
        Ok(())
    }
}

/// Assign a newly inserted session to its project's primary workspace (best-effort
/// helper called from `Database::insert_session`).
pub(crate) fn assign_default_workspace_locked(
    conn: &Connection,
    session_id: &SessionId,
    project_id: &str,
) -> Result<(), ServerError> {
    let Some(project_path) = conn
        .query_row(
            "SELECT path FROM projects WHERE id = ?1",
            params![project_id],
            |row| row.get::<_, String>(0),
        )
        .optional()?
    else {
        return Ok(());
    };
    let primary_id = ensure_primary_row(conn, project_id, &project_path)?;
    conn.execute(
        "UPDATE sessions SET workspace_id = ?1 WHERE id = ?2 AND workspace_id IS NULL",
        params![primary_id, session_id.0],
    )?;
    Ok(())
}
