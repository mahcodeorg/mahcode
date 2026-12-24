//! Inbound MCP tools for automations (scheduled sessions):
//! `list_automations`, `get_automation`, `create_automation`,
//! `update_automation`, `delete_automation`, `run_automation`,
//! `preview_schedule`.

use chrono::Utc;
use serde_json::{Map, Value, json};

use crate::AppState;
use crate::automations::{self, AutomationError};
use crate::mcp::{ERR_INTERNAL_ERROR, ERR_INVALID_PARAMS, MethodError, require_str};

/// Schedule JSON guidance shared by tool descriptions (MCP and agent tool).
pub const SCHEDULE_HELP: &str = "Schedule JSON (tagged by \"type\"): \
cron = standard 5-field cron (minute hour day-of-month month day-of-week; ranges, lists, steps, MON-FRI/JAN names, @hourly @daily @weekly @monthly) in an IANA timezone (defaults to the daemon's local zone), DST-correct; \
interval = every_seconds >= 300 with optional start_at anchor; once = single ISO 8601 time with offset; use it for anything that happens once, it is removed automatically after it runs. \
cron/interval accept optional active_from/active_until (YYYY-MM-DD or ISO date-time). Examples: \
hourly {\"type\":\"cron\",\"expr\":\"0 * * * *\"}; \
weekdays 9-17 every 30 min {\"type\":\"cron\",\"expr\":\"*/30 9-16 * * 1-5\",\"timezone\":\"Europe/Helsinki\"}; \
every Monday 08:00 {\"type\":\"cron\",\"expr\":\"0 8 * * MON\"}; \
every 2 hours {\"type\":\"interval\",\"every_seconds\":7200}; \
once {\"type\":\"once\",\"at\":\"2026-12-01T09:00:00+02:00\"}. Use preview_schedule to check a schedule first.";

/// JSON-schema properties of AutomationInput.
pub fn input_properties() -> Value {
    json!({
        "name": { "type": "string", "description": "Short name (max 80 chars)." },
        "project_id": { "type": "string", "description": "Project id the produced sessions run in (see search_sessions / GET /api/projects)." },
        "prompt": { "type": "string", "description": "User message sent to each new session when the automation fires." },
        "schedule": { "type": "object", "description": SCHEDULE_HELP },
        "enabled": { "type": "boolean", "description": "Defaults to true." },
        "model": { "type": ["string", "null"], "description": "Model id (provider/model), with any effort after `#` (provider/model#medium); null uses the default model." },
        "agent": { "type": ["string", "null"], "description": "Agent profile for the session (defaults to Code)." },
        "session_ttl_seconds": { "type": ["integer", "null"], "minimum": 300, "maximum": 7776000, "description": "Delete each produced session after this many seconds of inactivity (300..7776000); null keeps sessions." },
        "overlap": { "type": "string", "enum": ["skip", "allow"], "description": "skip (default): do not start a run while the previous run's session is still busy; allow: always start." },
        "catch_up": { "type": "string", "enum": ["skip", "run_once"], "description": "After daemon downtime: skip (default) missed runs, or run_once to fire one catch-up run." },
        "target_bot_id": { "type": ["string", "null"], "description": "Optional Project Bot id: when set, fires deliver a ping into the bot's live session instead of creating a new session." }
    })
}

fn tool(name: &str, description: String, properties: Value, required: &[&str]) -> Value {
    json!({
        "name": name,
        "description": description,
        "inputSchema": { "type": "object", "properties": properties, "required": required }
    })
}

/// Catalog entries for `tools/list`.
pub fn tools_catalog() -> Vec<Value> {
    let id = json!({ "type": "string", "description": "Automation id." });
    let mut update_props = input_properties();
    update_props["id"] = id.clone();
    vec![
        tool("list_automations", "List automations (scheduled prompts that start a new full-featured mahcode session in a project or ping a Project Bot on a schedule), with next_run_at and last_run.".into(), json!({ "project_id": { "type": "string", "description": "Optional project filter." }, "target_bot_id": { "type": "string", "description": "Optional Project Bot filter." } }), &[]),
        tool("get_automation", "Get one automation including its 20 most recent runs (recent_runs) with produced session ids and statuses.".into(), json!({ "id": id }), &["id"]),
        tool("create_automation", format!("Create an automation: when it fires, the daemon creates a new session in the project and sends the prompt, or, with target_bot_id, sends the prompt to that Project Bot's chat instead. {SCHEDULE_HELP}"), input_properties(), &["name", "project_id", "prompt", "schedule"]),
        tool("update_automation", "Partially update an automation: pass id plus only the fields to change (session_ttl_seconds/model/agent null clears). Changing schedule or re-enabling recomputes next_run_at.".into(), update_props, &["id"]),
        tool("delete_automation", "Delete an automation and its run history. Sessions it produced are kept.".into(), json!({ "id": id }), &["id"]),
        tool("run_automation", "Run an automation now (manual trigger). With overlap=skip and a previous run still busy, a 'skipped' run is recorded instead.".into(), json!({ "id": id }), &["id"]),
        tool("preview_schedule", format!("Validate a schedule and return its English description and next 5 run times without saving anything. {SCHEDULE_HELP}"), json!({ "schedule": { "type": "object" } }), &["schedule"]),
    ]
}

fn method_error(error: AutomationError) -> MethodError {
    let code = match error {
        AutomationError::Internal(_) => ERR_INTERNAL_ERROR,
        _ => ERR_INVALID_PARAMS,
    };
    (code, error.to_string(), Some(json!({ "error": error.code() })))
}

/// Dispatch an automation tool call; `None` when `name` is not ours.
pub fn call(state: &AppState, name: &str, arguments: &Map<String, Value>) -> Option<Result<Value, MethodError>> {
    let now = Utc::now();
    let result = match name {
        "list_automations" => {
            let project = arguments.get("project_id").and_then(Value::as_str).filter(|p| !p.is_empty());
            let target_bot = arguments.get("target_bot_id").and_then(Value::as_str).filter(|b| !b.is_empty());
            let listed = match target_bot {
                Some(bot_id) => state.db.list_automations_for_bot(bot_id).map(|records| {
                    records
                        .into_iter()
                        .filter(|r| project.is_none_or(|p| r.project_id == p))
                        .collect::<Vec<_>>()
                }),
                None => state.db.list_automations(project),
            };
            listed
                .map_err(AutomationError::from)
                .map(|records| json!({ "automations": records.iter().map(|r| automations::view(state, r)).collect::<Vec<_>>() }))
        }
        "get_automation" => match require_str(arguments, "id") {
            Ok(id) => automations::get(state, id).map(|r| automations::view_with_runs(state, &r, 20)),
            Err(error) => return Some(Err(error)),
        },
        "create_automation" => automations::parse_patch(arguments, true, &[])
            .and_then(|patch| automations::create(state, patch, now))
            .map(|r| automations::view(state, &r)),
        "update_automation" => match require_str(arguments, "id") {
            Ok(id) => automations::parse_patch(arguments, true, &["id"])
                .and_then(|patch| automations::update(state, id, patch, now))
                .map(|r| automations::view(state, &r)),
            Err(error) => return Some(Err(error)),
        },
        "delete_automation" => match require_str(arguments, "id") {
            Ok(id) => automations::delete(state, id).map(|r| json!({ "deleted": true, "id": r.id, "name": r.name })),
            Err(error) => return Some(Err(error)),
        },
        "run_automation" => match require_str(arguments, "id") {
            Ok(id) => crate::automation_runner::run_now(state, id, now).map(|run| json!({ "run": automations::run_view(&run) })),
            Err(error) => return Some(Err(error)),
        },
        "preview_schedule" => Ok(automations::preview(arguments.get("schedule"), now)),
        _ => return None,
    };
    Some(result.map_err(method_error))
}

#[cfg(test)]
#[path = "mcp_automation_tools_tests.rs"]
mod tests;
