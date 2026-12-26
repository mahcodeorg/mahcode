//! `SessionRecord` wire/persistence model and SQLite row mapper, extracted from
//! `db.rs` so `db.rs` stays well under the 1,000-line cap.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use mahcode_core::{SessionId, SessionStatus};

use super::{status_from_string, timestamp_to_datetime};

/// A persisted session record (metadata only; messages live in their own
/// table).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SessionRecord {
    pub id: SessionId,
    pub project_id: String,
    pub parent_session_id: Option<SessionId>,
    pub agent: String,
    pub title: Option<String>,
    pub status: SessionStatus,
    #[serde(default)]
    pub selected_model: Option<String>,
    #[serde(default)]
    pub model_selected_at: Option<DateTime<Utc>>,
    /// Outcome of the most recent completed main-agent run.
    #[serde(default)]
    pub last_outcome: Option<String>,
    /// mahcode's native inference identity persisted for this conversation.
    /// It is internal metadata and is not serialized to API clients.
    #[serde(default, skip_serializing)]
    pub inference_session_id: Option<String>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    #[serde(default)]
    pub status_changed_at: Option<DateTime<Utc>>,
    /// When the session was pinned as a favorite; `None` when unpinned.
    #[serde(default)]
    pub pinned_at: Option<DateTime<Utc>>,
    /// When the session was archived (hidden by clients); `None` otherwise.
    #[serde(default)]
    pub archived_at: Option<DateTime<Utc>>,
    /// Inactivity TTL in seconds after which the background sweeper deletes
    /// the session tree; `None` keeps it forever. Set only via MCP.
    #[serde(default)]
    pub ttl_seconds: Option<i64>,
    /// Automation that created this session (read-only); `None` otherwise.
    #[serde(default)]
    pub automation_id: Option<String>,
    /// Model id of the engine's own last known model on the external engine
    /// (or the id under which its system context was last established);
    /// `None` when never established. Used to detect mid-session model
    /// switches for external engines.
    #[serde(default)]
    pub external_model: Option<String>,
    #[serde(default)]
    pub external_synced_at: Option<DateTime<Utc>>,
    #[serde(default)]
    pub working_dir: Option<String>,
    #[serde(default)]
    pub last_engine: Option<String>,
    /// Remembered cross-engine migration strategy (`as_is`, `summarize`,
    /// `fresh`), or `None` when the user has not chosen a persistent default.
    #[serde(default)]
    pub migration_strategy: Option<String>,
    /// Per-session summarizing model override for `Summarize` migrations.
    #[serde(default)]
    pub migration_summary_model: Option<String>,
    /// Creating session that this session is attached to for UI grouping.
    #[serde(default)]
    pub owner_session_id: Option<SessionId>,
    /// When `true`, hides this session from the main sidebar and workspace/worktree lists.
    #[serde(default)]
    pub hidden: bool,
    #[serde(default)]
    pub permission_mode: Option<crate::db_migrations_permissions::PermissionMode>,
    /// Workspace that groups this session (§3.3/§3.4).
    #[serde(default)]
    pub workspace_id: Option<String>,
    /// Timestamp when the user last read this session (§3.4).
    #[serde(default)]
    pub last_read_at: Option<DateTime<Utc>>,
    /// Derived unread flag: `status_changed_at > last_read_at` for terminal/idle statuses.
    #[serde(default)]
    pub unread: bool,
    /// Dynamically derived attention state at API boundaries (not persisted in SQLite).
    #[serde(default)]
    pub attention: Option<crate::session_attention::SessionAttention>,
    /// Active quota-limit block metadata when this session hit a provider quota window.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quota_blocked: Option<crate::quota_block::QuotaBlockInfo>,
}

fn parse_optional_rfc3339(raw: Option<String>) -> Option<DateTime<Utc>> {
    raw.and_then(|s| DateTime::parse_from_rfc3339(&s).ok())
        .map(|dt| dt.with_timezone(&Utc))
}

fn compute_unread(
    status: SessionStatus,
    status_changed_at: Option<DateTime<Utc>>,
    last_read_at: Option<DateTime<Utc>>,
) -> bool {
    let eligible = matches!(
        status,
        SessionStatus::Idle | SessionStatus::Completed | SessionStatus::Faulted
    );
    if !eligible {
        return false;
    }
    match (status_changed_at, last_read_at) {
        (Some(changed), Some(read)) => changed > read,
        (Some(_), None) => true,
        (None, _) => false,
    }
}

pub(crate) fn session_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<SessionRecord> {
    let parent: Option<Uuid> = row.get(2)?;
    let status = status_from_string(&row.get::<_, String>(5)?)?;
    let status_changed_at = row
        .get::<_, Option<i64>>(12)?
        .map(timestamp_to_datetime)
        .transpose()?;
    let last_read_at = parse_optional_rfc3339(row.get::<_, Option<String>>(26)?);
    let unread = compute_unread(status, status_changed_at, last_read_at);

    Ok(SessionRecord {
        id: SessionId(row.get(0)?),
        project_id: row.get(1)?,
        parent_session_id: parent.map(SessionId),
        agent: row.get(3)?,
        title: row.get(4)?,
        status,
        selected_model: row.get(6)?,
        model_selected_at: row
            .get::<_, Option<i64>>(7)?
            .map(timestamp_to_datetime)
            .transpose()?,
        last_outcome: row.get(8)?,
        inference_session_id: row.get(9)?,
        created_at: timestamp_to_datetime(row.get::<_, i64>(10)?)?,
        updated_at: timestamp_to_datetime(row.get::<_, i64>(11)?)?,
        status_changed_at,
        pinned_at: row
            .get::<_, Option<i64>>(13)?
            .map(timestamp_to_datetime)
            .transpose()?,
        archived_at: row
            .get::<_, Option<i64>>(14)?
            .map(timestamp_to_datetime)
            .transpose()?,
        ttl_seconds: row.get(15)?,
        automation_id: row.get(16)?,
        external_model: row.get(17)?,
        external_synced_at: row
            .get::<_, Option<i64>>(18)?
            .map(timestamp_to_datetime)
            .transpose()?,
        working_dir: row.get(19)?,
        last_engine: row.get(20)?,
        migration_strategy: row.get(21)?,
        migration_summary_model: row.get(22)?,
        owner_session_id: row.get::<_, Option<Uuid>>(23)?.map(SessionId),
        permission_mode: row
            .get::<_, Option<String>>(24)?
            .as_deref()
            .and_then(crate::db_migrations_permissions::PermissionMode::parse),
        workspace_id: row.get(25)?,
        last_read_at,
        unread,
        attention: None,
        hidden: row.get::<_, i64>(27)? != 0,
        quota_blocked: row
            .get::<_, Option<String>>(28)?
            .and_then(|raw| serde_json::from_str(&raw).ok()),
    })
}
