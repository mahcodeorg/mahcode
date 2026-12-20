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
- [~] **P5-U2** (U2a storage+API done; U2b engine flags + native policy + MCP prompt tool next) server permission modes (`permission_mode`, engine flag mapping, native `PermissionCoordinator` policy) (+tests).
- [ ] **P5-U4** `/files` endpoint + `@` file popover.

## Done when

Spike findings written into spec §4.3; `permission_mode` enforced per engine (default `full-access`); `/files` + `@` popover working.
