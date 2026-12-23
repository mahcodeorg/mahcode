//! Automations (scheduled sessions): input validation, persistence
//! orchestration and the JSON views shared by the HTTP API, the MCP tools and
//! the built-in automation tools of native sessions. The scheduler and run lifecycle live in
//! [`crate::automation_runner`].

use chrono::{DateTime, Utc};
use serde_json::{Map, Value, json};
use uuid::Uuid;

use crate::automation_schedule::{CompiledSchedule, Schedule};
use crate::db::automations::{AutomationRecord, AutomationRunRecord, ts};
use crate::{AppState, ServerError};

pub const MAX_NAME_CHARS: usize = 80;
pub const MAX_PROMPT_CHARS: usize = 100_000;
pub const OVERLAP_VALUES: [&str; 2] = ["skip", "allow"];
pub const CATCH_UP_VALUES: [&str; 2] = ["skip", "run_once"];
const INPUT_KEYS: [&str; 11] = [
    "name", "project_id", "prompt", "schedule", "enabled", "model", "agent",
    "session_ttl_seconds", "overlap", "catch_up", "target_bot_id",
];

/// Failure of an automation operation, mapped to `{error, message}` bodies.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AutomationError {
    InvalidSchedule(String),
    InvalidInput(String),
    NotFound(String),
    Internal(String),
}

impl AutomationError {
    /// Stable machine-readable code.
    pub fn code(&self) -> &'static str {
        match self {
            Self::InvalidSchedule(_) => "invalid_schedule",
            Self::InvalidInput(_) => "invalid_input",
            Self::NotFound(_) => "not_found",
            Self::Internal(_) => "internal",
        }
    }

    pub fn message(&self) -> &str {
        match self {
            Self::InvalidSchedule(m) | Self::InvalidInput(m) | Self::NotFound(m) | Self::Internal(m) => m,
        }
    }
}

impl std::fmt::Display for AutomationError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.code(), self.message())
    }
}

impl From<ServerError> for AutomationError {
    fn from(error: ServerError) -> Self {
        Self::Internal(error.to_string())
    }
}

type Result<T> = std::result::Result<T, AutomationError>;

fn invalid(message: impl Into<String>) -> AutomationError {
    AutomationError::InvalidInput(message.into())
}

/// A full or partial AutomationInput. Nullable fields use `Option<Option<_>>`
/// so `null` (clear) is distinct from "not supplied".
#[derive(Debug, Default, Clone)]
pub struct AutomationPatch {
    pub name: Option<String>,
    pub project_id: Option<String>,
    pub prompt: Option<String>,
    pub schedule: Option<Schedule>,
    pub enabled: Option<bool>,
    pub model: Option<Option<String>>,
    pub agent: Option<Option<String>>,
    pub session_ttl_seconds: Option<Option<i64>>,
    pub overlap: Option<String>,
    pub catch_up: Option<String>,
    pub target_bot_id: Option<Option<String>>,
}

fn string_field(map: &Map<String, Value>, key: &str) -> Result<Option<String>> {
    match map.get(key) {
        None => Ok(None),
        Some(Value::String(s)) => Ok(Some(s.clone())),
        Some(_) => Err(invalid(format!("{key} must be a string"))),
    }
}

fn nullable_string(map: &Map<String, Value>, key: &str) -> Result<Option<Option<String>>> {
    match map.get(key) {
        None => Ok(None),
        Some(Value::Null) => Ok(Some(None)),
        Some(Value::String(s)) if s.trim().is_empty() => Ok(Some(None)),
        Some(Value::String(s)) => Ok(Some(Some(s.trim().to_string()))),
        Some(_) => Err(invalid(format!("{key} must be a string or null"))),
    }
}

/// Parse AutomationInput fields from a JSON object. `strict` rejects unknown
/// keys (MCP/agent callers); keys in `ignore` are skipped.
pub fn parse_patch(map: &Map<String, Value>, strict: bool, ignore: &[&str]) -> Result<AutomationPatch> {
    if strict
        && let Some(unknown) = map.keys().find(|key| !INPUT_KEYS.contains(&key.as_str()) && !ignore.contains(&key.as_str()))
    {
        return Err(invalid(format!("unknown field `{unknown}`; allowed fields: {}", INPUT_KEYS.join(", "))));
    }
    let schedule = match map.get("schedule") {
        None => None,
        Some(value) => Some(Schedule::from_json(value).map_err(AutomationError::InvalidSchedule)?),
    };
    let enabled = match map.get("enabled") {
        None => None,
        Some(Value::Bool(b)) => Some(*b),
        Some(_) => return Err(invalid("enabled must be a boolean")),
    };
    let session_ttl_seconds = match map.get("session_ttl_seconds") {
        None => None,
        Some(value) => Some(
            crate::session_ttl::parse_ttl(Some(value))
                .map_err(|e| invalid(e.replace("ttl_seconds", "session_ttl_seconds")))?,
        ),
    };
    Ok(AutomationPatch {
        name: string_field(map, "name")?,
        project_id: string_field(map, "project_id")?,
        prompt: string_field(map, "prompt")?,
        schedule,
        enabled,
        model: nullable_string(map, "model")?,
        agent: nullable_string(map, "agent")?,
        session_ttl_seconds,
        overlap: string_field(map, "overlap")?,
        catch_up: string_field(map, "catch_up")?,
        target_bot_id: nullable_string(map, "target_bot_id")?,
    })
}

fn check_choice(key: &str, value: &str, allowed: &[&str]) -> Result<()> {
    if allowed.contains(&value) {
        Ok(())
    } else {
        Err(invalid(format!("{key} must be one of {}, got `{value}`", allowed.join(", "))))
    }
}

/// Validate scalar fields of a merged record.
fn validate_record(state: &AppState, record: &AutomationRecord) -> Result<()> {
    let name_len = record.name.chars().count();
    if name_len == 0 || name_len > MAX_NAME_CHARS {
        return Err(invalid(format!("name must be 1..={MAX_NAME_CHARS} characters")));
    }
    if record.prompt.trim().is_empty() {
        return Err(invalid("prompt must not be empty"));
    }
    if record.prompt.chars().count() > MAX_PROMPT_CHARS {
        return Err(invalid(format!("prompt must not exceed {MAX_PROMPT_CHARS} characters")));
    }
    if state.db.get_project_by_id(&record.project_id)?.is_none() {
        return Err(invalid(format!("project not found: {}", record.project_id)));
    }
    if let Some(model) = &record.model
        && !state.model_is_available(model)
    {
        return Err(invalid(format!("model `{model}` is not configured; omit it to use the default model")));
    }
    if let Some(agent) = &record.agent
        && agent.chars().count() > MAX_NAME_CHARS
    {
        return Err(invalid(format!("agent must not exceed {MAX_NAME_CHARS} characters")));
    }
    if let Some(bot_id) = &record.target_bot_id {
        let bot = state
            .db
            .get_bot(bot_id)?
            .ok_or_else(|| invalid(format!("target bot not found: {bot_id}")))?;
        if bot.project_id != record.project_id {
            return Err(invalid(format!(
                "target bot `{bot_id}` belongs to project `{}`, not `{}`",
                bot.project_id, record.project_id
            )));
        }
    }
    check_choice("overlap", &record.overlap, &OVERLAP_VALUES)?;
    check_choice("catch_up", &record.catch_up, &CATCH_UP_VALUES)
}

/// Stored schedule of a record.
pub fn record_schedule(record: &AutomationRecord) -> Result<Schedule> {
    serde_json::from_str(&record.schedule_json)
        .map_err(|e| AutomationError::Internal(format!("stored schedule is unreadable: {e}")))
}

fn compile(schedule: &Schedule) -> Result<CompiledSchedule> {
    schedule.compile().map_err(AutomationError::InvalidSchedule)
}

/// Build (without saving) a new automation from a full input.
pub fn build_new(state: &AppState, patch: AutomationPatch, now: DateTime<Utc>) -> Result<(AutomationRecord, CompiledSchedule)> {
    let required = |value: Option<String>, key: &str| value.ok_or_else(|| invalid(format!("{key} is required")));
    let schedule = patch.schedule.ok_or_else(|| AutomationError::InvalidSchedule("schedule is required".into()))?.normalized();
    let compiled = schedule.validate_new(now).map_err(AutomationError::InvalidSchedule)?;
    let enabled = patch.enabled.unwrap_or(true);
    let target_bot_id = patch.target_bot_id.flatten();
    let project_id = match (patch.project_id, target_bot_id.as_deref()) {
        (Some(pid), _) => pid,
        (None, Some(bot_id)) => state
            .db
            .get_bot(bot_id)?
            .ok_or_else(|| invalid(format!("target bot not found: {bot_id}")))?
            .project_id,
        (None, None) => return Err(invalid("project_id is required")),
    };
    let record = AutomationRecord {
        id: Uuid::new_v4().to_string(),
        name: required(patch.name, "name")?.trim().to_string(),
        project_id,
        prompt: required(patch.prompt, "prompt")?,
        schedule_json: serde_json::to_string(&schedule).map_err(|e| AutomationError::Internal(e.to_string()))?,
        enabled,
        model: patch.model.flatten(),
        agent: patch.agent.flatten(),
        session_ttl_seconds: patch.session_ttl_seconds.flatten(),
        overlap: patch.overlap.unwrap_or_else(|| "skip".into()),
        catch_up: patch.catch_up.unwrap_or_else(|| "skip".into()),
        target_bot_id,
        next_run_at: if enabled { compiled.next_after(now) } else { None },
        created_at: now,
        updated_at: now,
    };
    validate_record(state, &record)?;
    Ok((record, compiled))
}

/// Merge a partial update into `existing` (without saving).
pub fn merge(state: &AppState, existing: &AutomationRecord, patch: AutomationPatch, now: DateTime<Utc>) -> Result<(AutomationRecord, CompiledSchedule)> {
    let mut record = existing.clone();
    let schedule_changed = patch.schedule.is_some();
    let compiled = match patch.schedule {
        Some(schedule) => {
            let schedule = schedule.normalized();
            let compiled = schedule.validate_new(now).map_err(AutomationError::InvalidSchedule)?;
            record.schedule_json = serde_json::to_string(&schedule).map_err(|e| AutomationError::Internal(e.to_string()))?;
            compiled
        }
        None => compile(&record_schedule(existing)?)?,
    };
    if let Some(name) = patch.name { record.name = name.trim().to_string(); }
    if let Some(project_id) = patch.project_id { record.project_id = project_id; }
    if let Some(prompt) = patch.prompt { record.prompt = prompt; }
    if let Some(model) = patch.model { record.model = model; }
    if let Some(agent) = patch.agent { record.agent = agent; }
    if let Some(ttl) = patch.session_ttl_seconds { record.session_ttl_seconds = ttl; }
    if let Some(overlap) = patch.overlap { record.overlap = overlap; }
    if let Some(catch_up) = patch.catch_up { record.catch_up = catch_up; }
    if let Some(target_bot_id) = patch.target_bot_id { record.target_bot_id = target_bot_id; }
    let enabling = patch.enabled == Some(true) && !existing.enabled;
    if let Some(enabled) = patch.enabled { record.enabled = enabled; }
    if !record.enabled {
        record.next_run_at = None;
    } else if schedule_changed || enabling || record.next_run_at.is_none() {
        record.next_run_at = compiled.next_after(now);
        if record.next_run_at.is_none() {
            return Err(AutomationError::InvalidSchedule(
                "schedule has no future runs; set a new schedule before enabling".into(),
            ));
        }
    }
    record.updated_at = now;
    validate_record(state, &record)?;
    Ok((record, compiled))
}

fn load(state: &AppState, id: &str) -> Result<AutomationRecord> {
    state.db.get_automation(id)?.ok_or_else(|| AutomationError::NotFound(format!("automation not found: {id}")))
}

/// Create and persist an automation.
pub fn create(state: &AppState, patch: AutomationPatch, now: DateTime<Utc>) -> Result<AutomationRecord> {
    let (record, _) = build_new(state, patch, now)?;
    state.db.insert_automation(&record)?;
    changed(state, &record, false);
    Ok(record)
}

/// Apply a partial update.
pub fn update(state: &AppState, id: &str, patch: AutomationPatch, now: DateTime<Utc>) -> Result<AutomationRecord> {
    let existing = load(state, id)?;
    let (record, _) = merge(state, &existing, patch, now)?;
    if !state.db.update_automation(&record)? {
        return Err(AutomationError::NotFound(format!("automation not found: {id}")));
    }
    changed(state, &record, false);
    Ok(record)
}

/// Delete an automation and its runs (produced sessions are kept).
pub fn delete(state: &AppState, id: &str) -> Result<AutomationRecord> {
    let existing = load(state, id)?;
    state.db.delete_automation(id)?;
    changed(state, &existing, true);
    Ok(existing)
}

/// Fetch one automation.
pub fn get(state: &AppState, id: &str) -> Result<AutomationRecord> {
    load(state, id)
}

/// Publish `automation_updated` and wake the scheduler.
pub(crate) fn changed(state: &AppState, record: &AutomationRecord, deleted: bool) {
    publish_updated(state, record, deleted);
    crate::automation_runner::wake_scheduler();
}

/// Publish `automation_updated` only.
pub(crate) fn publish_updated(state: &AppState, record: &AutomationRecord, deleted: bool) {
    let _ = state.event_bus.publish(mahcode_core::SystemEvent::AutomationUpdated {
        automation_id: record.id.clone(),
        project_id: record.project_id.clone(),
        deleted,
    });
}

/// Run JSON: `{id, automation_id, session_id, trigger, scheduled_for, started_at, finished_at, status, error}`.
pub fn run_view(run: &AutomationRunRecord) -> Value {
    json!({
        "id": run.id,
        "automation_id": run.automation_id,
        "session_id": run.session_id,
        "trigger": run.trigger,
        "scheduled_for": ts(run.scheduled_for),
        "started_at": ts(run.started_at),
        "finished_at": run.finished_at.map(ts),
        "status": run.status,
        "error": run.error,
    })
}

/// Automation JSON as documented in `docs/plans/automations.md`.
pub fn view(state: &AppState, record: &AutomationRecord) -> Value {
    let project_name = state.db.get_project_by_id(&record.project_id).ok().flatten().map(|p| p.name);
    let schedule = serde_json::from_str::<Value>(&record.schedule_json).unwrap_or(Value::Null);
    let description = record_schedule(record).ok().and_then(|s| s.compile().ok()).map(|c| c.describe());
    let last_run = state.db.list_automation_runs(&record.id, 1).ok().and_then(|runs| runs.first().map(run_view));
    json!({
        "id": record.id,
        "name": record.name,
        "project_id": record.project_id,
        "project_name": project_name,
        "prompt": record.prompt,
        "schedule": schedule,
        "schedule_description": description,
        "enabled": record.enabled,
        "model": record.model,
        "agent": record.agent,
        "session_ttl_seconds": record.session_ttl_seconds,
        "overlap": record.overlap,
        "catch_up": record.catch_up,
        "target_bot_id": record.target_bot_id,
        "next_run_at": record.next_run_at.map(ts),
        "last_run": last_run,
        "created_at": ts(record.created_at),
        "updated_at": ts(record.updated_at),
    })
}

/// Automation JSON plus its newest runs (`recent_runs`).
pub fn view_with_runs(state: &AppState, record: &AutomationRecord, limit: usize) -> Value {
    let mut value = view(state, record);
    let runs = state.db.list_automation_runs(&record.id, limit).unwrap_or_default();
    value["recent_runs"] = Value::Array(runs.iter().map(run_view).collect());
    value
}

/// Live schedule preview: `{valid, error, description, next_runs}`; no writes.
pub fn preview(schedule: Option<&Value>, now: DateTime<Utc>) -> Value {
    let result = schedule
        .ok_or_else(|| "schedule is required".to_string())
        .and_then(Schedule::from_json)
        .map(Schedule::normalized)
        .and_then(|s| s.validate_new(now));
    match result {
        Ok(compiled) => json!({
            "valid": true,
            "error": null,
            "description": compiled.describe(),
            "next_runs": compiled.next_runs(now, 5).into_iter().map(ts).collect::<Vec<_>>(),
        }),
        Err(error) => json!({ "valid": false, "error": error, "description": null, "next_runs": [] }),
    }
}

#[cfg(test)]
#[path = "automations_tests.rs"]
mod tests;
