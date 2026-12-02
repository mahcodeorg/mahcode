//! Persistence for long-term memories, FTS5 search, session reflections,
//! and reflection run history.

use chrono::{DateTime, Utc};
use rusqlite::types::{Type, Value};
use rusqlite::{Error, OptionalExtension, params, params_from_iter};
use uuid::Uuid;

use crate::db::Database;
pub use crate::db_memories_types::*;
pub(crate) use crate::db_memory_reflections::migrate_memories;
use crate::error::ServerError;

const MEMORY_COLUMNS: &str = "id, scope, project_id, kind, content, evidence_json, \
    confidence, confirm_count, status, source, superseded_by, \
    created_at, updated_at, last_confirmed_at";

pub(crate) fn ts(value: DateTime<Utc>) -> String {
    value.to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

pub(crate) fn parse_ts(raw: String, column: usize) -> rusqlite::Result<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(&raw)
        .map(|value| value.with_timezone(&Utc))
        .map_err(|_| Error::InvalidColumnType(column, "timestamp".into(), Type::Text))
}

fn enum_err(column: usize, name: &str) -> Error {
    Error::InvalidColumnType(column, name.into(), Type::Text)
}

fn memory_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<MemoryRecord> {
    let scope = MemoryScope::parse(&row.get::<_, String>(1)?).map_err(|_| enum_err(1, "scope"))?;
    let kind = MemoryKind::parse(&row.get::<_, String>(3)?).map_err(|_| enum_err(3, "kind"))?;
    let status =
        MemoryStatus::parse(&row.get::<_, String>(8)?).map_err(|_| enum_err(8, "status"))?;
    let source =
        MemorySource::parse(&row.get::<_, String>(9)?).map_err(|_| enum_err(9, "source"))?;
    Ok(MemoryRecord {
        id: row.get(0)?,
        scope,
        project_id: row.get(2)?,
        kind,
        content: row.get(4)?,
        evidence_json: row.get(5)?,
        confidence: row.get(6)?,
        confirm_count: row.get(7)?,
        status,
        source,
        superseded_by: row.get(10)?,
        created_at: parse_ts(row.get(11)?, 11)?,
        updated_at: parse_ts(row.get(12)?, 12)?,
        last_confirmed_at: parse_ts(row.get(13)?, 13)?,
    })
}

/// Sanitize arbitrary user text into a safe FTS5 MATCH query by quoting each
/// whitespace-delimited token that contains at least one alphanumeric char.
pub fn sanitize_fts_query(raw: &str) -> String {
    raw.split_whitespace()
        .filter(|tok| tok.chars().any(char::is_alphanumeric))
        .map(|tok| format!("\"{}\"", tok.replace('"', "\"\"")))
        .collect::<Vec<_>>()
        .join(" ")
}

impl Database {
    /// Insert a new long-term memory and return the persisted record.
    pub fn insert_memory(&self, new: NewMemory) -> Result<MemoryRecord, ServerError> {
        match (new.scope, new.project_id.is_some()) {
            (MemoryScope::Global, true) => {
                return Err(ServerError::BadRequest(
                    "global memory cannot have project_id".into(),
                ));
            }
            (MemoryScope::Project, false) => {
                return Err(ServerError::BadRequest(
                    "project memory requires project_id".into(),
                ));
            }
            _ => {}
        }
        let now = Utc::now();
        let now_str = ts(now);
        let id = Uuid::new_v4().to_string();
        let evidence_json = if new.evidence_json.trim().is_empty() {
            "[]".to_string()
        } else {
            new.evidence_json
        };
        let record = MemoryRecord {
            id,
            scope: new.scope,
            project_id: new.project_id,
            kind: new.kind,
            content: new.content,
            evidence_json,
            confidence: new.confidence,
            confirm_count: 1,
            status: new.status,
            source: new.source,
            superseded_by: None,
            created_at: now,
            updated_at: now,
            last_confirmed_at: now,
        };
        self.lock().execute(
            &format!("INSERT INTO memories ({MEMORY_COLUMNS}) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)"),
            params![
                record.id,
                record.scope.as_str(),
                record.project_id,
                record.kind.as_str(),
                record.content,
                record.evidence_json,
                record.confidence,
                record.confirm_count,
                record.status.as_str(),
                record.source.as_str(),
                record.superseded_by,
                now_str,
                now_str,
                now_str,
            ],
        )?;
        Ok(record)
    }

    /// Fetch a single memory by ID.
    pub fn get_memory(&self, id: &str) -> Result<Option<MemoryRecord>, ServerError> {
        Ok(self
            .lock()
            .query_row(
                &format!("SELECT {MEMORY_COLUMNS} FROM memories WHERE id = ?1"),
                params![id],
                memory_from_row,
            )
            .optional()?)
    }

    /// Apply a partial update to an existing memory. Returns `None` if not found.
    pub fn update_memory(
        &self,
        id: &str,
        patch: MemoryPatch,
    ) -> Result<Option<MemoryRecord>, ServerError> {
        let conn = self.lock();
        let Some(mut record) = conn
            .query_row(
                &format!("SELECT {MEMORY_COLUMNS} FROM memories WHERE id = ?1"),
                params![id],
                memory_from_row,
            )
            .optional()?
        else {
            return Ok(None);
        };
        if let Some(content) = patch.content {
            record.content = content;
        }
        if let Some(kind) = patch.kind {
            record.kind = kind;
        }
        if let Some(status) = patch.status {
            record.status = status;
        }
        if let Some(confidence) = patch.confidence {
            record.confidence = confidence;
        }
        if let Some(evidence_json) = patch.evidence_json {
            record.evidence_json = evidence_json;
        }
        if let Some(superseded_by) = patch.superseded_by {
            record.superseded_by = Some(superseded_by);
        }
        record.updated_at = Utc::now();
        conn.execute(
            "UPDATE memories SET content = ?2, kind = ?3, status = ?4, confidence = ?5,
                evidence_json = ?6, superseded_by = ?7, updated_at = ?8 WHERE id = ?1",
            params![
                record.id,
                record.content,
                record.kind.as_str(),
                record.status.as_str(),
                record.confidence,
                record.evidence_json,
                record.superseded_by,
                ts(record.updated_at),
            ],
        )?;
        Ok(Some(record))
    }

    /// Bump `confirm_count` and `last_confirmed_at`, optionally appending evidence.
    pub fn confirm_memory(
        &self,
        id: &str,
        extra_evidence: Option<MemoryEvidence>,
    ) -> Result<Option<MemoryRecord>, ServerError> {
        let conn = self.lock();
        let Some(mut record) = conn
            .query_row(
                &format!("SELECT {MEMORY_COLUMNS} FROM memories WHERE id = ?1"),
                params![id],
                memory_from_row,
            )
            .optional()?
        else {
            return Ok(None);
        };
        if let Some(ev) = extra_evidence {
            let mut items: Vec<MemoryEvidence> =
                serde_json::from_str(&record.evidence_json).unwrap_or_default();
            items.push(ev);
            record.evidence_json = serde_json::to_string(&items)?;
        }
        let now = Utc::now();
        record.confirm_count += 1;
        record.updated_at = now;
        record.last_confirmed_at = now;
        let now_str = ts(now);
        conn.execute(
            "UPDATE memories SET confirm_count = ?2, evidence_json = ?3,
                updated_at = ?4, last_confirmed_at = ?4 WHERE id = ?1",
            params![record.id, record.confirm_count, record.evidence_json, now_str],
        )?;
        Ok(Some(record))
    }

    /// Delete a memory by ID. Returns `true` if a row was removed.
    pub fn delete_memory(&self, id: &str) -> Result<bool, ServerError> {
        Ok(self
            .lock()
            .execute("DELETE FROM memories WHERE id = ?1", params![id])?
            > 0)
    }

    /// List memories matching `filter`, ordered pinned-first then confidence and recency.
    pub fn list_memories(&self, filter: &MemoryFilter) -> Result<Vec<MemoryRecord>, ServerError> {
        let mut clauses: Vec<String> = Vec::new();
        let mut values: Vec<Value> = Vec::new();

        match (filter.scope, filter.project_id.as_deref()) {
            (Some(scope), project_id) => {
                values.push(Value::Text(scope.as_str().to_string()));
                clauses.push(format!("scope = ?{}", values.len()));
                if scope == MemoryScope::Project
                    && let Some(pid) = project_id
                {
                    values.push(Value::Text(pid.to_string()));
                    clauses.push(format!("project_id = ?{}", values.len()));
                }
            }
            (None, Some(pid)) => {
                values.push(Value::Text(pid.to_string()));
                let idx = values.len();
                if filter.include_global {
                    clauses.push(format!("(project_id = ?{idx} OR scope = 'global')"));
                } else {
                    clauses.push(format!("project_id = ?{idx}"));
                }
            }
            (None, None) => {}
        }

        if !filter.statuses.is_empty() {
            let placeholders: Vec<String> = filter
                .statuses
                .iter()
                .map(|s| {
                    values.push(Value::Text(s.as_str().to_string()));
                    format!("?{}", values.len())
                })
                .collect();
            clauses.push(format!("status IN ({})", placeholders.join(", ")));
        }
        if let Some(kind) = filter.kind {
            values.push(Value::Text(kind.as_str().to_string()));
            clauses.push(format!("kind = ?{}", values.len()));
        }

        let where_sql = if clauses.is_empty() {
            String::new()
        } else {
            format!("WHERE {}", clauses.join(" AND "))
        };
        let limit = if filter.limit == 0 { 100 } else { filter.limit };
        values.push(Value::Integer(i64::from(limit)));
        let limit_idx = values.len();
        values.push(Value::Integer(i64::from(filter.offset)));
        let offset_idx = values.len();

        let sql = format!(
            "SELECT {MEMORY_COLUMNS} FROM memories {where_sql}
             ORDER BY (status = 'pinned') DESC, confidence DESC, last_confirmed_at DESC, rowid DESC
             LIMIT ?{limit_idx} OFFSET ?{offset_idx}"
        );
        let conn = self.lock();
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt.query_map(params_from_iter(values.iter()), memory_from_row)?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    /// Full-text search over active and pinned memories (global + optional project).
    /// Empty or punctuation-only queries fall back to [`Database::list_memories`].
    pub fn search_memories(
        &self,
        query: &str,
        project_id: Option<&str>,
        limit: u32,
    ) -> Result<Vec<MemoryRecord>, ServerError> {
        let sanitized = sanitize_fts_query(query);
        if sanitized.is_empty() {
            return self.list_memories(&MemoryFilter {
                scope: if project_id.is_none() {
                    Some(MemoryScope::Global)
                } else {
                    None
                },
                project_id: project_id.map(str::to_string),
                include_global: true,
                statuses: vec![MemoryStatus::Active, MemoryStatus::Pinned],
                kind: None,
                limit,
                offset: 0,
            });
        }
        let limit = if limit == 0 { 50 } else { limit };
        let cols = MEMORY_COLUMNS
            .split(", ")
            .map(|c| format!("m.{c}"))
            .collect::<Vec<_>>()
            .join(", ");
        let sql = format!(
            "SELECT {cols}
             FROM memories_fts f
             JOIN memories m ON m.rowid = f.rowid
             WHERE memories_fts MATCH ?1
               AND m.status IN ('active', 'pinned')
               AND (m.scope = 'global' OR (?2 IS NOT NULL AND m.project_id = ?2))
             ORDER BY (m.status = 'pinned') DESC, bm25(memories_fts) ASC, m.confidence DESC
             LIMIT ?3"
        );
        let conn = self.lock();
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt.query_map(params![sanitized, project_id, i64::from(limit)], memory_from_row)?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }
}
