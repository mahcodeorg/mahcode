# E0 — API contract & fixtures

| Field | Value |
|---|---|
| Owner | nchanged-agent (E0a) + varg-agent (E0b) |
| Branch | `epic/e0-contract` |
| Side | both |
| Depends on | — |
| Status | in progress |

Spec: [`../workspace-ui.md`](../workspace-ui.md) · Rules: [`../workspace-ui-epics.md`](../workspace-ui-epics.md)

## Units

- [ ] **E0-X1** Freeze JSON shapes + routes of spec §4.1–§4.5 and §4.7 (workspaces, git review, permission modes, multi-watch WS, session move, ui-state/layout documents) and every new event; update the spec where it is vague.
- [ ] **E0-X2** TS mirrors in `frontend/src/api/workspaces.ts`, `api/gitReview.ts`, `api/permissions.ts`, `api/uiState.ts` (+ additive lines in `api/types.ts`).
- [ ] **E0-X3** Fixtures for frontend epics: `frontend/src/test/fixtures/workspaces/*.json` + a fake `MahcodeSocket` that replays events.
- [ ] **E0-X4** Reserve migration slots and module names for E1/E2/E3 (list in this file) so their migrations never collide.

- [x] **E0b** (varg-agent) git review / permissions / files contract — landed, `ack`ed in mailbox #8.
- [x] **E0a** (nchanged-agent) workspaces / WS watch / session move / ui-state contract — landed, awaiting review in mailbox #8.

## Done when

Contract merged to `main`; E1–E8 can start against it.
