//! SQLite store of the devices that want pushes.

use chrono::Utc;
use mahcode_core::SessionId;
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::push_types::{PushEnvironment, PushKind, PushPlatform};
use crate::{Database, ServerError};

/// Devices kept; a new one beyond this replaces the longest unused.
pub(crate) const MAX_PUSH_DEVICES: usize = 16;

/// A switch of a device. `turn_failed` belongs to `TurnFinished`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum DeviceKind {
    TurnFinished,
    NeedsInput,
    Permission,
}

impl DeviceKind {
    pub(crate) const ALL: [Self; 3] = [Self::TurnFinished, Self::NeedsInput, Self::Permission];

    pub(crate) fn of(kind: PushKind) -> Self {
        match kind {
            // A test goes out whatever the switches say.
            PushKind::TurnFinished | PushKind::TurnFailed | PushKind::Test => Self::TurnFinished,
            PushKind::NeedsInput => Self::NeedsInput,
            PushKind::Permission => Self::Permission,
        }
    }
}

/// A stored device. It holds the full token, so it has no `Debug` and is
/// never serialized; clients get [`PushDeviceView`].
#[derive(Clone)]
pub(crate) struct PushDeviceRow {
    pub id: String,
    pub platform: PushPlatform,
    pub token: String,
    pub app_id: String,
    pub environment: PushEnvironment,
    pub device_name: Option<String>,
    pub include_title: bool,
    pub kinds: Vec<DeviceKind>,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Serialize)]
pub(crate) struct PushDeviceView {
    pub id: String,
    pub platform: PushPlatform,
    pub token_suffix: String,
    pub app_id: String,
    pub environment: PushEnvironment,
    pub device_name: Option<String>,
    pub include_title: bool,
    pub kinds: Vec<DeviceKind>,
    pub created_at: i64,
    pub updated_at: i64,
}

impl From<PushDeviceRow> for PushDeviceView {
    fn from(row: PushDeviceRow) -> Self {
        // Registered tokens are ASCII and at least 32 long.
        let suffix = row.token[row.token.len().saturating_sub(6)..].to_string();
        Self {
            id: row.id,
            platform: row.platform,
            token_suffix: suffix,
            app_id: row.app_id,
            environment: row.environment,
            device_name: row.device_name,
            include_title: row.include_title,
            kinds: row.kinds,
            created_at: row.created_at,
            updated_at: row.updated_at,
        }
    }
}

/// Parameters of a registration.
pub(crate) struct PushRegistration<'a> {
    pub platform: PushPlatform,
    pub token: &'a str,
    pub app_id: &'a str,
    pub environment: PushEnvironment,
    pub device_name: Option<&'a str>,
    /// `None` keeps what the device had.
    pub include_title: Option<bool>,
    pub kinds: Option<&'a [DeviceKind]>,
    /// The paired device that registered it, when it came through the relay.
    pub relay_device_id: Option<&'a str>,
}

pub(crate) fn migrate_push_devices(conn: &Connection) -> Result<(), ServerError> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS push_devices (
           id TEXT PRIMARY KEY, platform TEXT NOT NULL, token TEXT NOT NULL,
           app_id TEXT NOT NULL, environment TEXT NOT NULL, device_name TEXT,
           include_title INTEGER NOT NULL DEFAULT 0, kinds TEXT NOT NULL,
           relay_device_id TEXT,
           created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL,
           UNIQUE (platform, token));",
    )?;
    Ok(())
}

const COLUMNS: &str = "id, platform, token, app_id, environment, device_name, include_title, \
                       kinds, created_at, updated_at";

fn from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<PushDeviceRow> {
    let invalid = |column| {
        rusqlite::Error::InvalidColumnType(column, "push".into(), rusqlite::types::Type::Text)
    };
    Ok(PushDeviceRow {
        id: row.get(0)?,
        platform: PushPlatform::parse(&row.get::<_, String>(1)?).ok_or_else(|| invalid(1))?,
        token: row.get(2)?,
        app_id: row.get(3)?,
        environment: PushEnvironment::parse(&row.get::<_, String>(4)?).ok_or_else(|| invalid(4))?,
        device_name: row.get(5)?,
        include_title: row.get(6)?,
        kinds: serde_json::from_str(&row.get::<_, String>(7)?).map_err(|_| invalid(7))?,
        created_at: row.get(8)?,
        updated_at: row.get(9)?,
    })
}

fn kinds_text(kinds: &[DeviceKind]) -> String {
    let unique: Vec<DeviceKind> = DeviceKind::ALL
        .into_iter()
        .filter(|kind| kinds.contains(kind))
        .collect();
    serde_json::to_string(&unique).unwrap_or_else(|_| "[]".to_string())
}

fn find(conn: &Connection, id: &str) -> Result<Option<PushDeviceRow>, ServerError> {
    Ok(conn
        .query_row(
            &format!("SELECT {COLUMNS} FROM push_devices WHERE id = ?1"),
            [id],
            from_row,
        )
        .optional()?)
}

impl Database {
    /// Insert a device, or update the one with the same platform and token.
    pub(crate) fn register_push_device(
        &self,
        input: PushRegistration<'_>,
    ) -> Result<PushDeviceRow, ServerError> {
        let now = Utc::now().timestamp();
        let conn = self.lock();
        conn.execute(
            "INSERT INTO push_devices (id, platform, token, app_id, environment, device_name,
               include_title, kinds, relay_device_id, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, COALESCE(?7, 0), COALESCE(?8, ?11), ?9, ?10, ?10)
             ON CONFLICT (platform, token) DO UPDATE SET
               app_id = ?4, environment = ?5, device_name = COALESCE(?6, device_name),
               include_title = COALESCE(?7, include_title), kinds = COALESCE(?8, kinds),
               relay_device_id = COALESCE(?9, relay_device_id), updated_at = ?10",
            params![
                Uuid::new_v4().to_string(),
                input.platform.as_str(),
                input.token,
                input.app_id,
                input.environment.as_str(),
                input.device_name,
                input.include_title,
                input.kinds.map(kinds_text),
                input.relay_device_id,
                now,
                kinds_text(&DeviceKind::ALL),
            ],
        )?;
        let row = conn.query_row(
            &format!("SELECT {COLUMNS} FROM push_devices WHERE platform = ?1 AND token = ?2"),
            params![input.platform.as_str(), input.token],
            from_row,
        )?;
        conn.execute(
            "DELETE FROM push_devices WHERE id != ?1 AND id NOT IN (
               SELECT id FROM push_devices WHERE id != ?1
               ORDER BY updated_at DESC, rowid DESC LIMIT ?2)",
            params![row.id, MAX_PUSH_DEVICES as i64 - 1],
        )?;
        Ok(row)
    }

    pub(crate) fn push_devices(&self) -> Result<Vec<PushDeviceRow>, ServerError> {
        let conn = self.lock();
        let mut statement = conn.prepare(&format!(
            "SELECT {COLUMNS} FROM push_devices ORDER BY created_at, rowid"
        ))?;
        let rows = statement.query_map([], from_row)?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    pub(crate) fn has_push_devices(&self) -> Result<bool, ServerError> {
        Ok(self
            .lock()
            .query_row("SELECT EXISTS(SELECT 1 FROM push_devices)", [], |row| {
                row.get(0)
            })?)
    }

    /// Whether a subagent of `id`, at any depth, is running.
    pub(crate) fn has_running_subagents(&self, id: &SessionId) -> Result<bool, ServerError> {
        Ok(self.lock().query_row(
            "WITH RECURSIVE below(id) AS (
               SELECT id FROM sessions WHERE parent_session_id = ?1
               UNION
               SELECT s.id FROM sessions s JOIN below ON s.parent_session_id = below.id)
             SELECT EXISTS(SELECT 1 FROM sessions JOIN below USING (id)
                           WHERE status = 'running')",
            [id.0],
            |row| row.get(0),
        )?)
    }

    pub(crate) fn push_device(&self, id: &str) -> Result<Option<PushDeviceRow>, ServerError> {
        find(&self.lock(), id)
    }

    /// Change the switches of a device; `None` leaves one as it is.
    pub(crate) fn update_push_device(
        &self,
        id: &str,
        include_title: Option<bool>,
        kinds: Option<&[DeviceKind]>,
    ) -> Result<Option<PushDeviceRow>, ServerError> {
        let conn = self.lock();
        conn.execute(
            "UPDATE push_devices SET include_title = COALESCE(?2, include_title),
               kinds = COALESCE(?3, kinds), updated_at = ?4 WHERE id = ?1",
            params![
                id,
                include_title,
                kinds.map(kinds_text),
                Utc::now().timestamp()
            ],
        )?;
        find(&conn, id)
    }

    pub(crate) fn delete_push_device(&self, id: &str) -> Result<bool, ServerError> {
        Ok(self
            .lock()
            .execute("DELETE FROM push_devices WHERE id = ?1", [id])?
            > 0)
    }

    /// Drop a device the push service refused, unless it has a new token by now.
    pub(crate) fn delete_dead_push_device(
        &self,
        id: &str,
        token: &str,
    ) -> Result<bool, ServerError> {
        Ok(self.lock().execute(
            "DELETE FROM push_devices WHERE id = ?1 AND token = ?2",
            params![id, token],
        )? > 0)
    }

    pub(crate) fn set_push_environment(
        &self,
        id: &str,
        environment: PushEnvironment,
    ) -> Result<(), ServerError> {
        self.lock().execute(
            "UPDATE push_devices SET environment = ?2 WHERE id = ?1",
            params![id, environment.as_str()],
        )?;
        Ok(())
    }
}
