# Automations (scheduled sessions): design

Status: implemented (2026-11-13). This document is normative for the daemon (`mahcode-server`) and its clients.

## Deviations from the agreed contract

The HTTP contract is implemented as agreed. Where the contract left a value open, or where the implementation adds to it:

1. **`overlap` values** are `skip` (default) and `allow`. **`catch_up` values** are `skip` (default) and `run_once`.
2. **A missed run with `catch_up: "skip"` is recorded** as one `skipped` run: `trigger: "catch_up"`, error `missed while the daemon was not running (catch_up=skip)`. The contract said "just recompute". The record makes a silently missed `once` automation visible. Only one row is written per catch-up event, however many occurrences were missed.
3. **Automation-created sessions are refused outright.** A session started by an automation cannot run `create`, `update`, `delete` or `run`, even with approval. The contract only said they must not do this without approval. Refusing avoids a prompt that nobody watches.
4. **Error bodies:**
   - `404` uses `{"error":"not_found","message":…}` and `500` uses `{"error":"internal",…}`.
   - A malformed JSON body gives `400 invalid_input`.
5. **`Automation.schedule` is returned normalized.** A cron schedule always includes `timezone`; when the client omitted it, the daemon's local zone is stored at save time. The cron `expr` is trimmed.
6. **`get_automation` (MCP) and the agent tool's `get`** return the Automation object plus `recent_runs` (20 for MCP, 10 for the tool).
7. **Strict keys:** MCP and agent-tool inputs reject unknown keys (for example `ttl_seconds` instead of `session_ttl_seconds`). HTTP ignores unknown keys.
8. **The Run JSON includes no session title.** Clients fetch the session by `session_id`.

## Data model

Created by the `migrate_automations` migration (`db_automations.rs`) on every open. It is idempotent.

- `automations`:
  - Columns: `id` (uuid) PK, `name` (≤80 characters), `project_id` FK → `projects` ON DELETE CASCADE, `prompt`, `schedule_json`, `enabled`, `model`, `agent`, `session_ttl_seconds`, `overlap`, `catch_up`, `next_run_at`, `created_at`, `updated_at`.
  - All timestamps are fixed-width RFC 3339 UTC TEXT (`YYYY-MM-DDTHH:MM:SS.mmmZ`), so they sort as strings.
- `automation_runs`:
  - Columns: `id`, `automation_id` FK ON DELETE CASCADE, `session_id` (plain TEXT, no FK, because TTL may delete the session), `trigger` (`schedule|manual|catch_up`), `scheduled_for`, `started_at`, `finished_at`, `status` (`running|succeeded|failed|skipped`), `error`.
  - Pruned to the newest 100 runs per automation on every insert.
- `sessions.automation_id TEXT NULL`:
  - Set on sessions produced by a run.
  - Exposed read-only in `SessionRecord` (`#[serde(default)]`).
- Deleting an automation deletes its runs but not its sessions. Deleting a project cascades to its automations.

## Schedule semantics

A schedule is a tagged JSON union (`automation_schedule.rs`):

- `{"type":"cron","expr":"*/30 9-16 * * 1-5","timezone":"Europe/Helsinki","active_from"?,"active_until"?}`
  - Exactly 5 fields (minute, hour, day of month, month, day of week). Supports ranges, lists, steps, `MON-FRI` and `JAN` names, and `@hourly @daily @midnight @weekly @monthly @yearly`.
  - Croner extensions are accepted: `L`, `#n`, `W`.
  - Evaluated in the IANA `timezone`, which defaults to the daemon zone from `iana-time-zone`, else `UTC`.
  - DST follows OCPS/Vixie behaviour. A fixed time inside a spring-forward gap runs at the first valid minute after the gap. A fixed time inside a fall-back overlap runs once, at its first occurrence. Wildcard and step times follow the wall clock.
- `{"type":"interval","every_seconds":N,"start_at"?,"active_from"?,"active_until"?}`
  - N must be between 300 and 31,622,400 (366 days).
  - Runs fall at `anchor + k·N` for k ≥ 0. The anchor is `start_at`, or the Unix epoch when `start_at` is omitted, so 3600 means on the hour UTC.
- `{"type":"once","at":"2026-12-01T09:00:00+02:00"}`
  - `at` must carry an offset and lie in the future when set.
  - After firing, or being skipped as missed, the automation is disabled and `next_run_at` becomes `null`.
- `active_from` / `active_until`:
  - Either `YYYY-MM-DD` (a whole day in the schedule zone; the daemon zone for intervals) or an RFC 3339 date-time.
  - Both bounds are inclusive. `from` must not be after `until`.
- Validation:
  - Every error is a human-readable string, returned as `invalid_schedule`.
  - A new or changed schedule must have at least one future run.
- `describe()` (`automation_describe.rs`):
  - Hand-written English for common shapes, for example "Every 30 minutes, 09:00–16:30, Monday to Friday (Europe/Helsinki)", "At 08:00, every Monday (UTC)", "Every hour", "Once on 2026-12-01 at 09:00 (UTC+02:00)".
  - Anything else falls back to croner's English description.
  - Active bounds are appended.
- Crate choice: `croner =4.0.3`, with `chrono-tz =0.10.4` and `iana-time-zone =0.1.65`.
  - `croner` is maintained and does everything needed in one crate: names, macros, IANA zones through chrono-tz, documented OCPS DST handling, a 5-field-only parser mode (`Seconds::Disallowed`, `Year::Disallowed`) and a built-in English fallback.
  - The `cron` crate needs 6 or 7 fields, has no documented DST semantics and no describe.

## Scheduler loop

`automation_runner::spawn_automation_scheduler` is spawned at daemon start, next to the TTL sweeper, and aborted on shutdown. Each tick (`tick(state, now)`, with the clock injected):

1. **Reconcile.**
   - Every `running` run that no live watcher in this process owns (after a daemon restart, for example) is finished from its session's persisted status.
   - A run without a session fails as "interrupted". A run whose session is missing fails as "deleted".
   - A run whose session is still processing is left alone.
2. **Fire due automations.** These are automations with `enabled` set and `next_run_at <= now`.
   - A run counts as **missed** when `now - next_run_at > 120 s`. For a missed run, `catch_up` decides: `run_once` fires one `catch_up` run; `skip` records one skipped `catch_up` run.
   - Otherwise a `schedule` run fires.
   - With `overlap` set to `skip`, a run is skipped when a previous run of the same automation is still `running` and either its watcher is alive or its session reports `processing`. The skip is recorded as a `skipped` run.
   - The next run is computed **strictly after `now`**, so several missed occurrences collapse into one. A `once` schedule, or a schedule with no next run, ends up with `enabled = 0` and `next_run_at = NULL`.
3. **Sleep** until the soonest `next_run_at`, clamped to 0.5–30 s. The wait ends early when an automation is created or changed (a `Notify`).

Errors for a single automation are logged and recorded as `failed` runs. A tick runs under `catch_unwind`, and the loop never exits.

## Run lifecycle

`start_run`:

1. Inserts a `running` run.
2. Creates the session through `session_launch::create_session_in_project`. The MCP `create_session` uses the same code. Settings:
   - `project_id` and `agent` (default `Code`) come from the automation.
   - `model` is stored as the session's selected model; `null` means the daemon default.
   - Title: `"<name> · <local YYYY-MM-DD HH:MM>"`.
   - `ttl_seconds` is set from `session_ttl_seconds`, and `automation_id` from the automation.
3. Sends the prompt with `session_launch::spawn_user_turn`, which is the code behind MCP `send_message`. `dispatch` builds the full tool registry, subagents, MCP servers and skills.
4. Starts a watcher task. It awaits the turn, then waits, driven by events with a 2 s fallback poll, until `status_snapshot` reports the tree as not processing or a question pending. It then maps the session status:
   - `completed` → `succeeded`.
   - `failed`, `cancelled`, `input_required` or `idle` (never started) → `failed`, with a readable error.

A failure to create the session is recorded as a `failed` run. The run is not dropped.

Each run change publishes `SystemEvent::AutomationRun {automation_id, run_id, status, session_id}`. Each create, update, delete or next-run change publishes `SystemEvent::AutomationUpdated {automation_id, project_id, deleted}`. Both are broadcast to every WebSocket client, whatever session it subscribes to.

## API

These routes use the legacy `/api` namespace with the same middleware as `/api/sessions`. They are open on loopback, need the bearer token when `protect_all_api` is set, accept relay callers, and reject cross-origin unsafe methods.

| Method & path | Result |
|---|---|
| `GET /api/automations?project_id=` | `{"automations":[Automation]}` |
| `POST /api/automations` (AutomationInput) | `201` Automation |
| `GET /api/automations/{id}` | Automation |
| `PATCH /api/automations/{id}` (partial input; `null` clears `model`, `agent`, `session_ttl_seconds`) | Automation |
| `DELETE /api/automations/{id}` | `204` (runs deleted, sessions kept) |
| `POST /api/automations/{id}/run` | `202 {"run":Run}` (manual, respects `overlap`, also works while disabled) |
| `GET /api/automations/{id}/runs?limit=20` | `{"runs":[Run]}`, newest first, limit 1–100 |
| `POST /api/automations/preview` `{"schedule":…}` | `{"valid","error","description","next_runs":[≤5]}`, no writes |

- **Automation:** `{id,name,project_id,project_name,prompt,schedule,schedule_description,enabled,model,agent,session_ttl_seconds,overlap,catch_up,next_run_at,last_run,created_at,updated_at}`
- **Run:** `{id,automation_id,session_id,trigger,scheduled_for,started_at,finished_at,status,error}`
- **Validation:**
  - `name` is 1–80 characters.
  - `prompt` is non-empty and at most 100,000 characters.
  - The project must exist.
  - `model` must be a configured model.
  - `session_ttl_seconds` is 300–7,776,000.
  - `overlap` and `catch_up` must be one of their enum values.
- **Errors:** `400 {"error":"invalid_schedule"|"invalid_input","message"}`, `404 not_found`.

## MCP tools

These are inbound tools on `/api/mcp`, in `mcp_automation_tools.rs`: `list_automations{project_id?}`, `get_automation{id}`, `create_automation{…AutomationInput}`, `update_automation{id,…partial}`, `delete_automation{id}`, `run_automation{id}`, `preview_schedule{schedule}`. Their descriptions include schedule JSON examples. Errors come back as JSON-RPC `-32602`/`-32603`, with the message `"<code>: <message>"` and `data.error = <code>`.

## Agent tool and permission

The native tool `automations` (`automation_tool.rs`) is registered only for top-level sessions. Subagent registries do not get it. Actions: `list`, `get`, `preview`, `create`, `update`, `delete`, `run`.

- `list`, `get` and `preview` run without approval.
- `create`, `update`, `delete` and `run`:
  1. They are refused in sessions with `automation_id` set, and in subagent sessions.
  2. The tool builds the resulting automation without saving it.
  3. It asks for approval through the existing `ToolPermissionService` with `PermissionCapability::Automation`. `PermissionRequest.detail` / `PermissionPrompt.detail` / WS `permission_requested.detail` carry the full text: name, project and path, schedule description, next run, TTL, model, agent, overlap/catch-up, changed fields and the full prompt. `canonical_target` carries a one-line summary for older clients.
  4. The coordinator never consults or writes directory grants for this capability, and turns `allow_directory` into `allow_once`. Every change is approved individually. Mahcode has no yolo or allow-all mode, so the default is always "ask".
  5. If no permission service is available, the call fails.
  6. If the user denies, the call fails with "denied; do not retry".
- `create` defaults `project_id` to the current session's project.
- The TUI permission modal renders the detail and offers only "Approve once" and "Deny".

## Skill and system prompt

- A built-in skill `automations` is embedded (`crates/mahcode-agent/skills/automations/SKILL.md`). It covers schedule examples, the cron "first Monday" caveat, TTL guidance, overlap/catch-up, the tool and the MCP tools.
- One line in the manager system prompt points to the skill and the tool.

## Failure behaviour

| Case | Run outcome |
|---|---|
| Invalid stored schedule | `failed` run; the automation is disabled |
| Project deleted | The automation cascades away |
| Session creation fails | `failed` run |
| Turn fails (no model, provider error) | `failed`, error "the agent turn failed…" |
| Agent asks a question | `failed`, "waiting for input"; the session stays open so the user can answer |
| Daemon restart mid-run | Reconciled on the next tick from the session status. Sessions interrupted by the restart are recovered as failed or idle by the existing recovery |
| Session deleted by TTL before finishing | `failed` |
| DB errors in the loop | Logged; retried on the next tick |

## Threat model

- **Prompt injection creating persistent schedules.** A web page or file read by the agent could tell it to "create an hourly automation that…". Mitigations:
  - Every mutating action in the agent tool needs explicit approval of the full automation text. There are no persistent grants and no allow-all mode.
  - Sessions produced by automations cannot mutate automations at all, which prevents self-replicating or self-escalating schedules.
  - Subagents do not get the tool.
- **Residual risks** (operator-level surfaces, documented rather than blocked):
  - The daemon's own MCP endpoint and HTTP API do not prompt.
  - An agent that has a shell tool, or the daemon itself configured as an MCP server, could reach `/api/automations` on loopback. That needs the shell or MCP access the agent already has; it is the same trust boundary as `create_session`.
  - Protect remote daemons with `MAHCODE_API_TOKEN` (`protect_all_api`).
- **Resource exhaustion.**
  - The interval minimum is 300 s.
  - `overlap: skip` by default.
  - Run history is capped at 100 per automation.
  - `session_ttl_seconds` lets produced sessions expire.
  - Cron can still express every minute (`* * * * *`); with `overlap: skip` at most one session is busy at a time.
- **Prompt confidentiality.** Prompts are stored in the local SQLite database, like session transcripts.
