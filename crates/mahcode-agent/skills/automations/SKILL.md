---
name: automations
description: Create, inspect, change, run and schedule automations (scheduled prompts that start a new session in a project on a cron, interval or one-time schedule).
---

# Automations

An automation is a named, scheduled prompt bound to a project. Each time it fires, the daemon creates a new, normal session in that project (all tools, subagents, MCP servers and agent profiles) and sends the prompt as the user message. Produced sessions are titled `<automation name> · <date time>` and are tagged with the automation id.

## Tools

Use the built-in `mcp__local-mahcode__*` tools:

- `list_automations` (optional `project_id`, `target_bot_id`) and `get_automation` (`id`; includes recent runs) only read.
- `preview_schedule` (`schedule`) validates a schedule and returns its English description and next 5 runs. Always preview before creating when the user describes a schedule in words, and show the description back.
- `create_automation`, `update_automation`, `delete_automation` and `run_automation` change things. In the `ask` permission mode the user approves each change; if they deny, do not retry unless asked. `create_automation` defaults `project_id` to the current project.
- Sessions started by an automation, and subagents, cannot change automations; say so if asked from such a session.

Create fields: `name` (≤80 chars), `prompt`, `schedule`, optional `project_id`, `target_bot_id` (message a Project Bot instead of starting a session), `enabled` (default true), `model` (null = default), `agent` (null = Code), `session_ttl_seconds`, `overlap`, `catch_up`. `update_automation` takes `id` plus only the fields to change; `null` clears `model`, `agent` or `session_ttl_seconds`.

Write the prompt so it is self-contained: the new session has no memory of this conversation.

## Schedule JSON

Cron (standard 5 fields: minute hour day-of-month month day-of-week; ranges `1-5`, lists `1,15`, steps `*/15`, names `MON-FRI`, `JAN`, macros `@hourly @daily @weekly @monthly @yearly`). The time zone is an IANA name; omitted means the daemon's local zone. DST is handled: a time skipped by spring-forward runs right after the gap, a repeated time on fall-back runs once.

| Want | Schedule |
| --- | --- |
| Every hour | `{"type":"cron","expr":"0 * * * *"}` |
| Every 15 min, 09:00–17:45 on weekdays | `{"type":"cron","expr":"*/15 9-17 * * 1-5","timezone":"Europe/Helsinki"}` |
| Weekdays at 09:00 | `{"type":"cron","expr":"0 9 * * MON-FRI","timezone":"America/New_York"}` |
| Every Monday at 08:00 | `{"type":"cron","expr":"0 8 * * MON"}` |
| Twice a day | `{"type":"cron","expr":"0 9,17 * * *"}` |
| 1st of every month at 06:00 | `{"type":"cron","expr":"0 6 1 * *"}` |
| First Monday of the month at 08:00 | `{"type":"cron","expr":"0 8 * * MON#1"}` |
| Every 2 hours from a start time | `{"type":"interval","every_seconds":7200,"start_at":"2026-12-01T08:00:00+02:00"}` |
| Once | `{"type":"once","at":"2026-12-01T09:00:00+02:00"}` |
| Bounded | add `"active_from":"2026-12-01","active_until":"2026-12-31"` to a cron or interval |

Notes:
- "First Monday of the month": in standard cron, `0 8 1-7 * MON` means day 1–7 **or** Monday (every Monday). Use the `MON#1` extension shown above instead (`#n` = nth weekday, `L` = last, e.g. `5L` last Friday).
- `*/30 9-16` ends at 16:30; use `9-17` if 17:00–17:30 should be included.
- Interval minimum is 300 s. Without `start_at`, intervals align to multiples of `every_seconds` since 1970-01-01 UTC (3600 = on the hour UTC).
- `once` needs an explicit UTC offset and must be in the future; use it for anything that happens once. It is removed automatically after it runs, so don't delete it (one whose prompt never arrived stays, paused).
- Only 5-field cron; no seconds field.

## TTL, overlap, catch-up

- `session_ttl_seconds` (300–7776000): delete each produced session after that much inactivity. Suggest a TTL for frequent automations (e.g. 86400 for hourly jobs) so sessions do not pile up; omit it for reports the user wants to keep.
- `overlap`: `skip` (default) records a skipped run if the previous run's session is still busy; `allow` always starts a new session.
- `catch_up`: after the daemon was offline past a run time, `skip` (default) records one skipped run; `run_once` fires one catch-up run. Either way the next run is computed from now.

## Other interfaces

- UI: Automations page per project (create, edit, enable/disable, run now, run history).
- MCP (daemon `/api/mcp`, external CLIs and clients): the same tools. These are operator-level and do not prompt.
- HTTP: `/api/automations` (see docs/guides/automations.md).
