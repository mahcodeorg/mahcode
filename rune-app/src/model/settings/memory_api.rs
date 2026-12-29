//! HTTP requests for long-term memory and nightly reflection endpoints
//! (`/api/memory/*`, `/api/memories/*`). Writes are refused on saved fixture sources.

use serde::Deserialize;
use serde_json::Value;

use super::api::{call_json, encode, fixture_read, parse_refusal, read_only, request_json};
use super::memory::{
    CreateMemoryInput, ListMemoriesQuery, MemoryRecord, ReflectionRunRecord, ReflectionSettings,
    UpdateMemoryInput, filter_fixture_memories,
};
use super::types::Refusal;
use crate::model::source::Source;

#[derive(Deserialize)]
struct RunsResponse {
    #[serde(default)]
    runs: Vec<ReflectionRunRecord>,
}

#[derive(Deserialize)]
struct MemoriesResponse {
    #[serde(default)]
    memories: Vec<MemoryRecord>,
}

pub fn get_memory_settings(source: &Source) -> Result<ReflectionSettings, Refusal> {
    match source {
        Source::Daemon(client) => call_json(
            client,
            "GET",
            "/api/memory/settings",
            None,
            10,
            "memory settings",
        ),
        Source::Fixtures(dir) => fixture_read(dir, "memory-settings", "{}"),
    }
}

pub fn update_memory_settings(
    source: &Source,
    settings: &ReflectionSettings,
) -> Result<ReflectionSettings, Refusal> {
    match source {
        Source::Daemon(client) => {
            let mut normalized = settings.clone();
            normalized.model = normalized
                .model
                .as_deref()
                .map(str::trim)
                .filter(|m| !m.is_empty())
                .map(str::to_owned);
            let body =
                serde_json::to_value(&normalized).map_err(|e| Refusal::unreached(e.to_string()))?;
            call_json(
                client,
                "PUT",
                "/api/memory/settings",
                Some(&body),
                10,
                "memory settings",
            )
        }
        Source::Fixtures(_) => Err(read_only()),
    }
}

/// Returns `Ok(true)` if started, `Ok(false)` on 409 conflict (already running).
pub fn trigger_memory_reflection(source: &Source) -> Result<bool, Refusal> {
    match source {
        Source::Daemon(client) => {
            let (status, text) = request_json(client, "POST", "/api/memory/reflect", None, 10)?;
            if status == 409 {
                return Ok(false);
            }
            if !(200..300).contains(&status) {
                return Err(parse_refusal(status, &text));
            }
            Ok(true)
        }
        Source::Fixtures(_) => Err(read_only()),
    }
}

pub fn list_memory_runs(source: &Source, limit: u32) -> Result<Vec<ReflectionRunRecord>, Refusal> {
    match source {
        Source::Daemon(client) => {
            let path = format!("/api/memory/runs?limit={limit}");
            let body: RunsResponse =
                call_json(client, "GET", &path, None, 10, "memory reflection runs")?;
            Ok(body.runs)
        }
        Source::Fixtures(dir) => {
            if dir.join("memory-runs.error").exists() {
                return fixture_read::<Vec<ReflectionRunRecord>>(dir, "memory-runs", "[]");
            }
            let raw = std::fs::read_to_string(dir.join("memory-runs.json"))
                .unwrap_or_else(|_| "[]".to_owned());
            if let Ok(wrapped) = serde_json::from_str::<RunsResponse>(&raw) {
                return Ok(wrapped.runs);
            }
            serde_json::from_str(&raw)
                .map_err(|e| Refusal::unreached(format!("unexpected memory runs: {e}")))
        }
    }
}

pub fn list_memories(
    source: &Source,
    query: &ListMemoriesQuery,
) -> Result<Vec<MemoryRecord>, Refusal> {
    match source {
        Source::Daemon(client) => {
            let mut params = Vec::new();
            if let Some(scope) = query.scope {
                params.push(format!("scope={}", scope.as_str()));
            }
            if let Some(project_id) = query.project_id.as_deref().filter(|s| !s.is_empty()) {
                params.push(format!("project_id={}", encode(project_id)));
            }
            if let Some(status) = query.status.as_deref().filter(|s| !s.is_empty()) {
                params.push(format!("status={}", encode(status)));
            }
            if let Some(kind) = query.kind {
                params.push(format!("kind={}", kind.as_str()));
            }
            if let Some(q) = query.q.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                params.push(format!("q={}", encode(q)));
            }
            if let Some(limit) = query.limit {
                params.push(format!("limit={limit}"));
            }
            if let Some(offset) = query.offset {
                params.push(format!("offset={offset}"));
            }
            let path = if params.is_empty() {
                "/api/memories".to_owned()
            } else {
                format!("/api/memories?{}", params.join("&"))
            };
            let body: MemoriesResponse = call_json(client, "GET", &path, None, 10, "memories")?;
            Ok(body.memories)
        }
        Source::Fixtures(dir) => {
            if dir.join("memories.error").exists() {
                return fixture_read::<Vec<MemoryRecord>>(dir, "memories", "[]");
            }
            let raw = std::fs::read_to_string(dir.join("memories.json"))
                .unwrap_or_else(|_| "[]".to_owned());
            let list: Vec<MemoryRecord> =
                if let Ok(wrapped) = serde_json::from_str::<MemoriesResponse>(&raw) {
                    wrapped.memories
                } else {
                    serde_json::from_str(&raw)
                        .map_err(|e| Refusal::unreached(format!("unexpected memories: {e}")))?
                };
            Ok(filter_fixture_memories(list, query))
        }
    }
}

pub fn create_memory(source: &Source, input: &CreateMemoryInput) -> Result<MemoryRecord, Refusal> {
    match source {
        Source::Daemon(client) => {
            let mut normalized = input.clone();
            normalized.content = normalized.content.trim().to_owned();
            if normalized.scope != Some(super::memory::MemoryScope::Project) {
                normalized.project_id = None;
            }
            let body =
                serde_json::to_value(&normalized).map_err(|e| Refusal::unreached(e.to_string()))?;
            call_json(client, "POST", "/api/memories", Some(&body), 10, "memory")
        }
        Source::Fixtures(_) => Err(read_only()),
    }
}

pub fn update_memory(
    source: &Source,
    id: &str,
    patch: &UpdateMemoryInput,
) -> Result<MemoryRecord, Refusal> {
    match source {
        Source::Daemon(client) => {
            let body: Value =
                serde_json::to_value(patch).map_err(|e| Refusal::unreached(e.to_string()))?;
            let path = format!("/api/memories/{}", encode(id));
            call_json(client, "PATCH", &path, Some(&body), 10, "memory")
        }
        Source::Fixtures(_) => Err(read_only()),
    }
}

pub fn delete_memory(source: &Source, id: &str) -> Result<(), Refusal> {
    match source {
        Source::Daemon(client) => {
            let path = format!("/api/memories/{}", encode(id));
            let (status, text) = request_json(client, "DELETE", &path, None, 10)?;
            if !(200..300).contains(&status) {
                return Err(parse_refusal(status, &text));
            }
            Ok(())
        }
        Source::Fixtures(_) => Err(read_only()),
    }
}
