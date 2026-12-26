//! Which chats a long-term memory came from, so that what a Private chat
//! remembered is never part of a prompt for the General model.

use mahcode_core::SessionId;
use rusqlite::{Connection, params};

use crate::db::Database;
use crate::db_utility::{Section, section_of};
use crate::error::ServerError;

/// Create the table and, the first time, fill it from what is already stored.
pub(crate) fn migrate(conn: &Connection) -> Result<(), ServerError> {
    let exists: bool = conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM sqlite_master WHERE name = 'utility_memory_origins')",
        [],
        |row| row.get(0),
    )?;
    if exists {
        return Ok(());
    }
    // One transaction, so that a half done backfill is run again.
    let tx = conn.unchecked_transaction()?;
    tx.execute_batch(
        "CREATE TABLE utility_memory_origins (
            memory_id TEXT NOT NULL,
            session_id BLOB NOT NULL,
            PRIMARY KEY (memory_id, session_id)
        );",
    )?;
    backfill(&tx)?;
    tx.commit()?;
    Ok(())
}

/// Older memories name their chat in three places: a reflection memory in its
/// evidence, a bot's in the list kept for Private chats, an agent's in the tool
/// call that saved it. The rest have no known source.
fn backfill(conn: &Connection) -> Result<(), ServerError> {
    let evidence: Vec<(String, String)> = {
        let mut stmt = conn.prepare("SELECT id, evidence_json FROM memories")?;
        let rows = stmt.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?;
        rows.collect::<rusqlite::Result<_>>()?
    };
    for (memory_id, json) in evidence {
        let items: Vec<serde_json::Value> = serde_json::from_str(&json).unwrap_or_default();
        for item in items {
            let session = item["session_id"]
                .as_str()
                .and_then(|raw| uuid::Uuid::parse_str(raw).ok());
            if let Some(session) = session {
                insert(conn, &memory_id, &SessionId(session))?;
            }
        }
    }
    conn.execute_batch(
        "INSERT OR IGNORE INTO utility_memory_origins (memory_id, session_id)
         SELECT m.memory_id, b.session_id
         FROM bot_privacy_memories m JOIN bots b ON b.id = m.bot_id
         WHERE b.session_id IS NOT NULL;

         INSERT OR IGNORE INTO utility_memory_origins (memory_id, session_id)
         SELECT m.id, t.session_id
         FROM tool_calls t JOIN memories m ON instr(t.result, m.id) > 0
         WHERE m.source = 'agent' AND t.is_error = 0
           AND ((t.tool_name = 'memory' AND t.result LIKE 'Saved memory:%')
             OR (t.tool_name LIKE '%memory_remember'
                 AND instr(replace(replace(t.result, ' ', ''), '\\', ''), '\"deduped\":true') = 0));",
    )?;
    Ok(())
}

fn insert(conn: &Connection, memory_id: &str, session_id: &SessionId) -> rusqlite::Result<usize> {
    conn.execute(
        "INSERT OR IGNORE INTO utility_memory_origins (memory_id, session_id) VALUES (?1, ?2)",
        params![memory_id, session_id.0],
    )
}

impl Database {
    /// Record that `session_id` wrote this memory.
    pub fn note_memory_origin(
        &self,
        memory_id: &str,
        session_id: &SessionId,
    ) -> Result<(), ServerError> {
        insert(&self.lock(), memory_id, session_id)?;
        Ok(())
    }

    /// Whether any chat that wrote this memory is Private now, or was when it
    /// was deleted. A failed read counts as Private.
    pub fn memory_is_private(&self, memory_id: &str) -> bool {
        let conn = self.lock();
        let private = || -> rusqlite::Result<bool> {
            let mut stmt = conn
                .prepare("SELECT session_id FROM utility_memory_origins WHERE memory_id = ?1")?;
            let origins = stmt.query_map(params![memory_id], |row| row.get(0).map(SessionId))?;
            for origin in origins {
                if section_of(&conn, &origin?)? == Section::Private {
                    return Ok(true);
                }
            }
            Ok(false)
        };
        private().unwrap_or(true)
    }
}

#[cfg(test)]
#[path = "db_utility_memory_tests.rs"]
mod tests;
