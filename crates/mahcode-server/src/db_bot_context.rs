//! Persistence for Bot Context: items, the change log, the update bookmark,
//! checkpoint snapshots and notes about changes made outside the chat.

use std::collections::HashSet;

use chrono::Utc;
use rusqlite::{Connection, OptionalExtension, Row, params};
use uuid::Uuid;

use crate::bot_context::{ContextChange, ContextItem, Mutation, budget_archive, note_line, render};
use crate::db::Database;
use crate::error::ServerError;

/// Per-bot update progress and bookkeeping.
#[derive(Clone, Debug, Default)]
pub struct ContextState {
    pub bookmark_message_id: Option<String>,
    /// Creation time (µs) of the bookmarked message.
    pub bookmark_at: Option<i64>,
    pub version: i64,
    pub updated_at: Option<i64>,
    pub last_attempt_at: Option<i64>,
    pub last_error: Option<String>,
    /// When the update that left `last_error` failed.
    pub failed_at: Option<i64>,
    /// The first reading of the history has finished; until then the page is
    /// never given to the bot.
    pub built: bool,
    /// Latest checkpoint id (empty before the first) when the update ahead of
    /// the size limit was last started.
    pub limit_cycle: Option<String>,
}

/// Who made a set of changes and what else commits with them.
#[derive(Clone, Copy, Debug)]
pub struct WriteMeta<'a> {
    pub actor: &'a str,
    pub trigger: &'a str,
    /// Advance the bookmark to this message `(id, created_at µs)`.
    pub bookmark: Option<(&'a str, i64)>,
    /// Queue a note so the bot learns about a change made outside its chat.
    pub note: bool,
    /// Mark this change-log entry as undone.
    pub undoes: Option<&'a str>,
    /// This write finishes reading the history.
    pub completes_build: bool,
    /// Skip mechanical `budget_archive()` so an LLM clean-up pass can reduce
    /// the page first.
    pub skip_budget_archive: bool,
}

/// What a committed write did.
#[derive(Debug, Default)]
pub struct WriteResult {
    pub version: i64,
    pub applied: Vec<Mutation>,
}

const ITEM_COLUMNS: &str = "id, section, text, status, pinned, edited_by, source_message_id, \
    source_quote, created_at, updated_at, confirmed_at";

fn item_from_row(row: &Row<'_>) -> rusqlite::Result<ContextItem> {
    Ok(ContextItem {
        id: row.get(0)?,
        section: row.get(1)?,
        text: row.get(2)?,
        status: row.get(3)?,
        pinned: row.get::<_, i64>(4)? != 0,
        edited_by: row.get(5)?,
        source_message_id: row.get(6)?,
        source_quote: row.get(7)?,
        created_at: row.get(8)?,
        updated_at: row.get(9)?,
        confirmed_at: row.get(10)?,
    })
}

fn items_conn(conn: &Connection, bot_id: &str) -> Result<Vec<ContextItem>, ServerError> {
    let mut stmt = conn.prepare(&format!(
        "SELECT {ITEM_COLUMNS} FROM bot_context_items WHERE bot_id = ?1 ORDER BY created_at, rowid"
    ))?;
    let rows = stmt.query_map(params![bot_id], item_from_row)?;
    rows.collect::<rusqlite::Result<Vec<_>>>()
        .map_err(Into::into)
}

fn change_from_row(row: &Row<'_>) -> rusqlite::Result<ContextChange> {
    let item = |raw: Option<String>| raw.and_then(|r| serde_json::from_str(&r).ok());
    Ok(ContextChange {
        id: row.get(0)?,
        item_id: row.get(1)?,
        action: row.get(2)?,
        actor: row.get(3)?,
        trigger: row.get(4)?,
        before: item(row.get(5)?),
        after: item(row.get(6)?),
        quote: row.get(7)?,
        created_at: row.get(8)?,
        undone: row.get::<_, i64>(9)? != 0,
    })
}

const CHANGE_COLUMNS: &str = "id, item_id, action, actor, trigger_kind, before_json, after_json, \
    quote, created_at, undone";

fn apply_conn(conn: &Connection, bot_id: &str, mutation: &Mutation) -> Result<(), ServerError> {
    match (&mutation.before, &mutation.after) {
        (_, Some(item)) => {
            conn.execute(
                &format!(
                    "INSERT INTO bot_context_items (bot_id, {ITEM_COLUMNS}) \
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12) \
                     ON CONFLICT(id) DO UPDATE SET section = excluded.section, text = excluded.text, \
                     status = excluded.status, pinned = excluded.pinned, edited_by = excluded.edited_by, \
                     source_message_id = excluded.source_message_id, source_quote = excluded.source_quote, \
                     created_at = excluded.created_at, updated_at = excluded.updated_at, \
                     confirmed_at = excluded.confirmed_at"
                ),
                params![
                    bot_id,
                    item.id,
                    item.section,
                    item.text,
                    item.status,
                    i64::from(item.pinned),
                    item.edited_by,
                    item.source_message_id,
                    item.source_quote,
                    item.created_at,
                    item.updated_at,
                    item.confirmed_at,
                ],
            )?;
        }
        (Some(item), None) => {
            conn.execute(
                "DELETE FROM bot_context_items WHERE bot_id = ?1 AND id = ?2",
                params![bot_id, item.id],
            )?;
        }
        (None, None) => {}
    }
    Ok(())
}

fn log_conn(
    conn: &Connection,
    bot_id: &str,
    meta: WriteMeta<'_>,
    mutation: &Mutation,
    now: i64,
) -> Result<(), ServerError> {
    let Some(item_id) = mutation
        .after
        .as_ref()
        .or(mutation.before.as_ref())
        .map(|i| i.id.clone())
    else {
        return Ok(());
    };
    let json = |item: &Option<ContextItem>| item.as_ref().map(serde_json::to_string).transpose();
    conn.execute(
        &format!(
            "INSERT INTO bot_context_changes (bot_id, {CHANGE_COLUMNS}) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, 0)"
        ),
        params![
            bot_id,
            Uuid::new_v4().to_string(),
            item_id,
            mutation.action,
            meta.actor,
            meta.trigger,
            json(&mutation.before)?,
            json(&mutation.after)?,
            mutation.quote,
            now,
        ],
    )?;
    Ok(())
}

fn restored_conn(conn: &Connection, bot_id: &str) -> Result<HashSet<String>, ServerError> {
    let mut stmt = conn.prepare(
        "SELECT DISTINCT item_id FROM bot_context_changes
         WHERE bot_id = ?1 AND actor = 'user' AND (action = 'undo' OR
             (json_extract(before_json, '$.status') != 'active'
              AND json_extract(after_json, '$.status') = 'active'))",
    )?;
    let rows = stmt.query_map(params![bot_id], |row| row.get(0))?;
    rows.collect::<rusqlite::Result<_>>().map_err(Into::into)
}

/// Bot Context was switched back on: retry at once, and if much history went
/// by while it was off, read it as a first build again so the stale page is
/// not given to the bot.
pub(crate) fn resume_context(
    conn: &Connection,
    bot_id: &str,
    session_id: &[u8],
    stale_after: usize,
) -> Result<(), ServerError> {
    conn.execute(
        "UPDATE bot_context_state SET last_attempt_at = NULL WHERE bot_id = ?1",
        params![bot_id],
    )?;
    let after: i64 = conn
        .query_row(
            "SELECT COALESCE(bookmark_at, 0) FROM bot_context_state WHERE bot_id = ?1",
            params![bot_id],
            |row| row.get(0),
        )
        .optional()?
        .unwrap_or(0);
    // Roughly what the update would read: long texts and tool output are cut.
    let missed: i64 = conn.query_row(
        "SELECT
           (SELECT COALESCE(SUM(MIN(LENGTH(content), 24000)), 0) FROM messages
             WHERE session_id = ?1 AND created_at > ?2 AND content NOT LIKE '[mahcode:bot-checkpoint]%')
         + (SELECT COALESCE(SUM(MIN(LENGTH(t.arguments) + LENGTH(COALESCE(t.result, '')), 6000)), 0)
              FROM tool_calls t JOIN messages m ON m.id = t.message_id
             WHERE m.session_id = ?1 AND m.created_at > ?2)",
        params![session_id, after],
        |row| row.get(0),
    )?;
    if usize::try_from(missed).unwrap_or(0) <= stale_after {
        return Ok(());
    }
    conn.execute(
        "UPDATE bot_context_state SET built = 0 WHERE bot_id = ?1",
        params![bot_id],
    )?;
    conn.execute(
        "DELETE FROM bot_context_notes WHERE bot_id = ?1 AND message_id IS NULL",
        params![bot_id],
    )?;
    conn.execute(
        "UPDATE bot_checkpoints SET context_snapshot = NULL WHERE session_id = ?1",
        params![session_id],
    )?;
    Ok(())
}

impl Database {
    pub fn context_items(&self, bot_id: &str) -> Result<Vec<ContextItem>, ServerError> {
        items_conn(&self.lock(), bot_id)
    }

    /// Run `plan` against the current items and commit what it returns, the
    /// budget archiving that follows, the change log, the bookmark and any
    /// note in one transaction.
    pub fn context_write(
        &self,
        bot_id: &str,
        meta: WriteMeta<'_>,
        plan: impl FnOnce(&[ContextItem]) -> Result<Vec<Mutation>, ServerError>,
    ) -> Result<WriteResult, ServerError> {
        let conn = self.lock();
        let tx = conn.unchecked_transaction()?;
        let now = Utc::now().timestamp_millis();
        let mut applied = plan(&items_conn(&tx, bot_id)?)?;
        for mutation in &applied {
            apply_conn(&tx, bot_id, mutation)?;
            log_conn(&tx, bot_id, meta, mutation, now)?;
        }
        if meta.note {
            for line in applied
                .iter()
                .filter_map(|m| note_line(m.before.as_ref(), m.after.as_ref()))
            {
                tx.execute(
                    "INSERT INTO bot_context_notes (bot_id, line, created_at)
                     SELECT id, ?2, ?3 FROM bots WHERE id = ?1 AND context_enabled = 1
                       AND EXISTS (SELECT 1 FROM bot_context_state WHERE bot_id = ?1 AND built = 1)",
                    params![bot_id, line, now],
                )?;
            }
        }
        if let Some(change_id) = meta.undoes {
            tx.execute(
                "UPDATE bot_context_changes SET undone = 1 WHERE bot_id = ?1 AND id = ?2",
                params![bot_id, change_id],
            )?;
        }
        let archived = if meta.skip_budget_archive {
            Vec::new()
        } else {
            budget_archive(
                &items_conn(&tx, bot_id)?,
                &restored_conn(&tx, bot_id)?,
                now,
            )
        };
        for mutation in &archived {
            apply_conn(&tx, bot_id, mutation)?;
            log_conn(&tx, bot_id, meta, mutation, now)?;
        }
        applied.extend(archived);

        tx.execute(
            "INSERT OR IGNORE INTO bot_context_state (bot_id) VALUES (?1)",
            params![bot_id],
        )?;
        if let Some((message_id, at)) = meta.bookmark {
            tx.execute(
                "UPDATE bot_context_state SET bookmark_message_id = ?2, bookmark_at = ?3 WHERE bot_id = ?1",
                params![bot_id, message_id, at],
            )?;
        }
        if meta.completes_build {
            tx.execute(
                "UPDATE bot_context_state SET built = 1 WHERE bot_id = ?1",
                params![bot_id],
            )?;
        }
        if !applied.is_empty() {
            tx.execute(
                "UPDATE bot_context_state SET version = version + 1, updated_at = ?2 WHERE bot_id = ?1",
                params![bot_id, now],
            )?;
        }
        let version = tx.query_row(
            "SELECT version FROM bot_context_state WHERE bot_id = ?1",
            params![bot_id],
            |row| row.get(0),
        )?;
        tx.commit()?;
        Ok(WriteResult { version, applied })
    }

    pub fn context_state(&self, bot_id: &str) -> Result<ContextState, ServerError> {
        let conn = self.lock();
        let found = conn
            .query_row(
                "SELECT bookmark_message_id, bookmark_at, version, updated_at, last_attempt_at, last_error, built, failed_at, limit_cycle
                 FROM bot_context_state WHERE bot_id = ?1",
                params![bot_id],
                |row| {
                    Ok(ContextState {
                        bookmark_message_id: row.get(0)?,
                        bookmark_at: row.get(1)?,
                        version: row.get(2)?,
                        updated_at: row.get(3)?,
                        last_attempt_at: row.get(4)?,
                        last_error: row.get(5)?,
                        built: row.get(6)?,
                        failed_at: row.get(7)?,
                        limit_cycle: row.get(8)?,
                    })
                },
            )
            .optional()?;
        Ok(found.unwrap_or_default())
    }

    /// Record that an update started; the previous error stays until it ends.
    pub fn context_attempt_started(&self, bot_id: &str, at: i64) -> Result<(), ServerError> {
        let conn = self.lock();
        conn.execute(
            "INSERT INTO bot_context_state (bot_id, last_attempt_at)
             SELECT id, ?2 FROM bots WHERE id = ?1
             ON CONFLICT(bot_id) DO UPDATE SET last_attempt_at = ?2",
            params![bot_id, at],
        )?;
        Ok(())
    }

    pub fn context_set_limit_cycle(&self, bot_id: &str, cycle: &str) -> Result<(), ServerError> {
        let conn = self.lock();
        conn.execute(
            "INSERT INTO bot_context_state (bot_id, limit_cycle)
             SELECT id, ?2 FROM bots WHERE id = ?1
             ON CONFLICT(bot_id) DO UPDATE SET limit_cycle = ?2",
            params![bot_id, cycle],
        )?;
        Ok(())
    }

    /// Record how an update ended; `None` clears the last error.
    pub fn context_attempt_finished(
        &self,
        bot_id: &str,
        at: i64,
        error: Option<&str>,
    ) -> Result<(), ServerError> {
        let conn = self.lock();
        conn.execute(
            "INSERT INTO bot_context_state (bot_id, last_attempt_at, last_error, failed_at)
             SELECT id, ?2, ?3, CASE WHEN ?3 IS NULL THEN NULL ELSE ?2 END FROM bots WHERE id = ?1
             ON CONFLICT(bot_id) DO UPDATE SET last_attempt_at = ?2, last_error = ?3,
                 failed_at = CASE WHEN ?3 IS NULL THEN NULL ELSE ?2 END",
            params![bot_id, at, error],
        )?;
        Ok(())
    }

    /// Items the user brought back, by undo or by making them active again.
    pub fn context_restored_items(
        &self,
        bot_id: &str,
    ) -> Result<HashSet<String>, ServerError> {
        restored_conn(&self.lock(), bot_id)
    }

    /// Newest-first change log.
    pub fn context_changes(
        &self,
        bot_id: &str,
        limit: usize,
    ) -> Result<Vec<ContextChange>, ServerError> {
        let conn = self.lock();
        let mut stmt = conn.prepare(&format!(
            "SELECT {CHANGE_COLUMNS} FROM bot_context_changes WHERE bot_id = ?1 \
             ORDER BY created_at DESC, rowid DESC LIMIT ?2"
        ))?;
        let rows = stmt.query_map(params![bot_id, limit as i64], change_from_row)?;
        rows.collect::<rusqlite::Result<Vec<_>>>()
            .map_err(Into::into)
    }

    /// One page of the change log, newest first: the entries after the change
    /// `before` (from the top without it) and whether older ones remain.
    /// `None` when `before` is not a change of this bot.
    pub fn context_changes_page(
        &self,
        bot_id: &str,
        before: Option<&str>,
        limit: usize,
    ) -> Result<Option<(Vec<ContextChange>, bool)>, ServerError> {
        let conn = self.lock();
        // `(created_at, rowid)` is the list's order, so entries written in the
        // same millisecond or after the previous page neither repeat nor hide.
        let position: Option<(i64, i64)> = match before {
            None => None,
            Some(id) => {
                let found = conn
                    .query_row(
                        "SELECT created_at, rowid FROM bot_context_changes \
                         WHERE bot_id = ?1 AND id = ?2",
                        params![bot_id, id],
                        |row| Ok((row.get(0)?, row.get(1)?)),
                    )
                    .optional()?;
                match found {
                    Some(position) => Some(position),
                    None => return Ok(None),
                }
            }
        };
        let (created_at, rowid) = position.unwrap_or((i64::MAX, i64::MAX));
        let mut stmt = conn.prepare(&format!(
            "SELECT {CHANGE_COLUMNS} FROM bot_context_changes \
             WHERE bot_id = ?1 AND (created_at, rowid) < (?2, ?3) \
             ORDER BY created_at DESC, rowid DESC LIMIT ?4"
        ))?;
        let wanted = limit.saturating_add(1) as i64;
        let mut changes = stmt
            .query_map(params![bot_id, created_at, rowid, wanted], change_from_row)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let more = changes.len() > limit;
        changes.truncate(limit);
        Ok(Some((changes, more)))
    }

    pub fn context_change(
        &self,
        bot_id: &str,
        change_id: &str,
    ) -> Result<Option<ContextChange>, ServerError> {
        let conn = self.lock();
        conn.query_row(
            &format!(
                "SELECT {CHANGE_COLUMNS} FROM bot_context_changes WHERE bot_id = ?1 AND id = ?2"
            ),
            params![bot_id, change_id],
            change_from_row,
        )
        .optional()
        .map_err(Into::into)
    }

    /// The page to freeze on a new checkpoint, and the newest pending note it
    /// covers (pass it to [`Database::context_store_snapshot`]).
    pub fn context_snapshot(&self, bot_id: &str) -> Result<(Option<String>, i64), ServerError> {
        let conn = self.lock();
        let built: bool = conn.query_row(
            "SELECT EXISTS (SELECT 1 FROM bot_context_state WHERE bot_id = ?1 AND built = 1)",
            params![bot_id],
            |row| row.get(0),
        )?;
        if !built {
            return Ok((None, 0));
        }
        let page = render(&items_conn(&conn, bot_id)?);
        let covered = conn.query_row(
            "SELECT COALESCE(MAX(seq), 0) FROM bot_context_notes WHERE bot_id = ?1",
            params![bot_id],
            |row| row.get(0),
        )?;
        Ok(((!page.is_empty()).then_some(page), covered))
    }

    /// Freeze `page` on the checkpoint and drop the pending notes it supersedes.
    pub fn context_store_snapshot(
        &self,
        checkpoint_id: &str,
        bot_id: &str,
        page: Option<&str>,
        covered: i64,
    ) -> Result<(), ServerError> {
        let conn = self.lock();
        let tx = conn.unchecked_transaction()?;
        tx.execute(
            "UPDATE bot_checkpoints SET context_snapshot = ?2 WHERE id = ?1",
            params![checkpoint_id, page],
        )?;
        tx.execute(
            "DELETE FROM bot_context_notes WHERE bot_id = ?1 AND message_id IS NULL AND seq <= ?2",
            params![bot_id, covered],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn checkpoint_context_snapshot(
        &self,
        checkpoint_id: &str,
    ) -> Result<Option<String>, ServerError> {
        let conn = self.lock();
        let found: Option<Option<String>> = conn
            .query_row(
                "SELECT context_snapshot FROM bot_checkpoints WHERE id = ?1",
                params![checkpoint_id],
                |row| row.get(0),
            )
            .optional()?;
        Ok(found.flatten())
    }

    /// Notes not yet delivered to the bot, oldest first.
    pub fn context_pending_notes(&self, bot_id: &str) -> Result<Vec<(i64, String)>, ServerError> {
        let conn = self.lock();
        let mut stmt = conn.prepare(
            "SELECT seq, line FROM bot_context_notes WHERE bot_id = ?1 AND message_id IS NULL ORDER BY seq",
        )?;
        let rows = stmt.query_map(params![bot_id], |row| Ok((row.get(0)?, row.get(1)?)))?;
        rows.collect::<rusqlite::Result<Vec<_>>>()
            .map_err(Into::into)
    }

    /// Delivered notes as `(message_id, line)`, oldest first.
    pub fn context_delivered_notes(
        &self,
        bot_id: &str,
    ) -> Result<Vec<(String, String)>, ServerError> {
        let conn = self.lock();
        let mut stmt = conn.prepare(
            "SELECT message_id, line FROM bot_context_notes
             WHERE bot_id = ?1 AND message_id IS NOT NULL ORDER BY seq",
        )?;
        let rows = stmt.query_map(params![bot_id], |row| Ok((row.get(0)?, row.get(1)?)))?;
        rows.collect::<rusqlite::Result<Vec<_>>>()
            .map_err(Into::into)
    }

    /// Attach delivered notes to the user message that carried them.
    pub fn context_mark_delivered(
        &self,
        seqs: &[i64],
        message_id: &str,
    ) -> Result<(), ServerError> {
        let conn = self.lock();
        let tx = conn.unchecked_transaction()?;
        for seq in seqs {
            tx.execute(
                "UPDATE bot_context_notes SET message_id = ?2 WHERE seq = ?1",
                params![seq, message_id],
            )?;
        }
        tx.commit()?;
        Ok(())
    }
}
