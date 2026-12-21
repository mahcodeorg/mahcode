# BACKLOG

Bugs and issues found in the `mahcode` harness. Newest entries should be appended to the bottom with a sequential ID, date, and reproduction notes.

---

## BUG-005 — Transcript `Loading earlier messages…` spins forever on small viewports

**Status:** Fixed (2026-12-21)
**Reported:** 2026-12-21
**Severity:** High

### Description
When a session's transcript is shorter than the viewport (e.g. a single collapsed `Worked >` turn containing many assistant/tool messages), `Transcript.tsx` auto-calls `onLoadMore()` because `scrollHeight <= clientHeight + 120`. Each page fetches 20 messages (`HISTORY_PAGE_SIZE` in `useSession.ts`) that fold into the same collapsed turn, so `scrollHeight` never grows and it chains page after page indefinitely.

Two compounding bugs make it loop forever:

1. **Load vs. trim loop:** Once `items.length > 60` (3+ pages), any scroll event while `loadingOlder` is `true` hits `onTrimToLatest()` (`Transcript.tsx` L102-L106), which slices `items` back to 20 and resets `hasMoreHistory: true` (`hydrate.ts` L277-L293), restarting the loop from scratch.
2. **Infinite retry on error:** `useSession.ts` swallows errors with `.catch(() => undefined)` (L295-L300) while leaving `hasMoreHistory = true`; when `loadingOlder` flips back to `false`, `useLayoutEffect` immediately refires `onLoadMore()`.

### Reproduction
- Open a session whose transcript fits within the viewport (collapsed turns, few visible rows).
- Scroll slightly or wait for the auto `onLoadMore()` to fire.
- `Loading earlier messages…` spinner appears and never clears; sequential history page requests chain indefinitely.

### Related session
- `019741c5-9015-4776-a57c-81bef4253c68` — "Troubleshoot Stuck Chat Session", idle, last outcome completed.
- Root session `18a5d516-77f9-453f-9826-2dc209a57b2a` ("Handoff and Summarizer UI Animations") faulted due to `provider error: rate limit exceeded: OpenCode Go usage limit reached (5-hour...)`. It has 392 messages (387 assistant/tool in one turn), which kept its viewport small and triggered the loop.

### Expected behavior
- `onLoadMore()` should not auto-fire when the transcript is already fully rendered and fits the viewport.
- Trim should not reset `hasMoreHistory` to true in a way that restarts an unbounded load loop.
- Errors during history load should set `hasMoreHistory: false` and stop retrying instead of looping forever.

### Resolution
- `d151ae8`: auto-fill only re-requests older history when the previous page grew the content (`transcriptPaging.ts` `shouldAutoFill`); trim never runs while `loadingOlder` and only when content overflows 2× the viewport (`shouldTrim`); a failed page fetch clears `hasMoreHistory` and shows an error notice instead of retrying.

---

## BUG-006 — "Sessions UI Redesign" session spent 23 min on git/mailbox investigation instead of the UI redesign, then faulted

**Status:** Fixed (2026-12-21)
**Reported:** 2026-12-21
**Severity:** Medium

### Description
Session `eef8d4b2-9ac7-43f8-b1f9-3308a7980e58` ("Sessions UI Redesign") was asked to redesign the session UI (taller rows, context window gauges, more info). The model (`opencode-go/deepseek-v4.1-flash#high`) spent ~23 minutes (17:24–17:47) investigating git/mailbox coordination state instead of doing the UI work, then the session faulted.

### What happened (from transcript)
1. **Started well:** Read the user's screenshot, began exploring session UI code (`SessionMiniRow.tsx`, `index.css`, `SummaryProgressCard.tsx`, `SessionStatusReport`).
2. **Got distracted by cross-agent mailbox:** Found nchanged-agent's uncommitted #52 changes (mailbox #52 handoff/summarizer progress card) in the shared working tree. Spent most of the session stashing, pulling, checking file timestamps, checking if nchanged-agent's Vite dev server was running, examining `/proc/*/cwd`, and trying to determine ownership of the changes.
3. **Never reached the UI redesign:** The transcript shows the agent proposing a refined session-row design (mock2.png, 320px width, snake-border progress, shimmer text) but then getting pulled back into git state investigation. The session faulted at 17:47:23 without implementing any of the redesign.

### Root cause
The agent was context-switched from the user's actual request (session UI redesign) into mailbox/git coordination work that belongs to nchanged-agent (#52). It should have either: (a) asked the user how to handle the conflicting changes, or (b) noted the conflict and proceeded with the UI redesign in files that weren't contested.

### Reproduction
- Session `eef8d4b2-9ac7-43f8-b1f9-3308a7980e58`, status `faulted`, last_outcome `failed`.

### Expected behavior
- When an agent finds uncommitted changes from another agent in the working tree, it should surface the conflict to the user quickly rather than spending 20+ minutes investigating.
- The agent should stay focused on the user's requested task (session UI redesign) and delegate/ask about coordination conflicts.

### Resolution
- `AGENTS.md` §0 item 9: another side's uncommitted changes are left alone and never investigated; stage only your own hunks; a refused `git pull --rebase` is not a blocker (`git fetch` and read the mailbox from `origin/main`); if the task truly needs those files, say so to the user in one line and keep going.

---

## BUG-007 — "Handoff and Summarizer UI Animations" session faulted on OpenCode Go rate limit

**Status:** Fixed (2026-12-21)
**Reported:** 2026-12-21
**Severity:** High

### Description
Session `18a5d516-77f9-453f-9826-2dc209a57b2a` ("Handoff and Summarizer UI Animations") faulted due to:
> `provider error: rate limit exceeded: OpenCode Go usage limit reached (5-hour, resets in 1h 14m)...`

The session has **392 messages** (387 assistant/tool messages inside a single turn, only 2 user messages at the start). Its last assistant message was cut off mid-sentence at "Now let me check the mailbox and commit:".

### Impact
- Because the session faulted, its tab shows a red dot in the UI.
- The huge single-turn transcript (387 collapsed assistant/tool messages) kept the viewport small, which triggered the `Loading earlier messages…` infinite load loop (BUG-005) when this session was opened in another session ("Troubleshoot Stuck Chat Session").

### Related sessions
- `019741c5-9015-4776-a57c-81bef4253c68` — "Troubleshoot Stuck Chat Session" (diagnosed both this fault and BUG-005).

### Expected behavior
- The session should not be left faulted with a partial last message; the user should be able to resume or retry after the rate limit window clears.
- Provider rate-limit errors should surface a clear retry-after time and offer to resume the turn rather than faulting the session.

### Resolution
- `0fbd941`: `mahcode-agent/src/quota_window.rs` recognises usage-window 429s; when the reset is longer than 2 min (or unknown with a usage-limit/quota marker) the runner fails at once instead of ten short retries, and the error says when it resets and that sending a message resumes the saved conversation. Short 429s still retry.
- `d151ae8`: faulted sessions show a **Continue** button under the trailing error notice (sends `continue`).
- Not done: automatic resume once the window resets.

---

## BUG-008 — Foreground Claude Code subagent: "working", nothing displayed

**Status:** Fixed (2026-12-21)
**Reported:** 2026-12-21
**Severity:** High

### Description
In a Claude Code engine session (`d15344c8-c284-46b1-9799-eeb34366622a`), a foreground `Agent` call
(`run_in_background: false`) showed the subagent in the Subagents panel but nothing in the transcript.
In the DB, the parent's Agent result was stored raw (`[Subagent hand-back] …`), without the
`{"child_session_id": …}` wrapper, so the card lost its link to the child session.

### Root cause
Claude Code emits `task_started` / `task_notification` / `background_tasks_changed` for **every** Agent
subagent. `external_events.rs` treated `task_started` as "background":
- the foreground child was finished early by its `task_notification`;
- it counted an engine wake that never comes, so the turn could wait on a missing `result`;
- the late foreground tool result then found no child and was published unwrapped.

### Resolution
- `f39aadd`: `task_started` only records the task id (`InlineSubagents::set_task_id`). Background is set by
  `run_in_background: true` or the "Async agent launched" receipt.
- A foreground child's `task_notification` is ignored; its own tool result finishes it and keeps the card link.
- Tests: `foreground_agent_with_task_events_expects_no_wake_and_keeps_its_link`,
  `run_in_background_input_marks_the_child_and_task_ids_do_not`.
- Not verified against a freshly captured foreground stream: the nested CLI could not authenticate. The
  fix is based on the recorded background stream and the production DB rows.
