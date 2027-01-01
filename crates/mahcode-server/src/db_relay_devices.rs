//! `relay_devices` table access (Phase 12 relay design §6.2).

use chrono::Utc;
use rusqlite::{OptionalExtension, Row, params};

use super::{Database, ServerError};

/// One paired relay device.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RelayDeviceRecord {
    /// Device id (16 hex).
    pub id: String,
    /// Sanitized display name.
    pub name: String,
    /// `android|web|macos|tui`.
    pub platform: String,
    /// X25519 static public key.
    pub public_key: Vec<u8>,
    /// Relay client token id.
    pub token_id: String,
    /// RFC 3339.
    pub created_at: String,
    /// RFC 3339.
    pub last_seen_at: Option<String>,
}

const COLUMNS: &str = "id, name, platform, public_key, token_id, created_at, last_seen_at";

fn from_row(row: &Row<'_>) -> rusqlite::Result<RelayDeviceRecord> {
    Ok(RelayDeviceRecord {
        id: row.get(0)?,
        name: row.get(1)?,
        platform: row.get(2)?,
        public_key: row.get(3)?,
        token_id: row.get(4)?,
        created_at: row.get(5)?,
        last_seen_at: row.get(6)?,
    })
}

impl Database {
    /// Insert a newly paired device.
    pub fn insert_relay_device(&self, device: &RelayDeviceRecord) -> Result<(), ServerError> {
        self.lock().execute(
            "INSERT INTO relay_devices (id, name, platform, public_key, token_id, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                device.id,
                device.name,
                device.platform,
                device.public_key,
                device.token_id,
                device.created_at
            ],
        )?;
        Ok(())
    }

    /// All paired devices, oldest first.
    pub fn list_relay_devices(&self) -> Result<Vec<RelayDeviceRecord>, ServerError> {
        let conn = self.lock();
        let mut statement = conn.prepare(&format!(
            "SELECT {COLUMNS} FROM relay_devices ORDER BY created_at, id"
        ))?;
        let rows = statement.query_map([], from_row)?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    /// Device with this static public key.
    pub fn relay_device_by_key(
        &self,
        key: &[u8],
    ) -> Result<Option<RelayDeviceRecord>, ServerError> {
        Ok(self
            .lock()
            .query_row(
                &format!("SELECT {COLUMNS} FROM relay_devices WHERE public_key = ?1"),
                [key],
                from_row,
            )
            .optional()?)
    }

    /// Delete a device; returns the removed row.
    pub fn delete_relay_device(&self, id: &str) -> Result<Option<RelayDeviceRecord>, ServerError> {
        let conn = self.lock();
        let device = conn
            .query_row(
                &format!("SELECT {COLUMNS} FROM relay_devices WHERE id = ?1"),
                [id],
                from_row,
            )
            .optional()?;
        conn.execute("DELETE FROM relay_devices WHERE id = ?1", [id])?;
        // A revoked phone must not keep getting pushes.
        conn.execute("DELETE FROM push_devices WHERE relay_device_id = ?1", [id])?;
        Ok(device)
    }

    /// Delete every paired device.
    pub fn delete_all_relay_devices(&self) -> Result<(), ServerError> {
        self.lock().execute_batch(
            "DELETE FROM relay_devices;
             DELETE FROM push_devices WHERE relay_device_id IS NOT NULL;",
        )?;
        Ok(())
    }

    /// Refresh `last_seen_at` when older than a minute.
    pub fn touch_relay_device(&self, id: &str) -> Result<(), ServerError> {
        let now = Utc::now();
        let threshold = (now - chrono::Duration::seconds(60)).to_rfc3339();
        self.lock().execute(
            "UPDATE relay_devices SET last_seen_at = ?2
             WHERE id = ?1 AND (last_seen_at IS NULL OR last_seen_at <= ?3)",
            params![id, now.to_rfc3339(), threshold],
        )?;
        Ok(())
    }
}
