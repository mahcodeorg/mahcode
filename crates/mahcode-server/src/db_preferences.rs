//! Key-value user/client preferences persisted in SQLite.

use rusqlite::{OptionalExtension, params};

use super::{Database, ServerError};

impl Database {
    /// Ensure the `app_preferences` table exists and read a stored value by key.
    pub fn get_preference(&self, key: &str) -> Result<Option<String>, ServerError> {
        let conn = self.lock();
        conn.execute(
            "CREATE TABLE IF NOT EXISTS app_preferences (key TEXT PRIMARY KEY, value TEXT NOT NULL)",
            [],
        )?;
        let value = conn
            .query_row(
                "SELECT value FROM app_preferences WHERE key = ?1",
                params![key],
                |row| row.get(0),
            )
            .optional()?;
        Ok(value)
    }

    /// Ensure the `app_preferences` table exists and upsert a key-value pair.
    pub fn set_preference(&self, key: &str, value: &str) -> Result<(), ServerError> {
        let conn = self.lock();
        conn.execute(
            "CREATE TABLE IF NOT EXISTS app_preferences (key TEXT PRIMARY KEY, value TEXT NOT NULL)",
            [],
        )?;
        conn.execute(
            "INSERT INTO app_preferences (key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, value],
        )?;
        Ok(())
    }

    /// Delete a stored preference by key (no-op if absent).
    pub fn delete_preference(&self, key: &str) -> Result<(), ServerError> {
        let conn = self.lock();
        conn.execute(
            "CREATE TABLE IF NOT EXISTS app_preferences (key TEXT PRIMARY KEY, value TEXT NOT NULL)",
            [],
        )?;
        conn.execute("DELETE FROM app_preferences WHERE key = ?1", params![key])?;
        Ok(())
    }
}
