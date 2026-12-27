//! What a forked bot and a forked chat have in common: the history rows and the
//! files of the session.
//!
//! Ids keep the format the rest of the server reads them in. `messages.id`,
//! `session_id` and `tool_calls.message_id` are `Uuid` BLOBs; `tool_calls.id`
//! and every reference to a message from a checkpoint or Bot Context is TEXT.
//! Columns that need no change are copied inside SQLite, as they are stored.

use std::collections::HashMap;
use std::path::Path;

use mahcode_core::SessionId;
use rusqlite::{Connection, params};
use uuid::Uuid;

use crate::error::ServerError;
use crate::transcript::TranscriptManager;

/// Points the attachment URLs and file paths in `src`'s history at `dst`.
struct Attachments(Vec<(String, String)>);

impl Attachments {
    fn new(src: &SessionId, dst: &SessionId) -> Self {
        let mut pairs = vec![(
            format!("/api/sessions/{src}/attachments/"),
            format!("/api/sessions/{dst}/attachments/"),
        )];
        // A path on disk, as a message or tool call may hold it: with either
        // separator, the backslash also escaped inside JSON.
        for separator in ["/", "\\", "\\\\"] {
            pairs.push((
                format!("attachments{separator}{src}"),
                format!("attachments{separator}{dst}"),
            ));
        }
        Self(pairs)
    }

    fn rewrite(&self, text: String) -> String {
        self.0.iter().fold(text, |text, (from, to)| {
            if text.contains(from.as_str()) {
                text.replace(from.as_str(), to)
            } else {
                text
            }
        })
    }
}

/// Old to new ids, as the TEXT references hold them.
#[derive(Default)]
pub(crate) struct CopiedIds {
    messages: HashMap<String, String>,
    checkpoints: HashMap<String, String>,
}

impl CopiedIds {
    /// A reference to a message that no longer exists stays as it is: emptying
    /// it would change what it means (a delivered note would be sent again).
    pub(crate) fn message(&self, old: Option<String>) -> Option<String> {
        old.map(|id| self.messages.get(&id).cloned().unwrap_or(id))
    }

    pub(crate) fn checkpoint(&self, old: Option<String>) -> Option<String> {
        old.map(|id| self.checkpoints.get(&id).cloned().unwrap_or(id))
    }
}

/// Copy messages, tool calls, compaction checkpoints and the memory reflection
/// mark of `src` to `dst`, whose session row must exist. Checkpoints go to
/// `bot_id`. Runs inside the caller's transaction.
pub(crate) fn copy_history(
    conn: &Connection,
    src: &SessionId,
    dst: &SessionId,
    bot_id: Option<&str>,
) -> Result<CopiedIds, ServerError> {
    let attachments = Attachments::new(src, dst);
    let mut ids = CopiedIds::default();

    let messages: Vec<(Uuid, String)> = conn
        .prepare(
            "SELECT id, content FROM messages WHERE session_id = ?1 ORDER BY created_at, rowid",
        )?
        .query_map(params![src.0], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    for (old, content) in messages {
        let new = Uuid::new_v4();
        conn.execute(
            "INSERT INTO messages (id, session_id, role, content, thinking, token_usage, \
             created_at, origin_session_id, via) \
             SELECT ?1, ?2, role, ?3, thinking, token_usage, created_at, origin_session_id, via \
             FROM messages WHERE id = ?4",
            params![new, dst.0, attachments.rewrite(content), old],
        )?;
        ids.messages.insert(old.to_string(), new.to_string());
    }

    let calls: Vec<(String, Option<Uuid>, String, Option<String>)> = conn
        .prepare(
            "SELECT id, message_id, arguments, result FROM tool_calls \
             WHERE session_id = ?1 ORDER BY created_at, rowid",
        )?
        .query_map(params![src.0], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
        })?
        .collect::<rusqlite::Result<_>>()?;
    for (old, message, arguments, result) in calls {
        let message = ids
            .message(message.map(|id| id.to_string()))
            .and_then(|id| Uuid::parse_str(&id).ok());
        conn.execute(
            "INSERT INTO tool_calls (id, session_id, message_id, tool_name, arguments, result, \
             is_error, duration_ms, created_at) \
             SELECT ?1, ?2, ?3, tool_name, ?4, ?5, is_error, duration_ms, created_at \
             FROM tool_calls WHERE id = ?6",
            params![
                Uuid::new_v4().to_string(),
                dst.0,
                message,
                attachments.rewrite(arguments),
                result.map(|text| attachments.rewrite(text)),
                old
            ],
        )?;
    }

    type Checkpoint = (
        String,
        String,
        Option<String>,
        Option<String>,
        Option<String>,
    );
    let checkpoints: Vec<Checkpoint> = conn
        .prepare(
            "SELECT id, summary, tail_start_message_id, divider_message_id, context_snapshot \
             FROM bot_checkpoints WHERE session_id = ?1 ORDER BY created_at, rowid",
        )?
        .query_map(params![src.0], |row| {
            Ok((
                row.get(0)?,
                row.get(1)?,
                row.get(2)?,
                row.get(3)?,
                row.get(4)?,
            ))
        })?
        .collect::<rusqlite::Result<_>>()?;
    let count = checkpoints.len();
    for (index, (old, summary, tail, divider, snapshot)) in checkpoints.into_iter().enumerate() {
        let new = Uuid::new_v4().to_string();
        // Only the latest checkpoint still has to seed an external engine.
        conn.execute(
            "INSERT INTO bot_checkpoints (id, bot_id, session_id, summary, tail_start_message_id, \
             divider_message_id, compactor_model, context_tokens_before, pending_external_seed, \
             created_at, context_snapshot) \
             SELECT ?1, ?2, ?3, ?4, ?5, ?6, compactor_model, context_tokens_before, ?7, \
             created_at, ?8 FROM bot_checkpoints WHERE id = ?9",
            params![
                new,
                bot_id,
                dst.0,
                attachments.rewrite(summary),
                ids.message(tail),
                ids.message(divider),
                index + 1 == count,
                snapshot.map(|text| attachments.rewrite(text)),
                old
            ],
        )?;
        ids.checkpoints.insert(old, new);
    }

    // The history was already read for memories; do not read it twice.
    conn.execute(
        "INSERT INTO session_reflections (session_id, last_message_at, reflected_at, run_id) \
         SELECT ?1, last_message_at, reflected_at, run_id FROM session_reflections \
         WHERE session_id = ?2",
        params![dst.0, src.0],
    )?;

    Ok(ids)
}

/// Copy all files and subdirectories recursively from `src` to `dst`.
fn copy_dir_recursive(src: &Path, dst: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dst)?;
    for entry in std::fs::read_dir(src)? {
        let entry = entry?;
        let dst_path = dst.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_dir_recursive(&entry.path(), &dst_path)?;
        } else {
            std::fs::copy(entry.path(), dst_path)?;
        }
    }
    Ok(())
}

/// Copy the attachments and the step transcript kept on disk. On failure the
/// caller removes them with [`TranscriptManager::delete_sessions`].
pub(crate) fn copy_files(
    files: &TranscriptManager,
    src: &SessionId,
    dst: &SessionId,
) -> std::io::Result<()> {
    let attachments = files.attachments_dir(src);
    if attachments.is_dir() {
        copy_dir_recursive(&attachments, &files.attachments_dir(dst))?;
    }
    let steps = files.session_path(src);
    if steps.is_file() {
        std::fs::copy(steps, files.session_path(dst))?;
    }
    Ok(())
}
