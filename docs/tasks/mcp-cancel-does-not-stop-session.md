# Bug: MCP `debug_cancel_subagent` does not stop a session

**Status: fixed 2026-11-15** (`session_stop.rs`, see docs/STATE.md).

Found 2026-11-15 on local mahcode, session `2747dfc1-8367-4ac9-8603-ab91bbd4e86b` (llm_trading EPIC 2 manager), while
trying to stop a long multi-agent run from an external MCP client (Claude Code).

## Symptoms
1. `debug_cancel_subagent(<root session>)` returns `{"cancelled": true}`, but the session starts working again within
   seconds.
2. Each further cancel "succeeds", and the session then resumes with **older messages** that had been sent through
   MCP `send_message` while it was busy. They come back in order, one turn per cancel. It took several cancels in a
   row to reach `idle`.
3. `debug_cancel_subagent(<child session>)` on a running subagent (`cc6c2da9-…`, golang-code) returned
   `{"cancelled": false}`. Later the child's row flipped to `faulted`, at the same moment the parent was cancelled.
4. The web UI Overview panel still shows that child with a spinner ("1 running") although the server reports
   `faulted`, no runner exists, and nothing has written to the workspace since. The UI is stale.

## Root causes (from reading the code; verify)
A. **Missing stop latch.** `mcp.rs::handle_tool_cancel_subagent` only fires the `CancellationToken` in
   `active_cancellations`. Both HTTP `POST /api/sessions/:id/cancel` (`routes.rs::cancel_session`) and the websocket
   interrupt (`ws.rs` ~l.495) first call
   `state.db.set_stop_latch(&id, SessionStopSource::ManualUser)`. Without the latch the watchdog runtime
   (`watchdog_runtime.rs`, which checks `has_stop_latch`) keeps nudging a root session that has `.mc/watchdog.md`.
B. **Queued turns survive a cancel.** `mcp_tools::handle_send_message` → `session_launch::spawn_user_turn` spawns a
   tokio task per message. Each task blocks on `db.turn_lock(session_id)` in
   `dispatch::dispatch_turn_with_messages`. Cancelling the running turn releases the lock, and the next waiting task
   starts a new turn (and `dispatch.rs` ~l.404 clears the stop latch). So a cancel only skips to the next queued
   message.
C. **Children are not cancelled.** The MCP cancel only looks up `active_cancellations[session_id]`. Child runners
   live in `state.child_controls`, so a running subagent is not found (`cancelled:false`), and the parent's
   descendants are not cancelled. `routes_session_meta.rs::cancel_tree` already does this correctly for delete.
D. **UI not notified.** When a child ends `faulted` this way, no status event seems to reach the UI, so the
   subagent list keeps spinning.

## Proposed fix
1. Add a shared `stop_session(state, id)` (new module, e.g. `session_stop.rs`) and use it from the MCP cancel, HTTP
   cancel and websocket interrupt. It should:
   - collect `tree = db.list_session_tree(&id)` (the session plus all descendants)
   - for every session in the tree: `set_stop_latch(ManualUser)`, then **bump a per-session turn epoch**
   - fire the tree's `active_cancellations` tokens
   - for each `child_controls` handle in the tree that is active
     (`routes_session_meta::child_is_active`), call `handle.cancel().await`. Resolve the top root via
     `parent_session_id` for `list_authorized`, or use `get_authorized(root, child)`.
   - publish `SessionStatusChanged` for each session that changed status, so the UI updates
   - return `{ cancelled: <anything was running or queued>, sessions: [...] }`
2. Turn epoch: add `turn_epochs: Mutex<HashMap<SessionId, u64>>` to `Database` (next to `turn_locks`), with
   `turn_epoch(id)` and `bump_turn_epoch(id)`. In `dispatch_turn_with_messages`:
   - read the epoch **before** awaiting the lock
   - after acquiring it, if the epoch changed, drop the turn: do not run it, do not clear the latch
   - persist the user message as "discarded" or at least log it, so nothing vanishes silently
   Messages sent **after** the cancel read the new epoch and run normally.
3. Make `handle_tool_cancel_subagent` async and route it to `stop_session`. Update the tool description: "Stops the
   session and all its subagents, discards queued messages, and blocks the watchdog until a new message arrives."
4. UI: on `SessionStatusChanged` with `faulted|cancelled|idle` for a child, clear its spinner in the Overview panel.

## Checks / acceptance
- Unit tests in `mcp_tests.rs` / dispatch tests:
  - (a) Cancel with 3 queued `send_message` turns: none of them run, and the session ends `idle`.
  - (b) A message sent after the cancel runs.
  - (c) Cancel on the root also cancels a running child runner. The child ends `cancelled`, not `faulted`, and the
    root's subagent list shows no running children.
  - (d) The stop latch is set after an MCP cancel, and the watchdog does not resume the session.
  - (e) A cancel on a child id cancels only that subtree.
- Manual check:
  1. Create a session in a repo that has `.mc/watchdog.md`, start a long turn, and queue 2 messages.
  2. MCP cancel once.
  3. Confirm the status stays `idle` for at least 2 minutes, no files change, and the UI shows no spinner.
- Regression: the HTTP cancel and websocket interrupt behave exactly as before, plus they now also discard the queue.

## Related
`docs/tasks/mcp-tools-call-content-wrapping.md` (earlier MCP bug from the same client).
