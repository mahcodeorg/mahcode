# Automations

An automation is a named prompt that runs on a schedule in one of your projects. Each time it fires, the daemon starts a new session in that project and sends the prompt, just as if you had typed it. The session has every tool, subagent, MCP server and agent profile a normal session has. Sessions created by an automation are titled `<name> · <date time>`, and the web UI marks them with a clock badge.

The design and the exact semantics are in [`docs/plans/automations.md`](../plans/automations.md).

## In the web UI

1. Open **Automations** in the sidebar and click **New automation**.
2. Pick the project and write the prompt. Write it so it stands on its own, because the new session starts empty.
3. Build the schedule: interval, daily, weekly, monthly, once, or a custom cron expression. The live preview shows the description and the next five runs.
4. Optional settings:
   - **Auto-delete:** produced sessions are deleted after the chosen period of inactivity (5 minutes to 90 days).
   - **Model** and **agent**.
   - Under **Advanced:** overlap, catch-up, and active dates.
5. Save. From the list you can **Run now**, enable or disable an automation, edit, duplicate or delete it, and open the session of any past run.

## From chat

Ask the agent, for example:

- "list my automations"
- "make this run every weekday at 9"
- "every 30 minutes during work hours, check CI on main and summarize failures; delete those sessions after a day"
- "pause the nightly report automation" / "run it now"

The agent uses the built-in `mcp__local-mahcode__*_automation` tools, and loads the `automations` skill for the schedule syntax. In the `ask` permission mode, before anything is created, changed, deleted or run, you get an approval prompt showing the full automation: name, project, schedule in plain English, next run, TTL, model and the complete prompt. Each approval covers exactly one change. In `accept-edits` and `full-access` there is no prompt. Listing and previewing never need one.

Sessions started by an automation cannot create or change automations, so a prompt cannot schedule copies of itself.

## From MCP clients

The daemon's MCP endpoint (`/api/mcp`) offers `list_automations`, `get_automation`, `create_automation`, `update_automation`, `delete_automation`, `run_automation` and `preview_schedule`. See the [tool table](../mcp-interoperability.md). From external CLIs and clients these calls are operator-level and do not prompt. Sessions on an API provider have them built in as `mcp__local-mahcode__*`: in the `ask` permission mode each change asks for approval, and automation-produced sessions and subagents cannot change automations.

## Schedule examples

| Want | JSON |
|---|---|
| Every hour | `{"type":"cron","expr":"0 * * * *"}` |
| Every 15 min, 09:00–17:45, weekdays | `{"type":"cron","expr":"*/15 9-17 * * MON-FRI","timezone":"Europe/Helsinki"}` |
| Every 30 min, 09:00–16:30, weekdays | `{"type":"cron","expr":"*/30 9-16 * * 1-5","timezone":"Europe/Helsinki"}` |
| Weekdays at 09:00 | `{"type":"cron","expr":"0 9 * * 1-5"}` |
| Every Monday at 08:00 | `{"type":"cron","expr":"0 8 * * MON"}` |
| First Monday of the month, 08:00 | `{"type":"cron","expr":"0 8 * * MON#1"}` |
| Last day of the month, 18:00 | `{"type":"cron","expr":"0 18 L * *"}` |
| Every 2 hours | `{"type":"interval","every_seconds":7200}` |
| Every 90 min from a start time | `{"type":"interval","every_seconds":5400,"start_at":"2026-12-01T08:00:00+02:00"}` |
| Once | `{"type":"once","at":"2026-12-01T09:00:00+02:00"}` |
| Only in December | add `"active_from":"2026-12-01","active_until":"2026-12-31"` |

Notes:

- Cron uses 5 fields: minute, hour, day of month, month, day of week. There is no seconds field.
  - Macros: `@hourly`, `@daily`, `@weekly`, `@monthly`, `@yearly`.
  - Without `timezone`, the daemon's local zone is used and stored.
  - Daylight-saving changes are handled. A time skipped in spring runs right after the jump. A time repeated in autumn runs once.
- In standard cron, `0 8 1-7 * MON` means "days 1–7 **or** any Monday". Use `MON#1` for "first Monday".
- Intervals are at least 300 seconds. Without `start_at`, they align to the epoch, so `3600` runs on the hour UTC.
- `once` needs a UTC offset and a future time. Once its scheduled run has delivered the prompt and finished, the automation is removed; the sessions it started are kept. If the prompt never arrived (missed, skipped or failed to start), it stays, paused, with the error. **Run now** before the due time does not remove it.

## Overlap, catch-up and history

- **overlap**:
  - `skip` (default): if the previous run's session is still working, the new run is recorded as `skipped`.
  - `allow`: always start a new session.
- **catch_up**: what happens when the daemon was off at run time.
  - `skip` (default): records one skipped run.
  - `run_once`: runs once on startup.
  - Either way, the next run is computed from now. Missed occurrences are never replayed one by one.
- Each run records its trigger (`schedule`, `manual`, `catch_up`), status (`running`, `succeeded`, `failed`, `skipped`), session id and error. The newest 100 runs are kept.
- A run fails if the agent turn fails, or if the agent asks a question. In the second case, open the session to answer it.

## HTTP API

```bash
curl -s localhost:4040/api/automations
curl -s -XPOST localhost:4040/api/automations -H 'content-type: application/json' -d '{
  "name": "CI watch", "project_id": "<project-id>",
  "prompt": "Check CI on main and summarize failures.",
  "schedule": {"type":"cron","expr":"*/30 9-16 * * 1-5","timezone":"Europe/Helsinki"},
  "session_ttl_seconds": 86400 }'
curl -s -XPOST localhost:4040/api/automations/preview -H 'content-type: application/json' \
  -d '{"schedule":{"type":"cron","expr":"0 8 * * MON"}}'
curl -s -XPOST localhost:4040/api/automations/<id>/run
curl -s 'localhost:4040/api/automations/<id>/runs?limit=5'
```

The other routes are `GET`, `PATCH` and `DELETE` on `/api/automations/{id}`. Errors look like `{"error":"invalid_schedule"|"invalid_input"|"not_found","message":"…"}`.
