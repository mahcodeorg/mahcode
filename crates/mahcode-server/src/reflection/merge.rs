//! LLM-based deduplication/merging of memory candidates against existing memories.

use std::collections::HashMap;

use mahcode_core::SessionId;
use serde::Deserialize;
use serde_json::Value;

use crate::AppState;
use crate::db::Database;
use crate::db_memories::{
    MemoryEvidence, MemoryFilter, MemoryPatch, MemoryRecord, MemoryScope, MemorySource,
    MemoryStatus, NewMemory,
};
use crate::error::ServerError;
use crate::reflection::call_reflection_llm;
use crate::reflection::extract::{MemoryCandidate, extract_json_object};
use crate::reflection::prompts::MERGE_SYSTEM_PROMPT;

const MERGE_BATCH_SIZE: usize = 40;

/// A candidate paired with the source session that produced it.
#[derive(Clone, Debug, PartialEq)]
pub struct SessionCandidate {
    pub session_id: SessionId,
    pub candidate: MemoryCandidate,
}

/// Counts and token usage from merging one scope group.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MergeStats {
    pub added: i64,
    pub updated: i64,
    pub superseded: i64,
    pub input_tokens: Option<i64>,
    pub output_tokens: Option<i64>,
}

/// Validated merge operation emitted by the merge LLM.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MergeOp {
    Add {
        candidate: usize,
        content: String,
    },
    Confirm {
        id: String,
        candidate: usize,
    },
    Update {
        id: String,
        content: String,
        candidate: usize,
    },
    Supersede {
        id: String,
        candidate: usize,
        content: String,
    },
    Drop {
        candidate: usize,
    },
}

#[derive(Deserialize)]
struct RawMergeEnvelope {
    #[serde(default)]
    ops: Vec<Value>,
}

/// Parse a merge LLM response into validated [`MergeOp`]s, ignoring malformed entries.
pub fn parse_merge_ops(raw: &str) -> Vec<MergeOp> {
    let Some(json_slice) = extract_json_object(raw) else {
        return Vec::new();
    };
    let Ok(envelope) = serde_json::from_str::<RawMergeEnvelope>(json_slice) else {
        return Vec::new();
    };

    let mut out = Vec::new();
    for item in envelope.ops {
        let Some(obj) = item.as_object() else {
            continue;
        };
        let Some(op) = obj.get("op").and_then(Value::as_str) else {
            continue;
        };
        let Some(cand_u64) = obj.get("candidate").and_then(Value::as_u64) else {
            continue;
        };
        let candidate = cand_u64 as usize;
        let id = obj
            .get("id")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let content = obj
            .get("content")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty());

        match op {
            "add" => {
                if let Some(c) = content {
                    out.push(MergeOp::Add {
                        candidate,
                        content: c.to_string(),
                    });
                }
            }
            "confirm" => {
                if let Some(id) = id {
                    out.push(MergeOp::Confirm {
                        id: id.to_string(),
                        candidate,
                    });
                }
            }
            "update" => {
                if let (Some(id), Some(c)) = (id, content) {
                    out.push(MergeOp::Update {
                        id: id.to_string(),
                        content: c.to_string(),
                        candidate,
                    });
                }
            }
            "supersede" => {
                if let (Some(id), Some(c)) = (id, content) {
                    out.push(MergeOp::Supersede {
                        id: id.to_string(),
                        candidate,
                        content: c.to_string(),
                    });
                }
            }
            "drop" => out.push(MergeOp::Drop { candidate }),
            _ => {}
        }
    }
    out
}

fn make_evidence(sc: &SessionCandidate) -> MemoryEvidence {
    MemoryEvidence {
        session_id: sc.session_id.to_string(),
        note: sc.candidate.evidence.clone(),
    }
}

/// Apply validated [`MergeOp`]s to SQLite, enforcing `pinned` and `rejected` invariants.
pub fn apply_merge_ops(
    db: &Database,
    scope: MemoryScope,
    project_id: Option<&str>,
    existing: &[MemoryRecord],
    candidates: &[SessionCandidate],
    ops: &[MergeOp],
) -> Result<MergeStats, ServerError> {
    let by_id: HashMap<&str, &MemoryRecord> =
        existing.iter().map(|m| (m.id.as_str(), m)).collect();
    let mut stats = MergeStats::default();

    for op in ops {
        match op {
            MergeOp::Add { candidate, content } => {
                let Some(sc) = candidates.get(*candidate) else {
                    continue;
                };
                let ev = serde_json::to_string(&vec![make_evidence(sc)])?;
                let created = db.insert_memory(NewMemory {
                    scope,
                    project_id: project_id.map(str::to_string),
                    kind: sc.candidate.kind,
                    content: content.clone(),
                    evidence_json: ev,
                    confidence: sc.candidate.confidence,
                    status: MemoryStatus::Active,
                    source: MemorySource::Reflection,
                })?;
                db.note_memory_origin(&created.id, &sc.session_id)?;
                stats.added += 1;
            }
            MergeOp::Confirm { id, candidate } => {
                let Some(sc) = candidates.get(*candidate) else {
                    continue;
                };
                let Some(mem) = by_id.get(id.as_str()) else {
                    continue;
                };
                if matches!(mem.status, MemoryStatus::Active | MemoryStatus::Pinned) {
                    db.confirm_memory(&mem.id, Some(make_evidence(sc)))?;
                    stats.updated += 1;
                }
            }
            MergeOp::Update {
                id,
                content,
                candidate,
            } => {
                let Some(sc) = candidates.get(*candidate) else {
                    continue;
                };
                let Some(mem) = by_id.get(id.as_str()) else {
                    continue;
                };
                match mem.status {
                    MemoryStatus::Active => {
                        db.update_memory(
                            &mem.id,
                            MemoryPatch {
                                content: Some(content.clone()),
                                ..Default::default()
                            },
                        )?;
                        db.confirm_memory(&mem.id, Some(make_evidence(sc)))?;
                        db.note_memory_origin(&mem.id, &sc.session_id)?;
                        stats.updated += 1;
                    }
                    MemoryStatus::Pinned => {
                        // Never alter pinned content; confirming is safe.
                        db.confirm_memory(&mem.id, Some(make_evidence(sc)))?;
                        stats.updated += 1;
                    }
                    MemoryStatus::Rejected | MemoryStatus::Superseded => {}
                }
            }
            MergeOp::Supersede {
                id,
                candidate,
                content,
            } => {
                let Some(sc) = candidates.get(*candidate) else {
                    continue;
                };
                let Some(mem) = by_id.get(id.as_str()) else {
                    continue;
                };
                if mem.status != MemoryStatus::Active {
                    // Never supersede pinned or rejected memories.
                    continue;
                }
                let ev = serde_json::to_string(&vec![make_evidence(sc)])?;
                let created = db.insert_memory(NewMemory {
                    scope,
                    project_id: project_id.map(str::to_string),
                    kind: sc.candidate.kind,
                    content: content.clone(),
                    evidence_json: ev,
                    confidence: sc.candidate.confidence,
                    status: MemoryStatus::Active,
                    source: MemorySource::Reflection,
                })?;
                db.note_memory_origin(&created.id, &sc.session_id)?;
                db.update_memory(
                    &mem.id,
                    MemoryPatch {
                        status: Some(MemoryStatus::Superseded),
                        superseded_by: Some(created.id),
                        ..Default::default()
                    },
                )?;
                stats.superseded += 1;
            }
            MergeOp::Drop { .. } => {}
        }
    }
    Ok(stats)
}

fn format_merge_prompt(
    scope: MemoryScope,
    project_id: Option<&str>,
    existing: &[MemoryRecord],
    candidates: &[SessionCandidate],
) -> String {
    let mut out = format!("Scope: {}", scope.as_str());
    if let Some(pid) = project_id {
        out.push_str(&format!(" (project_id: {pid})"));
    }
    out.push_str("\n\nExisting memories:\n");
    if existing.is_empty() {
        out.push_str("(none)\n");
    } else {
        for mem in existing {
            let tag = match mem.status {
                MemoryStatus::Pinned => "[PINNED]",
                MemoryStatus::Rejected => "[REJECTED - user rejected, never re-add]",
                MemoryStatus::Active => "[ACTIVE]",
                MemoryStatus::Superseded => "[SUPERSEDED]",
            };
            out.push_str(&format!(
                "- id={} {} kind={} confidence={:.2}: {}\n",
                mem.id,
                tag,
                mem.kind.as_str(),
                mem.confidence,
                mem.content
            ));
        }
    }
    out.push_str("\nNew candidates:\n");
    for (idx, sc) in candidates.iter().enumerate() {
        out.push_str(&format!(
            "- [{}] kind={} confidence={:.2}: {} (evidence: {})\n",
            idx,
            sc.candidate.kind.as_str(),
            sc.candidate.confidence,
            sc.candidate.content,
            sc.candidate.evidence
        ));
    }
    out
}

/// Load existing memories for `(scope, project_id)`, invoke the merge LLM in
/// batches of at most [`MERGE_BATCH_SIZE`], and apply ops per batch.
///
/// `allow_private` says that `model` may see what Private chats remembered.
pub async fn merge_scope_group(
    state: &AppState,
    model: &str,
    scope: MemoryScope,
    project_id: Option<&str>,
    candidates: &[SessionCandidate],
    allow_private: bool,
) -> Result<MergeStats, ServerError> {
    if candidates.is_empty() {
        return Ok(MergeStats::default());
    }
    let mut total = MergeStats::default();
    for batch in candidates.chunks(MERGE_BATCH_SIZE) {
        let mut existing = state.db.list_memories(&MemoryFilter {
            scope: Some(scope),
            project_id: project_id.map(str::to_string),
            include_global: false,
            statuses: vec![
                MemoryStatus::Active,
                MemoryStatus::Pinned,
                MemoryStatus::Rejected,
            ],
            kind: None,
            limit: 200,
            offset: 0,
        })?;
        if !allow_private {
            existing.retain(|memory| !state.db.memory_is_private(&memory.id));
        }
        let user_prompt = format_merge_prompt(scope, project_id, &existing, batch);
        let resp = call_reflection_llm(
            state,
            model,
            batch[0].session_id,
            MERGE_SYSTEM_PROMPT,
            &user_prompt,
        )
        .await?;
        let ops = parse_merge_ops(&resp.text);
        let stats = apply_merge_ops(&state.db, scope, project_id, &existing, batch, &ops)?;
        total.added += stats.added;
        total.updated += stats.updated;
        total.superseded += stats.superseded;
        if let Some(t) = resp.input_tokens {
            total.input_tokens = Some(total.input_tokens.unwrap_or(0) + t);
        }
        if let Some(t) = resp.output_tokens {
            total.output_tokens = Some(total.output_tokens.unwrap_or(0) + t);
        }
    }
    Ok(total)
}
