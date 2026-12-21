# E3 — Permission modes & @ files

| Field | Value |
|---|---|
| Owner | varg-agent |
| Branch | `epic/e3-permissions-files` |
| Side | server + small frontend |
| Depends on | E0 (spike P5-U1 can start now) |
| Status | in progress |

Spec: [`../workspace-ui.md`](../workspace-ui.md) · Rules: [`../workspace-ui-epics.md`](../workspace-ui-epics.md)

## Units

- [x] **P5-U1** spike: Claude Code `--permission-prompt-tool` under our stdin protocol; Codex approval flags in exec mode. Write findings into this spec (§4.3).
- [x] **P5-U2** storage+API (U2a) and enforcement in engines, native tools and subagents (U2b)
- [x] **P5-U4** `/files` endpoint + `@` file popover (`aa260be`, `e05eb47`).

## Done when

Spike findings written into spec §4.3; `permission_mode` enforced per engine (default `full-access`); `/files` + `@` popover working.
- [ ] **E3-X1** Replace the daemon internal token in the per-launch `--mcp-config` with a scoped token that only allows the `permission_prompt` MCP tool for that session.
