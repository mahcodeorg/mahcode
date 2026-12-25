//! What a turn started by another bot's message may do.
//!
//! Only a person's or the owner's own message gives a turn the bot's switches.
//! A message from another bot carries the sender's switches of that moment;
//! the turn that takes it gets the intersection of both, never more. The limit
//! is stored per message, taken over by the turn (`sessions.bot_turn`) and read
//! by [`super::policy_for`], so every tool gate sees it. Work that outlives the
//! turn and starts a new one (schedules) stores it too. Commands and "Work with
//! mahcode" are off in such a turn whatever the switches say: what they start
//! would later report back with the bot's full rights.

use mahcode_core::{MessageId, SessionId};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};

use crate::db::Database;
use crate::error::ServerError;

use super::permissions::BotPermissions;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct TurnLimit {
    /// The most the sender could do.
    pub cap: BotPermissions,
    /// Bot-to-bot messages since a person last wrote.
    pub hops: u32,
}

impl TurnLimit {
    /// The switches of a turn of a bot whose own are `own`.
    pub fn apply(&self, own: BotPermissions) -> BotPermissions {
        let mut turn = own.intersect(self.cap);
        turn.commands = false;
        turn.mahcode = false;
        turn.effective()
    }

    /// The lowest of two.
    fn and(self, other: Self) -> Self {
        Self { cap: self.cap.intersect(other.cap), hops: self.hops.max(other.hops) }
    }
}

pub(crate) fn migrate(conn: &Connection) -> Result<(), ServerError> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS message_limits (message_id TEXT PRIMARY KEY, limit_json TEXT NOT NULL);
         CREATE TABLE IF NOT EXISTS automation_limits (automation_id TEXT PRIMARY KEY, limit_json TEXT NOT NULL);",
    )?;
    Ok(())
}

/// A stored limit that cannot be read allows nothing.
fn parse(raw: String) -> TurnLimit {
    serde_json::from_str(&raw)
        .unwrap_or(TurnLimit { cap: BotPermissions::default(), hops: u32::MAX })
}

fn encode(limit: &TurnLimit) -> String {
    serde_json::to_string(limit).unwrap_or_default()
}

impl Database {
    fn read_limit(&self, sql: &str, key: &str) -> Result<Option<TurnLimit>, ServerError> {
        let raw: Option<Option<String>> =
            self.lock().query_row(sql, params![key], |row| row.get(0)).optional()?;
        Ok(raw.flatten().map(parse))
    }

    pub(crate) fn limit_message(&self, id: MessageId, limit: &TurnLimit) -> Result<(), ServerError> {
        self.lock().execute(
            "INSERT OR REPLACE INTO message_limits (message_id, limit_json) VALUES (?1, ?2)",
            params![id.0.to_string(), encode(limit)],
        )?;
        Ok(())
    }

    pub(crate) fn message_limit(&self, id: MessageId) -> Result<Option<TurnLimit>, ServerError> {
        self.read_limit(
            "SELECT limit_json FROM message_limits WHERE message_id = ?1",
            &id.0.to_string(),
        )
    }

    pub(crate) fn limit_automation(&self, id: &str, limit: &TurnLimit) -> Result<(), ServerError> {
        self.lock().execute(
            "INSERT OR REPLACE INTO automation_limits (automation_id, limit_json) VALUES (?1, ?2)",
            params![id, encode(limit)],
        )?;
        Ok(())
    }

    pub(crate) fn automation_limit(&self, id: &str) -> Result<Option<TurnLimit>, ServerError> {
        self.read_limit("SELECT limit_json FROM automation_limits WHERE automation_id = ?1", id)
    }

    /// The limit of the session's running (or last) turn.
    pub(crate) fn turn_limit(&self, session: &SessionId) -> Result<Option<TurnLimit>, ServerError> {
        let conn = self.lock();
        let raw: Option<Option<String>> = conn
            .query_row("SELECT bot_turn FROM sessions WHERE id = ?1", params![session.0], |row| {
                row.get(0)
            })
            .optional()?;
        Ok(raw.flatten().map(parse))
    }

    /// A turn starts with `messages`. Any limited one limits all of it; a turn
    /// of none but unlimited new messages lifts the last turn's limit.
    pub(crate) fn begin_turn(
        &self,
        session: &SessionId,
        messages: &[(String, Option<MessageId>)],
    ) -> Result<(), ServerError> {
        let mut limit: Option<TurnLimit> = None;
        let mut fresh = false;
        for (_, id) in messages {
            if let Some(id) = id {
                // A repeat of a delivered message starts no turn.
                if self.message_exists(*id)? {
                    continue;
                }
                if let Some(next) = self.message_limit(*id)? {
                    limit = Some(limit.map_or(next, |held| held.and(next)));
                }
            }
            fresh = true;
        }
        if fresh {
            self.lock().execute(
                "UPDATE sessions SET bot_turn = ?1 WHERE id = ?2",
                params![limit.as_ref().map(encode), session.0],
            )?;
        }
        Ok(())
    }
}
