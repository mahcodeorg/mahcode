# Bug Log: Subagent spinners freeze (visually) when switching sessions

- **Date logged:** 2026-11-15
- **Reported by:** User (observed, not reproduced/fixed yet)
- **Severity:** Cosmetic / UX
- **Area:** Frontend (React Web UI, `frontend/`), session / subagent views

## Symptom

When switching between sessions in the frontend, the spinners shown for
**running subagents** stop spinning. Everything else appears to be visually
"stuck" (looks like nothing is happening), while the backend is fine — the
subagents are genuinely still running and producing output.

## What it is NOT

- Not a backend issue: subagents keep running normally on the daemon side.
- Not a data issue: session state / events appear intact; only the visual
  spinner animation halts after a session switch.

## Likely direction (hypothesis, to verify when implementing)

- Spinner animation state (e.g. a `requestAnimationFrame` / interval loop,
  or CSS animation tied to a component key) is not being reattached or
  restarted when the user switches back to the session's view.
- Possibly the component is re-mounted with a stale `isRunning` flag, or the
  animation tick timer is cancelled on unmount and never restarted on remount.

## Investigation findings (2026-11-15, code read, not fixed)

Root cause confirmed by reading the code: **hydration loses the "running"
status of subagents after a session switch, and the server never re-announces
it.** The CSS animations themselves are fine (`animate-spin`, `shimmer-text`,
`pulse-dot` are pure CSS and survive remounts).

### How the spinner is driven

- `SubagentRow` (`frontend/src/components/session/tools/SubagentRow.tsx`)
  shows `Spinner` + `shimmer-text` purely from `subagentState(card)`
  (`frontend/src/components/session/tools/subagent.ts:37`) — i.e. from
  reducer state: `running` iff `!card.completed` or `child.status === 'running'`.
- Live, this works: `tool_started` sets `completed:false`, and the
  `subagent_spawned` event sets `subagents[childId].status = 'running'`
  (`frontend/src/session/reducer.ts:247-258`).

### What breaks on a session switch

1. **Full remount wipes live state.** `Workspace.tsx:346-348` renders
   `<SessionView key={activeId}>`, so every session switch unmounts the old
   view and remounts a fresh one. `useSession` (`frontend/src/session/useSession.ts:57-84`)
   dispatches `reset` → `initialSessionState()` with an **empty
   `subagents` map** (the `ChildLink`s that said "running" are gone).

2. **Hydration reconstructs wrong statuses** (`frontend/src/session/hydrate.ts:106-150`):
   - Every persisted tool card is built with `completed: true` (line 113).
   - **Foreground child still running:** the assistant message with the
     `subagent` tool call is persisted *immediately* by `LivePersistence`
     (`crates/mahcode-server/src/dispatch_live_persistence.rs:67-95`,
     result `null` until the tool finishes). Hydrate treats a foreground
     spawn with no error as `status: 'completed'` (hydrate.ts:124) → the row
     renders a green **Done** check while the agent is still working.
   - **Background child still running:** `backgroundChildId()` finds the
     child id from the persisted spawn result, but with no completion report
     the status falls back to `live?.status ?? 'unknown'` (hydrate.ts:133).
     Since the `subagents` map was just reset (step 1), `live` is undefined →
     status `'unknown'` → `CircleDashed` + "Status unknown" instead of the
     spinner.

3. **The server does not re-send child run state on (re)subscribe.**
   `ClientCommand::Subscribe` handling (`crates/mahcode-server/src/ws.rs:428-490`)
   re-derives `child_sessions` routing from the DB (so *future* child events
   arrive — the backend is indeed fine) and re-delivers *completed* subagent
   reports (`deliver_pending_subagent_results`), but it never sends anything
   that tells the client "these N descendants are currently `running`".
   `subagent_spawned` is published exactly once at spawn time
   (`crates/mahcode-agent/src/subagent.rs:487,628`) — before the switch, so
   it is lost.

4. `applyChildStatus` (`reducer.ts:154-168`) deliberately ignores
   `status === 'running'` events, and generic `session_status_changed` for a
   child does not flip a hydrated `completed`/`unknown` link back to running.

Result: after switching away and back, a running subagent renders as
"Done" (foreground) or "Status unknown" (background) — visually idle — until
`subagent_completed` finally arrives. Elapsed timer (`useNow`) also stops
because `state !== 'running'`.

### Fix directions (for later)

- **Backend (cleanest):** on Subscribe, emit one event per running
  descendant session (e.g. `session_status_changed { status: 'running' }`
  replayed for running descendants, or a dedicated
  `subagent_status_snapshot` event). `list_descendant_session_ids` already
  exists (`ws.rs:432`); join it against session statuses.
- **Frontend-only fallback:**
  - In `hydrateSession`, treat a `SUBAGENT_TOOLS` call with a `null` result
    as `running` when the parent's `session.status === 'running'`
    (foreground case), and probe `api.getSession(childId)` for background
    children to recover the true status.
  - And/or hoist `ChildLink`s into a module-level cache (like `listCache`
    in `useWorkspaceData.ts`) keyed by child id, so remounts keep live
    statuses across session switches.
- Optional hardening: `applyChildStatus` could accept a `running` event to
  revive a `completed`/`unknown` link that arrives after a snapshot.

### Sidebar / project navigation spinner (related request)

- `SessionRow` (`frontend/src/components/layout/sidebar/SessionRow.tsx:55-58`)
  currently shows only a pulsing dot (`pulse-dot`) for `status === 'running'`
  and hides the time text. Per the request, the list entry should show a
  **real spinner** (reuse `Spinner` from `ui/primitives`) so a busy session is
  visible at list level; `SessionRecord.status` is already kept fresh via
  `session_status_changed` events in `useWorkspaceData` (`LIST_EVENTS`), so
  the data is there — only the row glyph needs upgrading.
- `OverviewCard.tsx:132` already shows a spinner when `running > 0`, which
  can serve as the visual precedent.

## Related request

- On the **session list / project navigation (sidebar)** there should also be a
  **spinner** — a running indicator on the list entry itself, so a busy session
  is visible even when you are not currently inside that session's view.

## Status

- **Fixed (2026-11-16, Phase 11 Unit 19):**
  - `crates/mahcode-server/src/ws.rs`: `ClientCommand::Subscribe` re-emits `SessionStatusChanged { status: Running }` for running descendant sessions.
  - `frontend/src/session/hydrate.ts` & `reducer.ts`: preserves `running` on in-flight foreground subagent calls and revives known `unknown`/`completed` subagent cards on `session_status_changed` (`status: 'running'`).
  - `frontend/src/components/layout/sidebar/SessionRow.tsx`: replaced `pulse-dot` with `Spinner` for running sessions.
