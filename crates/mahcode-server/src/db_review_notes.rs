//! Persistence helpers for `review_notes` (§4.2).

use chrono::{SecondsFormat, Utc};
use rusqlite::{Error, OptionalExtension, Row, params, types::Type};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::db::Database;
use crate::error::ServerError;

const REVIEW_NOTE_COLUMNS: &str =
    "id, workspace_id, path, start_line, line, scope, body, sent_at, created_at";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ReviewNoteScope {
    Unstaged,
    Staged,
    Branch,
}

impl ReviewNoteScope {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Unstaged => "unstaged",
            Self::Staged => "staged",
            Self::Branch => "branch",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "unstaged" => Some(Self::Unstaged),
            "staged" => Some(Self::Staged),
            "branch" => Some(Self::Branch),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReviewNoteRecord {
    pub id: String,
    pub workspace_id: String,
    pub path: String,
    pub start_line: Option<i64>,
    pub line: i64,
    pub scope: ReviewNoteScope,
    pub body: String,
    pub sent_at: Option<String>,
    pub created_at: String,
}

pub struct NewReviewNote<'a> {
    pub workspace_id: &'a str,
    pub path: &'a str,
    pub start_line: Option<i64>,
    pub line: i64,
    pub scope: ReviewNoteScope,
    pub body: &'a str,
}

#[derive(Debug, Default)]
pub struct ReviewNotePatch<'a> {
    pub body: Option<&'a str>,
    pub start_line: Option<Option<i64>>,
    pub line: Option<i64>,
}

pub(crate) fn now_ts() -> String {
    Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true)
}

fn note_from_row(row: &Row<'_>) -> rusqlite::Result<ReviewNoteRecord> {
    let scope_raw: String = row.get(5)?;
    let scope = ReviewNoteScope::parse(&scope_raw)
        .ok_or_else(|| Error::InvalidColumnType(5, "review_note_scope".into(), Type::Text))?;
    Ok(ReviewNoteRecord {
        id: row.get(0)?,
        workspace_id: row.get(1)?,
        path: row.get(2)?,
        start_line: row.get(3)?,
        line: row.get(4)?,
        scope,
        body: row.get(6)?,
        sent_at: row.get(7)?,
        created_at: row.get(8)?,
    })
}

impl Database {
    pub fn create_review_note(
        &self,
        new: &NewReviewNote<'_>,
    ) -> Result<ReviewNoteRecord, ServerError> {
        let conn = self.lock();
        let id = Uuid::new_v4().to_string();
        let now = now_ts();
        conn.execute(
            "INSERT INTO review_notes (id, workspace_id, path, start_line, line, scope, body, sent_at, created_at) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, NULL, ?8)",
            params![
                id,
                new.workspace_id,
                new.path,
                new.start_line,
                new.line,
                new.scope.as_str(),
                new.body,
                now,
            ],
        )?;
        conn.query_row(
            &format!("SELECT {REVIEW_NOTE_COLUMNS} FROM review_notes WHERE id = ?1"),
            params![id],
            note_from_row,
        )
        .map_err(ServerError::Sqlite)
    }

    pub fn list_review_notes(
        &self,
        workspace_id: &str,
    ) -> Result<Vec<ReviewNoteRecord>, ServerError> {
        let conn = self.lock();
        let mut stmt = conn.prepare(&format!(
            "SELECT {REVIEW_NOTE_COLUMNS} FROM review_notes \
             WHERE workspace_id = ?1 \
             ORDER BY CASE WHEN sent_at IS NULL THEN 0 ELSE 1 END, created_at ASC"
        ))?;
        let rows = stmt
            .query_map(params![workspace_id], note_from_row)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    pub fn get_review_note(&self, id: &str) -> Result<Option<ReviewNoteRecord>, ServerError> {
        let conn = self.lock();
        conn.query_row(
            &format!("SELECT {REVIEW_NOTE_COLUMNS} FROM review_notes WHERE id = ?1"),
            params![id],
            note_from_row,
        )
        .optional()
        .map_err(ServerError::Sqlite)
    }

    /// Update a review note's `body`, `start_line`, or `line` and clear `sent_at`.
    pub fn update_review_note(
        &self,
        id: &str,
        patch: &ReviewNotePatch<'_>,
    ) -> Result<Option<ReviewNoteRecord>, ServerError> {
        let conn = self.lock();
        let current = conn
            .query_row(
                &format!("SELECT {REVIEW_NOTE_COLUMNS} FROM review_notes WHERE id = ?1"),
                params![id],
                note_from_row,
            )
            .optional()?;
        let Some(mut row) = current else {
            return Ok(None);
        };
        if let Some(body) = patch.body {
            row.body = body.to_string();
        }
        if let Some(start_line) = patch.start_line {
            row.start_line = start_line;
        }
        if let Some(line) = patch.line {
            row.line = line;
        }
        row.sent_at = None;
        conn.execute(
            "UPDATE review_notes SET body = ?1, start_line = ?2, line = ?3, sent_at = NULL WHERE id = ?4",
            params![row.body, row.start_line, row.line, id],
        )?;
        Ok(Some(row))
    }

    pub fn delete_review_note(&self, id: &str) -> Result<bool, ServerError> {
        let conn = self.lock();
        let affected = conn.execute("DELETE FROM review_notes WHERE id = ?1", params![id])?;
        Ok(affected > 0)
    }

    pub fn mark_review_notes_sent(
        &self,
        workspace_id: &str,
        note_ids: &[String],
        sent_at: &str,
    ) -> Result<usize, ServerError> {
        if note_ids.is_empty() {
            return Ok(0);
        }
        let mut conn = self.lock();
        let tx = conn.transaction()?;
        let mut total = 0usize;
        for note_id in note_ids {
            total += tx.execute(
                "UPDATE review_notes SET sent_at = ?1 WHERE id = ?2 AND workspace_id = ?3",
                params![sent_at, note_id, workspace_id],
            )?;
        }
        tx.commit()?;
        Ok(total)
    }
}
