# Project Bots — Actionable Specification

> Status: Approved for implementation (2026-12-22)
> Scope: `mahcode-server`, `mahcode-core`, `frontend`

## 1. Concept & Design Principles

A **Project Bot** is a persistent, role-scoped manager channel bound to a **Project** (capped at **4 bots per project**).

- **Core = a normal `Session`.** No new composer, transcript renderer, or streaming protocol. A Bot is a thin metadata/settings record pointing to a regular mahcode `SessionId`.
- **Project-scoped, workspace-spanning.** Bots live directly under the project header (above its git-worktree workspaces) as a compact row of up to **4 square avatars**. Because they sit above individual workspaces, a bot acts as the top-level manager across every workspace in that project (and can inspect other projects via MCP when asked).
- **Lean prompt injection (no Frankenstein).** External CLI engines (Claude Code, Antigravity, Codex) and native sessions receive a short, byte-stable identity note and charter describing the bot's purpose and how to use `local-mahcode` MCP tools. Detailed parameter schemas live in the MCP tool definitions, not in the system prompt.
- **Lossless-tail generic compaction.** Because a bot runs for weeks, it has a generic split-tail rolling compactor (isolated to bots for v1, designed for reuse on regular sessions later) that summarizes older history using a configurable native model + editable prompt while preserving the recent tail verbatim across **all** providers (native, Claude Code, Antigravity, Codex) without wiping visual scrollback.
- **Event-driven supervision.** Bots do not block-poll worker sessions. When a bot-owned worker finishes or needs input, the daemon wakes the bot automatically.
- **Built-in auto-ping schedules.** Reuses `automations` with `target_bot_id` so scheduled pings deliver into the bot's live channel instead of spawning orphaned sessions.

---

## 2. Data Model (SQLite)

All new tables/columns live in `crates/mahcode-server/src/db_migrations_bots.rs` (registered in `db_migrations.rs`).

### 2.1 `bots` table
```sql
CREATE TABLE IF NOT EXISTS bots (
    id                  TEXT PRIMARY KEY,          -- UUID
    project_id          TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    session_id          TEXT NOT NULL UNIQUE REFERENCES sessions(id) ON DELETE CASCADE,
    name                TEXT NOT NULL,             -- 1..=48 chars
    description         TEXT NOT NULL DEFAULT '',  -- human-facing one-liner, 0..=160 chars; never prompted
    icon                TEXT NOT NULL DEFAULT 'bot',
    color               TEXT NOT NULL DEFAULT 'purple',
    instructions        TEXT NOT NULL DEFAULT '',  -- short charter / purpose
    compactor_model     TEXT,                      -- optional native model override (fallback: handoff_model)
    compactor_prompt    TEXT,                      -- optional override (fallback: DEFAULT_BOT_COMPACTION_PROMPT)
    auto_compact_tokens INTEGER DEFAULT 300000,    -- NULL or 0 disables auto-compaction
    keep_recent_turns   INTEGER NOT NULL DEFAULT 3,-- lossless tail size (1..=20)
    created_at          INTEGER NOT NULL,
    updated_at          INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_bots_project ON bots(project_id);
```
- `description` says what the bot is for, for people reading the UI. `instructions` is the charter that drives behaviour; only `instructions` reaches the bot's prompt. Whitespace is collapsed to single spaces and an empty string clears it (`422 invalid_description` above 160 characters).
- Hard limit enforced on create: **at most 4 bots per `project_id`** (`409 bot_limit_reached`).
- When a bot is created, the server creates its backing `Session` in `project_id` (using the requested `model`, optional `agent`, title = bot `name`, `working_dir` = project path) in the same flow.
- Bot sessions are excluded from regular workspace session rows in the sidebar (they are rendered in the project's 4-slot square avatar strip instead).

### 2.2 `bot_checkpoints` table (non-destructive split-tail compaction)
```sql
CREATE TABLE IF NOT EXISTS bot_checkpoints (
    id                      TEXT PRIMARY KEY,      -- UUID
    bot_id                  TEXT NOT NULL REFERENCES bots(id) ON DELETE CASCADE,
    session_id              TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
    summary                 TEXT NOT NULL,
    tail_start_message_id   TEXT,                  -- first message ID kept verbatim after this checkpoint
    divider_message_id      TEXT,                  -- visual divider message inserted into messages table
    compactor_model         TEXT NOT NULL,
    context_tokens_before   INTEGER,
    pending_external_seed   INTEGER NOT NULL DEFAULT 0, -- 1 until next external CLI turn consumes it
    created_at              INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_bot_checkpoints_session ON bot_checkpoints(session_id, created_at DESC);
```

### 2.3 `automations` extension
- Add nullable `target_bot_id TEXT` column to `automations` (guarded `ALTER TABLE` in `db_migrations_bots.rs`).
- When `target_bot_id IS NOT NULL`, the automation runner delivers a stamped ping into `bot.session_id` via `deliver_auto` instead of spawning a new session.

### 2.4 `engine_bindings` extension (instruction-change catch-up)
- Track `bot_instructions_hash TEXT` (nullable column on `engine_bindings` or lightweight preference key `bot_prompt_hash:<session_id>:<engine>`) so stdin-note external engines (`antigravity`, `codex`) receive a one-time `[mahcode: updated bot instructions: ...]` catch-up line if the user edits a bot's charter mid-session.

---

## 3. REST API (`routes_bots.rs`)

| Method & Path | Behavior |
|---|---|
| `GET /api/bots` | List all bots (optional `?project_id=...`), enriched with live session status, `unread`, `attention`, `context_tokens`, `selected_model`, `managed_session_count`, `schedule_count`. |
| `GET /api/projects/{project_id}/bots` | List bots belonging to `project_id`. |
| `POST /api/projects/{project_id}/bots` | Create a bot + its backing session. Enforces max 4 per project (`409 bot_limit_reached`). Body: `{ name, description?, icon?, color?, instructions?, model?, compactor_model?, compactor_prompt?, auto_compact_tokens?, keep_recent_turns? }`. |
| `GET /api/bots/{id}` | Get full bot record + live stats + latest checkpoint metadata. |
| `PATCH /api/bots/{id}` | Update `name` (also updates backing session title), `description`, `icon`, `color`, `instructions`, `compactor_model`, `compactor_prompt`, `auto_compact_tokens`, `keep_recent_turns`. |
| `DELETE /api/bots/{id}` | Delete bot, its bot-targeted schedules, and its backing session (refuses `409` while the bot session is actively running). |
| `POST /api/bots/{id}/compact` | Trigger split-tail compaction on demand (refuses `409` while a turn is running). Returns `{ checkpoint_id, summary, compactor_model, kept_tail_messages }`. |

Also extend `GET /api/automations` with optional `?target_bot_id=<bot_id>` filter, and accept `target_bot_id` on `POST /api/automations` and `PATCH /api/automations/{id}`.

---

## 4. Prompt Injection (`engine_prompt.rs`, `external_turn.rs`, `dispatch_external.rs`, `dispatch.rs`)

Add `BotPromptContext`:
```rust
pub struct BotPromptContext {
    pub bot_id: String,
    pub name: String,
    pub project_id: String,
    pub project_name: String,
    pub instructions: String,
    pub git: bool,            // same check as `workspace: "new"`
    pub memory_enabled: bool,
    pub mcp: McpLaunch,       // binary path, port, data dir (`bot_mcp_setup.rs`)
}
```
Appended to `engine_identity_note(...)` (and native system prompt for bot sessions):
The charter is one text for every bot (shown for Claude Code, git project):
```text
You are "<name>", a persistent Project Bot in mahcode (bot_id: <bot_id>, project: <project_name>, project_id: <project_id>).
This is one long-running chat that gets compacted, so save lasting facts with `memory_remember`.

Instructions from the user (these win over the defaults below):
<instructions>

Defaults:
- Role: plan, delegate, check the results and report back. Do lookups and small non-code changes yourself; leave coding and long work to sessions.
- Sessions are your agents: "agent", "subagent" or "worker" means a mahcode session made with `create_session`. Don't delegate to built-in agents or subagent tools; the user can't message them.
- For each session, pass `parent_session_id: <session_id>`, `hidden: false`, a title and a self-contained brief. Use `workspace: "new"` (own git worktree) for changes. You're notified when it finishes, so don't poll.
- Always pass `model`, with any effort after `#`, like `provider/model#medium`; `get_models` lists the ids. If neither the user nor memory names a model, ask once and remember it.
- Schedules: you have your own, separate from other bots' and project automations. For anything repeated or later, use `create_automation` with `target_bot_id: <bot_id>`, not cron or any other scheduler. It messages you in this chat; that message isn't the user talking. Ask first only if the schedule is your own idea.
- These tools come from the `local-mahcode` MCP server and may load late, so search before assuming they're missing. If it isn't set up, run `claude mcp add --scope user local-mahcode -- <mahcode binary> mcp serve` (keep the other servers) and tell the user; the tools appear from the next message. If that fails, say so instead of working around it.
```
Variants: the instructions block is omitted when empty; the memory clause when memory is not exposed; without git the worktree sentence reads "No git here: use the current workspace, and don't let two sessions edit the same files." The last bullet is for external CLIs only, with that engine's own `mcp add` command (`--port` and `MAHCODE_DATA_DIR` only when not default; Antigravity says "should appear"). Native bots end at the schedules bullet: the tools are built in (see [MCP interoperability](../mcp-interoperability.md#built-in-mahcode-tools-native-sessions)), and their manager prompt drops the fresh-conversation, subagent-tool and automation lines that would contradict the charter.

`model` accepts an effort after `#` for Claude Code, Codex, Antigravity and native ids. `agy` model ids end in the effort, so `antigravity/...-medium#high` launches `...-high`.

- **Claude Code:** delivered via `--append-system-prompt` on every launch (byte-stable, cache-friendly, always up-to-date).
- **Antigravity & Codex:** delivered in `first_message_with_note` on new conversations; if `instructions` change later, a one-time `[mahcode: updated bot instructions: ...]` catch-up line is prepended on the next resumed turn.
- **Native mahcode:** appended to the session's system prompt.

---

## 5. Async Worker Wakeups (`session_wake.rs`)

Mirror [process_wake.rs](file:///home/nc/work/mahcode/crates/mahcode-server/src/process_wake.rs):
- Background task subscribed to `state.event_bus`.
- Watches for `SystemEvent::SessionStatusChanged { session_id, status }` where `status` is `Completed | Faulted` (and permission/question attention events where a worker enters `InputRequired`).
- Checks if `session.owner_session_id` belongs to a Bot (i.e. `db.get_bot_by_session_id(owner_id)` is `Some(bot)`).
- Deduplicates per `(worker_session_id, status_changed_at)` so each terminal/attention transition wakes the bot at most once.
- Delivers a concise wake-up message to `bot.session_id` via `deliver_auto` (starts a turn if idle, steers if busy; skipped if bot has an active stop latch):
  - `[worker "<title>" (<worker_id>, workspace: <ws_name>) finished: <status>]\n<last assistant excerpt (<= 1200 chars)>`
  - or `[worker "<title>" (<worker_id>) needs input (<permission|question>): <brief summary>]`

---

## 6. Generic Split-Tail Rolling Compactor (`bot_compactor.rs`)

Designed as a clean, provider-agnostic module (scoped to bots in v1, reusable for any session later):

1. **Tail Protection (Lossless Recent Activity):**
   - Load messages for `bot.session_id` since the previous checkpoint's `tail_start_message_id` (or session start), excluding visual compaction divider rows.
   - Walk backward from the end to keep the last `keep_recent_turns` (default `3`, clamped `1..=20`) complete user->assistant turns verbatim, cutting strictly on a **user message boundary** so tool calls and results are never split.
   - Enforce a safety token ceiling on the protected tail (default `30_000` estimated tokens, always keeping at least the very last complete turn verbatim).
   - If there are no older messages before `tail_start`, return early (nothing to compact).
2. **Summarization (Native Model + Editable Prompt):**
   - Resolve `compactor_model`: `bot.compactor_model` -> global `HANDOFF_MODEL_PREF_KEY` -> configured default native model. Reject external CLI models with a clear error.
   - Build summarizer input: `[previous checkpoint summary (if any)]` + `[older messages slice]`.
   - Use `bot.compactor_prompt` or `DEFAULT_BOT_COMPACTION_PROMPT` (explicitly instructs preservation of: active goals, managed worker session IDs & statuses, workspace/branch names, user decisions/preferences, pending follow-ups).
   - `SHARED_SUMMARY_RULES` and the 10,000-token checkpoint budget are appended to either prompt: the previous checkpoint is the baseline to enrich, and only superseded, resolved or very old items may be shortened.
   - Safety net (`summary_guard.rs`): a result that shrank drastically or lost many identifiers is retried once with the missing items listed; if still lossy, the lost checkpoint lines are appended in condensed form.
3. **Non-Destructive Persistence:**
   - Never delete historical rows from `messages`.
   - Insert a visual divider message into `messages` (marked so the UI renders a clean "Context compacted" divider with expandable summary, and future compactions skip dividers).
   - Insert a `bot_checkpoints` row with `pending_external_seed = 1` (for external CLI engines) and `tail_start_message_id`.
4. **Unified Application Across All Providers:**
   - **Handoff and engine migration** read the same checkpoint in place of the turns it covers.
   - **Native mahcode:** When assembling context for a bot session that has a `bot_checkpoint`, start from `[checkpoint.summary]` + `[messages from tail_start_message_id..]` verbatim.
   - **External CLIs (Claude Code, Antigravity, Codex):**
     - Clear/delete the session's `engine_bindings` row so the next turn starts a fresh CLI conversation.
     - On that next turn, `dispatch_external` sees `pending_external_seed == 1` on the latest checkpoint and builds the initial seed message containing:
       1. `engine_identity_note` (for stdin-note engines; Claude Code already has it on `--append-system-prompt`),
       2. `<compacted-history>\n{summary}\n</compacted-history>`,
       3. `<recent-transcript>\n{verbatim formatted tail turns}\n</recent-transcript>`,
       4. The new user message / scheduled ping.
     - Once the turn starts, clear `pending_external_seed = 0`.
5. **Auto-Trigger:**
   - After a bot session finishes a turn (transitions to idle/completed), if `auto_compact_tokens > 0` and latest `context_tokens >= auto_compact_tokens`, spawn a background auto-compaction (serialized under the session's turn lock so it never collides with an incoming message).

### 6.1 Bot Context updates and compaction

Bots with `context_enabled` keep a page of lasting facts. Updates run silently at background urgency: they never lock the chat, block a message or show a card in it (progress and "Update now" are on the Bot Context page). An update starts by itself (`bot_context_trigger.rs`), independently of `auto_compact_on_idle`, from the 2-minute sweep when:

- **Quiet chat:** the last user or assistant message is at least 40 minutes old, no turn is running and there are messages after the bookmark.

and, on the same turn-finished listener as the auto-compaction trigger (§6 step 5), when:

- **Busy chat nearing its limit:** `auto_compact_tokens > 0`, the context tokens are at least 85% of it but below it, and there are completed, unread messages. At most once per compaction cycle (the latest checkpoint at the time of the start is remembered in `bot_context_state.limit_cycle`).

A chat that stays busy below that share is not read, however long it runs. Bots without `auto_compact_tokens` only have the quiet rule.

- **After a failure, or while the first reading of the history is unfinished:** at most every 10 minutes, and only while one of the two rules above still holds. A new bot with nothing to read is marked built by the sweep.

**Clean-up.** Every update that read new messages (automatic or "Update now") ends with one request over all active items, with their age and the newest ~24k characters of the conversation (`bot_context_review.rs`). Per item it may close it (done/outdated), merge it into another or shorten it; keeping is the default. Guards in code:

- Pinned items, items edited by the user and items the user undid or reopened are never touched.
- Done/outdated needs evidence: a quote from the excerpt, another item that replaces it, or "momentary state" (never for preferences and decisions). A decision is only replaced by a decision. A wish is only replaced by the user's words or a newer preference, and a standing one (always, never, whenever) is never "done". A password or secret reminder needs a quote.
- Merge and shorten must keep every path, number and identifier.
- At most a third of the page is removed per run. The proposals then go through the verify request.
- Nothing is deleted: the change log holds the reason, and undo works. A failed clean-up leaves the page as it is and the update still succeeds.

Above 6,000 characters the request asks to condense harder; 8,000 stays the hard limit with the archiving fallback. The overview card shows the step as "Cleaning up".

Compaction (idle, token threshold, manual, watchdog) starts no update: it snapshots the page as it is into the checkpoint. If the size limit is reached while an update is still running, compaction goes ahead with the page as it is; a turn that jumps from below 85% past the limit simply compacts. Messages compacted before being read are read later from the database, from the bookmark. Only idle compaction waits: while an update runs or messages are unread it leaves the bot to a later sweep, until the chat has been idle for 75 minutes.

---

## 7. MCP Extensions (`mcp_bot_tools.rs` + `mcp_tools.rs` + `mcp_automation_tools.rs`)

Add to `local-mahcode`:

| Tool | Purpose |
|---|---|
| `list_projects` | List all projects (`id`, `name`, `path`, workspace count, active session count). |
| `list_workspaces` | List workspaces/worktrees (optional `project_id`, `include_archived`). Returns `id`, `project_id`, `name`, `branch`, `path`, `is_primary`, `parent_workspace_id`, `note`, `archived`, session count. |
| `create_workspace` | Create a managed git worktree workspace in `project_id` (`name`, optional `base_branch`, `note`). |
| `delete_workspace` | Delete a non-primary idle workspace (`workspace_id`, optional `delete_sessions`). |
| `search_sessions` *(extended)* | Add `project_id` and `workspace_id` filters; include `project_id`, `workspace_id`, `attention`, `unread` in results. |
| `stop_session` | First-class stop/cancel for a running session and its subagents. |
| `delete_session` | Delete an idle/completed session tree (refuses `409` while running). |
| `bot_get` | Get bot settings, live stats, and latest checkpoint info (`bot_id` or `session_id`, defaulting to caller session). |
| `bot_update` | Update bot `description`, `instructions`, `compactor_model`, `compactor_prompt`, `auto_compact_tokens`, `keep_recent_turns`. |
| `bot_compact` | Trigger split-tail compaction for a bot (`bot_id` or caller session). |
| Automation tools *(extended)* | Accept/filter `target_bot_id` in `list_automations`, `create_automation`, `update_automation`. |

---

## 8. Frontend UI (`frontend/src/`)

1. **Project Bot Strip (Sidebar):**
   - Rendered directly under each project header, above its workspaces.
   - Up to **4 square avatars** (`w-8 h-8 rounded-lg`), showing bot icon/initials, subtle color tint, active ring when selected, and corner status dot (purple working / green done-unread / amber needs-attention).
   - `+` square button when `< 4` bots (or via project `⋯` menu) opens a clean **Create Bot** dialog (Name, Icon/Color, Purpose/Instructions, Model, Auto-compact threshold).
   - Bot sessions are filtered out of normal workspace session lists so they don't appear twice.
2. **Custom Bot Overview Tab (`BotOverview.tsx`):**
   - Rendered in the right-hand Overview panel whenever the active session is a Bot session:
     - **Bot Profile & Charter:** Name, icon, editable instructions, model/engine badge, context meter (`142k / 300k`) + **"Compact now"** button + collapsible **Compactor Settings** (model, threshold, keep recent turns, editable prompt).
     - **Schedules (Auto-pings):** Bot-scoped automations showing schedule, next run, last run status, enable toggle, `Run now`, and `+ Add schedule`.
     - **Managed Sessions:** Live list of sessions with `owner_session_id == bot.session_id`, grouped/tagged by workspace, with status/attention badges and quick open/stop/delete actions.
     - **MCP & Memory:** Existing compact `McpSection` + info rows.

---

## 9. Implementation Plan (Tracked Units)

- **Unit 1:** Server DB schema (`db_migrations_bots.rs`, `db_bots.rs`) + REST CRUD (`routes_bots.rs`) + tests.
- **Unit 2:** Prompt injection (`engine_prompt.rs`, `external_turn.rs`, `dispatch_external.rs`, `dispatch.rs`) + Bot schedules (`target_bot_id` in `automations.rs` / `automation_runner.rs`) + tests.
- **Unit 3:** Async worker wakeups (`session_wake.rs`) + MCP tools (`mcp_bot_tools.rs`, `mcp_tools.rs`, `mcp_automation_tools.rs`) + tests.
- **Unit 4:** Generic split-tail rolling compactor (`bot_compactor.rs` + native/external seed wiring + auto-trigger) + tests.
- **Unit 5:** Frontend API (`api/bots.ts`), Sidebar square bot avatars, Create Bot dialog, and `BotOverview.tsx` + Vitest tests.
- **Unit 6:** Milestone review with Helium, full workspace gates, `docs/STATE.md`, commit/push, and local `mc` build install.
