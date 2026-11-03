//! Transactional storage for compacted conversation checkpoints.

use mahcode_core::Message;
use rusqlite::params;

use super::{Database, ServerError, role_to_string};

impl Database {
    /// Atomically persist a compacted checkpoint and its continuation instruction.
    pub fn insert_checkpoint_messages(&self, messages: &[Message]) -> Result<(), ServerError> {
        let conn = self.lock();
        let tx = conn.unchecked_transaction()?;
        for message in messages {
            let token_usage = message
                .token_usage
                .as_ref()
                .map(serde_json::to_string)
                .transpose()?;
            tx.execute(
                "INSERT OR IGNORE INTO messages (id, session_id, role, content, thinking, token_usage, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![
                    message.id.0,
                    message.session_id.0,
                    role_to_string(message.role),
                    message.content,
                    message.thinking,
                    token_usage,
                    message.created_at.timestamp_micros()
                ],
            )?;
        }
        tx.commit()?;
        Ok(())
    }
}
