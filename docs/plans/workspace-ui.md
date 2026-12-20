# Workspace UI — Host → Project → Workspace → Sessions

Status: **spec, not started** · Author: manager session · Date: 2026-12-20

This spec reorganizes the mahcode web/desktop UI around an explicit **workspace model**:
a left sidebar grouped *Host → Project → Workspace (git worktree) → agent sessions*, a
tabbed + split-pane main area where each pane is a live agent chat, a calmer chat
transcript that folds a finished turn behind a "Worked for 4s" row, a composer with a
permission-mode picker, and a git review/commit/PR loop per workspace.

The design target is a reference agent IDE whose source we studied (MIT licensed, see
Appendix A for the source map). We copy its **information architecture and visual
language**, not its code or name. The Rust core (sessions, engines, subagents, attached
sessions, per-session worktrees, relay, automations, quota) already covers most of what
the reference app does in its backend; the gap is mostly **UI organization**, a first-class
**workspace** entity, and **git review**.

Scope: `frontend/` (React web, desktop webviews, Capacitor mobile) and `mahcode-server`.
The TUI is out of scope except where noted in §10.

---

## 1. Principles

1. **Workspace is the unit of work.** A workspace is a git worktree (or the project's
   primary checkout) on one host. Sessions belong to a workspace. Tabs, layout, review
   notes and git state are all per workspace. Switching workspace swaps the whole main
   area.
2. **Status rolls up.** Session status → workspace status → project count → host count.
   The sidebar answers "what needs me?" at a glance: *needs you* (orange), *working*
   (yellow spinner), *done & unread* (green check), *failed* (red), *idle* (faint).
3. **Hierarchy, not swarms.** Orchestration stays a coordinator session with child /
   attached worker sessions (AGENTS.md §3B). Workers may get their own worktree; there is
   no task DAG, no peer mail graph.
4. **Quiet transcript.** Finished turns collapse to their final answer; tool activity is a
   one-line verb + target; detail is one click away.
5. **The GUI is a thin client; the daemon owns everything.** Workspaces, sessions, notes,
   git *and* UI state (tabs, splits, collapsed groups, sidebar prefs) live on the daemon
   and sync live to every connected device (§4.7). Clients keep only transient state
   (hover, scroll, an in-flight drag) and a read cache for offline start.
6. **Mobile degrades, never forks.** The same components render single-pane on phones:
   the sidebar becomes the drawer, tabs become a list, splits are disabled.

---

## 2. Inventory: what exists vs. what is missing

| Area | mahcode today | Gap |
|---|---|---|
| Projects | `projects (id, path, name)` table, `/api/projects` | icon, sort order, base ref, setup script |
| Worktrees | `POST /api/sessions/{id}/git/worktree` creates `mahcode/wt-xxxx` under `<data>/worktrees/<project>/<short>`; `sessions.working_dir`; cleanup on delete (`routes_git.rs`, `routes_session_meta.rs`) | no `workspaces` table, no listing/discovery, no names, no primary/external distinction, no archive, no setup script |
| Sessions | status `Running/Idle/Faulted/Completed`, `parent_session_id` (subagents), `owner_session_id` (attached), `selected_model`, `last_engine`, pinned/archived | `workspace_id`; derived *attention* (pending question/permission); *unread* server-side |
| Hosts | client-only `ServerConfig` list (`store/servers.ts`), one active server, `ServerTabs` | concurrent connections; host header in the sidebar; host info endpoint |
| Sidebar | Pinned → per-project groups → Archived (`session/sidebarModel.ts`); row = engine icon, title, time *or* spinner | workspace level; model chip; age *and* status; status rollup; group/sort/filter prefs |
| Main area | one `SessionView` (`Workspace.tsx`) | tabs, tab groups, split panes, per-workspace layout |
| WebSocket | one `subscribe{session_id}` per socket (`api/ws.ts:111`) | multi-session subscription per socket |
| Transcript | `QuietToolGroup` accordion, `ActivityLine`, per-message duration footer, `SubagentRow`, `AttachedSessionRow`, `DiffToolCard` | turn folding behind "Worked for Xs", verb-phase tool lines, run sentences, worker/coordinator cards |
| Composer | `ModelPicker`, `ReasoningPicker`, `BranchPicker`, images, `@` skills/agents, `/` commands, steer/queue | permission-mode picker, `@` files, queued-message cards, responsive overflow, mic |
| Permissions | per-request `PermissionPrompt` (`AllowOnce/AllowDirectory/Deny`); Claude Code runs `--dangerously-skip-permissions`, Codex `--dangerously-bypass-approvals-and-sandbox` (`external_turn.rs`) | session-level mode: ask / accept-edits / full-access |
| Git review | diffs reconstructed from tool calls; "Modified files" in Overview | git status/diff from the repo, stage/commit/push, PR, checks, review notes → agent |
| Orchestration | MCP `create_session` (attached), `send_message`, `wait_for_session`; `subagent` tool with steer/interrupt | worker in its own worktree; lineage; "Task from coordinator" header |
| Palette / shortcuts | `/` commands, Cmd+1–9 server tabs | ⌘K search-everything, ⌘N new workspace, tab/pane shortcuts |
| Status bar | quota inside Overview/Settings | bottom status bar with quota meters + host status |
| Design | Tailwind 3.4, RGB-triplet CSS vars, Inter / JetBrains Mono, violet accent | neutral greyscale palette, Geist, status colors, chat tokens (§9) |

Explicitly **out of scope** (reference app has them, we don't want them now): bots,
Slack/Linear/Jira connectors, per-workspace cloud VMs, SSH-deployed daemons, ~45 agent
CLI integrations, embedded browser/emulator tabs, project groups/folders, workspace
kanban board, multi-window, plugins, pets.

---

## 3. Domain model

### 3.1 Host

A host is a mahcode daemon. It stays client-configured (`ServerConfig`, direct or relay).
New: the daemon describes itself.

```
GET /api/host  →  { id, hostname, platform: "linux"|"macos"|"windows", version, is_local_request }
```

- `id` = stable daemon id (generated once, stored in `app_preferences`).
- Label rule: if the client connected over loopback → "Local <Platform>" (e.g. "Local
  Linux"); otherwise the user's server name, with `hostname` as the muted detail.

### 3.2 Project (extend `projects`)

New columns (migration in `db_migrations.rs`):

| column | type | meaning |
|---|---|---|
| `icon` | TEXT JSON null | `{"type":"lucide","name":"Globe"}` \| `{"type":"emoji","value":"🐋"}` \| `{"type":"letters","value":"MC"}`; default Folder |
| `sort_order` | INTEGER null | manual order |
| `base_ref` | TEXT null | default base for new workspaces, e.g. `origin/main`; null = detect `origin/HEAD` |
| `setup_script` | TEXT null | shell run in every new workspace (overrides `.mahcode/workspace.toml`) |
| `hidden_at` | TEXT null | hide from sidebar without deleting |

### 3.3 Workspace (new table)

```sql
CREATE TABLE workspaces (
  id                 TEXT PRIMARY KEY,           -- uuid
  project_id         TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
  path               TEXT NOT NULL UNIQUE,        -- absolute checkout path
  kind               TEXT NOT NULL,               -- 'primary' | 'managed' | 'external'
  name               TEXT NOT NULL,               -- short slug, unique per project (e.g. "eu-promo-checkout")
  display_name       TEXT,                        -- user title; null → name
  branch             TEXT,                        -- last observed branch (null = detached)
  base_ref           TEXT,                        -- base it was created from
  parent_workspace_id TEXT REFERENCES workspaces(id) ON DELETE SET NULL, -- lineage (worker workspaces)
  created_by_session_id TEXT REFERENCES sessions(id) ON DELETE SET NULL,
  note               TEXT NOT NULL DEFAULT '',    -- one-line card note (sticky-note icon when non-empty)
  setup_state        TEXT NOT NULL DEFAULT 'none',-- 'none'|'running'|'ok'|'failed'
  pinned_at          TEXT, archived_at TEXT,
  sort_order         INTEGER,
  last_activity_at   TEXT NOT NULL,
  created_at         TEXT NOT NULL
);
ALTER TABLE sessions ADD COLUMN workspace_id TEXT REFERENCES workspaces(id) ON DELETE SET NULL;
```

- **primary**: the project's own checkout (`projects.path`). Created lazily on first
  read; never deleted by mahcode; shown with a `primary` badge.
- **managed**: created by mahcode under `<data>/worktrees/<project_id>/<name>`. Deletable.
- **external**: found by `git worktree list --porcelain` but not created by us. Shown only
  when the project setting "Show external worktrees" is on; never auto-deleted.
- **Backfill**: for every session, `working_dir` null → project's primary workspace;
  `working_dir` under the managed root → upsert a managed workspace for that path.
  `sessions.working_dir` stays as the resolved cwd (keeps `resolve_session_workspace()`
  unchanged); `workspace_id` becomes the grouping key.
- **Non-git projects**: a single primary workspace, no git features.
- **Naming**: `<adjective>-<noun>` from a small built-in word list, de-duplicated per
  project; branch = `mahcode/<name>` unless the user supplies one. A workspace may be
  renamed (display_name) without touching the branch.

### 3.4 Session additions

- `workspace_id` (above).
- Derived, not stored: `attention: null | "permission" | "question"` — true while a
  `QuestionRequested` / permission request is pending. Exposed on `SessionRecord` and via
  a new `SessionAttentionChanged` event.
- `last_read_at` (TEXT, per session, server-side) + derived `unread = status_changed_at >
  last_read_at && status in (Idle, Completed, Faulted)`. `POST /api/sessions/{id}/read`.
  Server-side so the phone and desktop agree.

### 3.5 Status vocabulary (UI)

```
SessionUiState = 'needs-you' | 'working' | 'failed' | 'done-unread' | 'done' | 'idle'
```

| Server facts | UI state | Mark |
|---|---|---|
| `attention != null` | needs-you | orange `CircleHelp` |
| `status = Running` | working | yellow ring spinner |
| `status = Faulted` | failed | red dot |
| `unread` | done-unread | green `CircleCheck` |
| `status in (Idle, Completed)` and has turns | done | muted `Check` |
| no turns yet | idle | hollow ring |

**Workspace rollup** = highest-priority state among its sessions (including attached
worker sessions), priority: needs-you > failed > working > done-unread > done > idle.
Implemented once in `frontend/src/workspace/status.ts` and unit-tested.

---

## 4. Server work (`mahcode-server`)

### 4.1 Workspace API

```
GET    /api/projects/{id}/workspaces?include_external=bool   → WorkspaceRecord[] (rolled-up counts)
POST   /api/projects/{id}/workspaces    { name?, branch?, base_ref?, existing_branch?: bool,
                                          note?, parent_workspace_id?, start_session?: {model?, prompt?} }
                                        → { workspace, session? }      (202 + events while setup runs)
GET    /api/workspaces/{id}
PATCH  /api/workspaces/{id}             { display_name?, note?, pinned?, archived?, sort_order? }
DELETE /api/workspaces/{id}?force=bool  → removes worktree + branch (managed only)
POST   /api/workspaces/{id}/sessions    { model?, prompt? }   (new session in this workspace)
```

`WorkspaceRecord` = table row + `{ git: {branch, ahead, behind, dirty_files}, session_ids,
state: SessionUiState }`.

Creation pipeline (`workspace_create.rs`, runs as a background job, emits events):

1. Resolve base: request `base_ref` → project `base_ref` → `origin/HEAD` → current branch.
   `git fetch origin <branch>` best-effort (5 s budget, skip offline).
2. `git worktree add --no-track -b <branch> <path> <base>^{commit}` (or
   `git worktree add <path> <branch>` for `existing_branch`). On failure roll back a
   half-created branch.
3. Copy `.env`, `local.env` (existing behavior) plus paths listed in
   `.mahcode/workspace.toml` → `[worktree] copy = [...]`; symlink `[worktree] link = [...]`
   (must be gitignored; reject otherwise).
4. Run setup: `project.setup_script` or `.mahcode/workspace.toml` → `[scripts] setup`,
   in a project terminal named "Setup" (reuse `project_terminals` PTY), env
   `MAHCODE_WORKSPACE_ID`, `MAHCODE_WORKSPACE_PATH`, `MAHCODE_PROJECT_PATH`. Repo-shipped
   scripts require one-time trust per content hash (stored in `app_preferences`).
5. If `start_session`: create the session with `workspace_id`; when setup is running,
   queue the first prompt until `setup_state` leaves `running` (fail → session gets a
   notice, prompt stays as a draft).

Events: `WorkspaceCreated`, `WorkspaceUpdated` (incl. setup_state, git summary),
`WorkspaceDeleted`. Broadcast to all clients like session-list events.

Deletion: refuse when sessions in it are Running; run `[scripts] archive` if present;
`git worktree remove [--force]`; `git branch -D` only if the branch is merged into base or
`force`; delete sessions? **No** — sessions are detached (`workspace_id` → primary,
`working_dir` kept for history) unless the request passes `delete_sessions=true`.

Discovery: `git worktree list --porcelain` on project list/load (cached 10 s) reconciles
external worktrees and refreshes `branch`.

The existing `POST /api/sessions/{id}/git/worktree` becomes a thin wrapper over workspace
creation (keeps the composer `BranchPicker` working).

### 4.2 Git & review API (per workspace)

```
GET  /api/workspaces/{id}/git/status            porcelain v2 → files[{path, x, y, renamed_from?}], branch, ahead, behind
GET  /api/workspaces/{id}/git/diff?path=&scope=unstaged|staged|branch   → {diff, truncated} (branch = merge-base(base_ref)..worktree; capped at 512 KiB)
POST /api/workspaces/{id}/git/stage     {paths[]}     /unstage {paths[]}   /discard {paths[]} (confirm in UI)
POST /api/workspaces/{id}/git/commit    {message, amend?: bool}   → {commit, status}
POST /api/workspaces/{id}/git/commit-message   → {message}   (drafts from staged diff, ≤200 KB, cheap model)
POST /api/workspaces/{id}/git/push      {set_upstream: bool}
GET  /api/workspaces/{id}/git/pr                → {number, url, state, checks_summary} | null   (gh pr view --json)
POST /api/workspaces/{id}/git/pr        {title?, body?, base?, draft?}   (title/body drafted if empty; gh pr create)
GET  /api/workspaces/{id}/git/checks            → [{name, state, conclusion, url}]  (gh pr checks --json)
POST /api/workspaces/{id}/git/checks/fix {session_id?} → sends a prompt with the failing checks' log tails (last 150 lines, ≤5 checks)
```

- All git runs go through one helper (`git_runner.rs`) with a timeout, `-C <path>`,
  `GIT_TERMINAL_PROMPT=0`, and output caps (`git/diff` caps `diff` at 512 KiB and sets
  `truncated: true` when cut).
- Path validation: every `path` / `paths[]` argument must be repo-relative (no `..`
  segments, no leading `/` / absolute paths).
- Error responses use `{"error": "<code>"}`: `404` (`workspace_not_found` /
  `note_not_found`), `409` (`nothing_staged` on commit), `412` (`gh_missing` when `gh`
  is missing on the host; `gh_unauthenticated` when `gh` is not logged in), `422` (`invalid_path` /
  `invalid_branch` / `invalid_message`), `500` (`git_failed`; `message` carries the stderr tail).
- Drafting uses the handoff/summary model already configured (`/api/handoff/model`), not
  the session's model.

**Review notes** (new table `review_notes`):

```sql
CREATE TABLE review_notes (id TEXT PRIMARY KEY, workspace_id TEXT NOT NULL REFERENCES workspaces(id) ON DELETE CASCADE,
  path TEXT NOT NULL, start_line INTEGER, line INTEGER NOT NULL, scope TEXT NOT NULL, body TEXT NOT NULL,
  sent_at TEXT, created_at TEXT NOT NULL);
```

```
GET/POST /api/workspaces/{id}/notes   PATCH/DELETE /api/notes/{id}
POST /api/workspaces/{id}/notes/send  {session_id | new_session: {model?}, note_ids?}
```

Send formats unsent notes as one user message:

```
Review notes on the current changes:

File: src/checkout/tax.ts
Lines: 40-44
Note: "VAT must be applied after the promo discount."

File: ...
```

and stamps `sent_at`. Editing a note clears `sent_at`.

### 4.3 Permission modes

Session-level mode, stored in `sessions.permission_mode` (nullable `TEXT`, no SQL default).
`NULL` means inherit the app setting `default_permission_mode` (default **`full-access`**
— decided 2026-12-20; matches today's behavior), resolved when read.

| Mode | Label | Native loop | Claude Code engine | Codex engine |
|---|---|---|---|---|
| `ask` | Ask for approval | prompt for every write/shell (`PermissionCoordinator`) | `--permission-mode default` + `--permission-prompt-tool mcp__mahcode__permission_prompt` + per-launch `--mcp-config` | **not offered** — `codex exec` rejects approval requests non-interactively (spike P5-U1) |
| `accept-edits` | Accept edits | writes inside workspace auto-allowed; shell + outside paths prompt | `--permission-mode acceptEdits` + same prompt tool + `--mcp-config` | `--sandbox workspace-write` (no prompts; writes outside the workspace are blocked by the sandbox) |
| `full-access` | Full access | today's behavior | `--dangerously-skip-permissions` (today) | `--dangerously-bypass-approvals-and-sandbox` (today) |

- `PATCH /api/sessions/{id}` accepts `permission_mode` (`null` resets to inherit); takes
  effect at the next turn (external engines restart their process; that is already how model
  switches work).
- The picker only offers modes the session's engine supports (`GET /api/sessions/{id}`
  returns `permission_mode`, `effective_permission_mode`, and `permission_modes: [...]`).
- **Spike P5-U1 findings (2026-12-20, Claude Code 2.1.326, codex-cli 0.179.0):**
  - Claude Code `-p --input-format stream-json --output-format stream-json` **accepts**
    `--permission-mode acceptEdits|default` with `--permission-prompt-tool <mcp tool>` and
    calls that tool when a permission is needed. The tool gets the intercepted tool name and
    input; it returns `{"behavior":"allow","updatedInput":<input>}` or
    `{"behavior":"deny","message":"…"}`. Without a prompt tool, a needed permission is
    denied immediately (`system/permission_denied` event, `permission_denials` in `result`);
    nothing hangs.
  - mahcode does **not** pass `--mcp-config` to Claude Code today, so the prompt tool is only
    reachable when the user configured the mahcode MCP themselves. P5-U2 must inject a
    per-launch `--mcp-config` pointing at the daemon's `/api/mcp` with the calling
    `session_id`, and add the `permission_prompt` MCP tool that awaits
    `PermissionCoordinator::request_permission` (which already reaches the UI as
    `PermissionRequested`).
  - `codex exec` has no `--ask-for-approval`; with `-a on-request` it warns that exec
    "immediately rejects approval requests". Codex sessions therefore list only
    `accept-edits` and `full-access` in `permission_modes`.
  - Native loop today: in-workspace file reads/writes are already auto-allowed (except
    protected paths like `.env`); outside paths go through `PermissionCoordinator`;
    **`shell` never asks**. P5-U2 passes the mode into the tool context so `shell` (and, in
    `ask`, in-workspace writes) prompt; `full-access` keeps today's behavior.
  - Risks for P5-U2: the MCP HTTP call stays open while the human decides (check the CLI's
    MCP tool timeout; fall back to deny with a clear message on timeout); `PermissionPrompt`
    needs a non-path shape for `Bash`-like tools (command text instead of a target path).

### 4.4 WebSocket: multi-session subscription

Split panes need several live sessions per socket.

- New client command `watch {session_ids: string[]}` replaces the watched set (max 8).
  `subscribe{session_id}` stays as an alias for `watch{[id]}`.
- Server keeps `HashSet<SessionId>` per connection; events whose session (or whose
  parent/owner chain) is in the set are forwarded, each already carrying `session_id`.
- Session-list, workspace and attention events keep going to every client.
- Frontend `MahcodeSocket` keeps a ref-counted watch set; each pane `watch`es on mount and
  `unwatch`es on unmount (debounced 50 ms into one `watch` command).

### 4.5 Moving a session between workspaces

`PATCH /api/sessions/{id} {workspace_id}` — allowed only when the session is not Running.
Sets `workspace_id` and `working_dir` to the target workspace path. External engines key
their conversations by cwd, so the next turn goes through the existing engine migration
(`engine_migration.rs`, strategy `summarize`) to start a fresh engine conversation in the
new cwd; the native loop just continues. UI: drag a session row onto another workspace
card, or context menu "Move to workspace…". Emits `SessionMetadataChanged`.

### 4.6 Files for `@` mentions

```
GET /api/workspaces/{id}/files?q=tax&limit=50   → [{path, kind: "file"|"dir"}]
```

Fuzzy match over an ignore-aware walk (reuse `mahcode-tools` glob/grep walker; cache the
list per workspace for 30 s; cap 200k entries). `limit` defaults to 50 and is capped at
max 200.

### 4.7 UI state sync (thin client)

All durable UI state is server-side, versioned, and pushed live:

```
GET  /api/ui-state                         → { revision, prefs: SidebarPrefs & PanelPrefs, active_workspace_id }
PUT  /api/ui-state        {base_revision, patch}
GET  /api/workspaces/{id}/layout           → { revision, layout: WorkspaceLayout }
PUT  /api/workspaces/{id}/layout  {base_revision, layout}
```

- Storage: `ui_state` row in `app_preferences` and a `workspace_layouts (workspace_id PK,
  revision, layout_json, updated_at)` table.
- Every write emits `UiStateChanged` / `WorkspaceLayoutChanged {workspace_id, revision}`
  to all clients; others refetch (or apply the payload if under 32 KB).
- Conflicts: last-writer-wins on the whole document with `base_revision` check; on 409 the
  client rebases its pending op on the fresh document and retries once. Layout ops are
  small and idempotent (open tab, close tab, split, set ratio), so rebasing is cheap.
- Writes are debounced 300 ms client-side (ratio drags send only on drag end).
- Per-device exceptions (not synced): window size, sidebar width on phones, the mobile
  single-pane view of the layout — the phone renders the *same* layout but shows the
  focused group's active tab only.
- "Active workspace" is synced too, so picking up the phone lands where the desktop is.

### 4.8 Orchestration in worktrees

No new protocol; extend what exists.

- MCP `create_session` gains `workspace: "current" | "new" | {"id": "..."}` (default
  `current`). `new` creates a managed workspace whose `parent_workspace_id` is the
  caller's workspace and whose `created_by_session_id` is the caller, then starts the
  session in it. Name derives from the session title (`--name` optional).
- The same option on the `subagent` tool for background subagents (foreground subagents
  stay in the parent's cwd).
- The first message of a session created by another session is stored with
  `origin_session_id` (new nullable column on `messages`). The UI renders it as the
  "Task from <coordinator title>" card (§6.4) instead of a user bubble.
- `send_message` from a session also stamps `origin_session_id` → rendered as "Message
  from <title>".
- Result flow is unchanged: `wait_for_session` / background completion → parent inbox.
- When a worker workspace's session completes, the coordinator's workspace card shows the
  child workspace nested (lineage, one level).

---

## 5. App shell & navigation

### 5.1 Layout (desktop ≥ 900 px)

```
┌───────────────┬──────────────────────────────────────────────┬──────────────┐
│ Sidebar 280px │ Tab groups (split tree) for active workspace  │ Right panel  │
│ (resizable    │  ┌ tab strip ─────────────┐┌ tab strip ──────┐ │ (toggle ⌘L)  │
│  220–420)     │  │ chat pane               ││ chat pane        │ │ Changes /    │
│               │  │                         │├ tab strip ──────┤ │ Checks /     │
│               │  │                         ││ chat pane        │ │ Notes        │
├───────────────┴──┴─────────────────────────┴┴──────────────────┴─┴──────────────┤
│ Status bar 24px: host status · quota meters · background processes · setup jobs │
└──────────────────────────────────────────────────────────────────────────────────┘
```

- Header row 36 px: sidebar toggle (⌘B), back/forward workspace history (⌘⌥←/→), the
  active tab strip(s) sit in the header row on desktop shells that hide the native title.
- New components under `frontend/src/components/shell/`: `AppShell.tsx`,
  `HeaderBar.tsx`, `StatusBar.tsx`, `RightPanel.tsx`. `Workspace.tsx` shrinks to wiring.
- Mobile (< 900 px): drawer sidebar (existing), one pane, the tab strip becomes a
  horizontally scrolling chip row, right panel becomes a sheet.

### 5.2 Sidebar

Top block (fixed): **Search** pill (opens ⌘K palette, shows `⌘K` hint) · **Automations**
row (existing view). A **Tasks** row (GitHub issues → workspace) is deferred to P9.

Section header: "Projects" + hover actions: options menu (`SlidersHorizontal`), add project
(`FolderPlus`), new workspace (`Plus`, ⌘N).

Tree (virtualized when > 200 rows):

```
▾ [Server] Local Linux  ·3                 ← host header (only when ≥2 hosts connected)
  ▾ [icon] mahcode                          ← project header: icon, name, count, hover "+" and "⋯"
      ◐ eu-promo-checkout          [primary]   ← workspace card, line 1: status, title, badges, note icon
        fix/eu-promo-checkout                  ← line 2: branch (mono, muted), +N/−M when dirty
        ✳ Fix ACME-412: EU p…   opus-5.5  now  ← session rows (agent icon w/ status badge, title, model chip, age)
        ◎ tax-rules             gpt-6     now  ← attached worker sessions nest here, indented
      ● Fix CI checks detail link
        fix/checks-detail-link
        ✓ Fix checks detail link  opus-5.5  6h
```

Workspace card (`components/sidebar/WorkspaceCard.tsx`):
- Rounded card (radius 10 px) only when selected/hovered; flat rows otherwise.
- Line 1: rollup status mark (§3.5), title (double-click → inline rename), `primary`
  badge, `StickyNote` when `note` non-empty, PR badge `#123` with checks color when a PR
  exists.
- Line 2: branch (mono 12 px), ahead/behind, dirty count.
- Session rows below (max 3, "+N more" expands): status-badged agent icon (14 px with a
  7 px badge), truncated title, mono model chip (toggle "Show models"), short age
  (`now`, `49m`, `3h`, `2d`). Clicking a session row activates the workspace and focuses
  (or opens) that session's tab.
- Context menu: Open, New session here, Rename, Edit note…, Pin/Unpin, Mark read/unread,
  Copy path, Copy branch, Open in editor (`$EDITOR` via daemon), Archive, Delete…
- Keyboard: ↑/↓ moves selection, Enter activates, ⌘⇧↑/↓ previous/next workspace,
  ⌘1–9 workspace by index (server tabs move to ⌘⌥1–9), Delete → two-press confirm.

Options menu (`store/sidebarPrefs.ts`, synced via `/api/ui-state`, §4.7):
- Group by: **Project** (default) · Status · None
- Sort: **Smart** (needs-you, then working, then done-unread, then recent) · Recent · Name · Manual
- Show: archived, external worktrees, primary workspace when it has no sessions, model chips
- Host filter (when ≥2 hosts)

Footer: settings (`Settings`), help menu (docs, shortcuts, version), "reveal current
workspace" button.

Existing sidebar features carry over: pin, archive, bulk select/delete, rename, copy
resume command, filters all/active/unread.

### 5.3 Tabs & split panes

Client model (`frontend/src/layout/model.ts`, pure, unit-tested):

```ts
type TabKind = 'session' | 'terminal' | 'diff' | 'file'
type Tab = { id: string; kind: TabKind; ref: string /* session id, terminal id, path */;
             title?: string; pinned?: boolean; createdAt: number }
type TabGroup = { id: string; tabIds: string[]; activeTabId: string | null; mru: string[] }
type LayoutNode = { type: 'leaf'; groupId: string }
                | { type: 'split'; dir: 'row' | 'column'; ratio: number; a: LayoutNode; b: LayoutNode }
type WorkspaceLayout = { tabs: Record<string, Tab>; groups: Record<string, TabGroup>;
                         root: LayoutNode; activeGroupId: string }
// persisted on the daemon: /api/workspaces/{id}/layout (§4.7), live-synced to all devices
```

- Opening a workspace with no saved layout → one group with its most recent session.
- Tab strip (`components/tabs/TabStrip.tsx`): status-badged agent icon, title, close ×
  (middle-click closes), "+" menu: New session (model submenu), New terminal, Open
  changes. Drag to reorder; drag to a pane edge to split (drop overlay shows the half);
  context menu: Rename, Close others, Split right/down, Move to new group.
- Tab title = session title, falling back to the first prompt.
- Closing a session tab never deletes the session.
- Split ratio drag handle 4 px, min pane 320 px; ⌘\ split right, ⌘⇧\ split down,
  ⌘] / ⌘[ next/previous group, ⌘⇧Enter maximize group, ⌘W close tab, ⌘⇧T reopen.
- Each `session` tab renders a `SessionPane` = today's `SessionView` refactored to take a
  `sessionId` prop and its own socket watch (§4.4). Only the focused pane auto-scrolls on
  user send; all panes stream.
- Terminal tabs reuse the existing xterm `TerminalTabs` content (moved out of the overlay).
- Diff tabs open a file diff from the right panel in the main area for wide review.

### 5.4 ⌘K palette

`components/palette/CommandPalette.tsx` (no new dependency; small fuzzy matcher):
sections **Workspaces** (recent first), **Sessions**, **Projects**, **Actions** (new
workspace, new session, toggle panels, settings, switch host). `>` prefix = actions only.
Enter activates; ⌘Enter opens in a split.

### 5.5 New workspace dialog (⌘N)

`components/workspace/NewWorkspaceDialog.tsx`:
- Project (combobox, defaults to current) · Host (when ≥2)
- Name (optional, generated placeholder) · Branch: New (default `mahcode/<name>`) or
  Existing (branch combobox) · Base (defaults to project base)
- First session: model picker + optional prompt textarea ("Start with a task…")
- More options: note, nest under current workspace, skip setup script
- Create → the dialog closes immediately; a pending card appears in the sidebar showing
  setup progress (`fetching → creating → setup`), failure keeps the card with Retry/Delete.

### 5.6 Status bar

`StatusBar.tsx`, 24 px, muted 11 px text, right-click to choose items:
host connection dot + name, quota meters per provider (reuse quota endpoints; tiny bar +
percent, warn ≥80%), running background processes count (`ProcessChip`), workspace setup
jobs, relay state.

---

## 6. Chat pane

### 6.1 Turn folding

- A **turn** = one user message through the end of the agent's response (`TurnCompleted`).
- While running: header line `Working for 16s` (tabular-nums, faint), tool lines stream
  below it, and the live tail line (`ActivityLine` restyled) shows a spinner + label with
  priority: Stopping → Retrying (provider retry) → current tool ("Editing tax.ts") →
  Thinking → Working…
- When finished: everything except the final assistant text folds behind
  `Worked for 4s ›`; clicking toggles (chevron rotates 90°). Interrupted → "Interrupted
  after 12s", failed → "Failed after 3s" (red tint).
- Duration format: `4s`, `1m 12s`, `1h 3m 5s`.
- Fold state is per turn, client-side; the latest turn auto-expands while running.
- Implement as a pure projection `frontend/src/session/turns.ts` (items → turns) with
  tests; `Transcript.tsx` renders turns.

### 6.2 Tool lines

Replace `QuietToolRow` visuals (keep the registry):

```
[icon 14] Read  src/checkout/tax.ts                     ›
[spin 14] Editing  src/checkout/tax.ts
```

- Verb is phase-aware (running → completed → failed): Reading/Read/Couldn't read,
  Editing/Edited, Writing/Wrote, Running/Ran, Searching/Searched, Listing/Listed,
  Fetching/Fetched, Updating the plan/Updated the plan. Unknown tool → tool name.
- Icon map: read `Eye`, search `Search`, list `Folder`, shell `SquareTerminal`, edit/write
  `Pencil`, web `Globe`, mcp `Plug`, subagent `Bot`, todo `ListChecks`, other `Wrench`.
- Verb in faint color, target in normal color (mono for paths/commands), chevron only when
  there's detail; detail = code block (12 px mono, code surface) with output/diff.
- Consecutive quiet tools group under a **run sentence**: "Read 2 files, edited 1 file"
  (live: "Reading 1 file…" pulsing). Replaces the `QuietToolGroup` header.
- `DiffToolCard` stays, restyled to the chat code tokens, collapsed by default inside a
  folded turn.

### 6.3 Messages

- User bubble: right-aligned, `max-w-[80%] rounded-xl border px-3.5 py-2.5`, user surface
  token; hover strip below: copy, edit-and-resend (existing), time.
- Assistant prose: 13 px / 1.5, content max width 46 rem centered in the pane.
- Thinking stays collapsible ("Thought for 6s ›").
- Notices (compaction, migration, errors) render as centered faint rows.

### 6.4 Agent-to-agent cards

Restyle `AttachedSessionRow` / `SubagentRow` into one timeline-row primitive
(`components/session/timeline/TimelineRow.tsx`): 28 px row, rounded-md, hover bg, left
16 px icon slot, right 20 px chevron/arrow slot.

- In the coordinator: `[agent icon + status badge] Started worker  tax-rules ↗   3:02 PM ⌄`
  — ↗ opens the worker in a new split (or focuses it), ⌄ expands the latest worker message
  inline.
- In the worker (first message with `origin_session_id`): `[icon] Task from coordinator
  Fix ACME-412 ↗   3:02 PM ⌄` — ⌄ shows the full task text.
- "Message from <title>" / "Update from <title>" for later `send_message` traffic.

### 6.5 Composer

Card: `rounded-xl border shadow-xs p-1.5`, composer surface token, max width 46 rem,
editor min 48 px, grows to 12 lines then scrolls. Placeholder
**"Ask anything, @ to mention files, / for commands"**.

Toolbar (measures itself; low-priority controls move into a `…` overflow on narrow panes):
- Left: `+` attach (images today; files later) · **permission picker** (`ShieldAlert`
  "Full access" in warning amber, `FilePenLine` "Accept edits", `Hand` "Ask for
  approval"; menu shows descriptions) · `BranchPicker` (existing, moves into overflow
  when narrow).
- Right: **model picker** (label + `ChevronDown`, existing `ModelPicker` behind it) ·
  reasoning picker · context-usage ring (from telemetry) · mic (§6.6) · round 32 px
  primary button: `ArrowUp` send / `Square` stop when running with an empty draft /
  hold ⌘: `CornerDownRight` steer.
- `@` popover: files & folders (§4.6), plus existing skills/agents; inserts `@path`
  (quoted when it has spaces). `/` popover: existing commands.
- **Queued messages**: while running, Enter queues; queued messages render as cards above
  the composer (`ListEnd` icon) with Steer now / Edit / Remove; ⌘Enter steers directly.
  Backed by the existing `send_messages`/`steer` commands.

### 6.6 Dictation (deferred, P9)

Mic button records via `MediaRecorder` (works in Chrome/Safari/Android; WebKitGTK support
must be verified) and posts audio to a daemon endpoint that transcribes with a configured
speech provider. Hidden until configured. Not part of the first milestone.

---

## 7. Right panel: Changes, Checks, Notes

`components/review/` — toggled with ⌘L, per active workspace, three tabs:

1. **Changes** — branch header (branch → base, ahead/behind, Push / Create PR buttons),
   file list grouped Staged / Unstaged (status letter colored added/modified/deleted),
   per-file stage/unstage/discard, click → inline diff below (or ⌘click → diff tab).
   Commit box at the bottom: textarea + `Sparkles` "Draft message" + Commit (⌘Enter).
2. **Checks** — PR summary (number, state, link), check list with status icons, failing
   ones expandable to the log tail, **Fix with agent** (sends to the workspace's focused
   session or a new one).
3. **Notes** — review notes list; "Send N notes to…" (focused session / new session).

Diff viewer: reuse `DiffView.tsx`/`diffRows.ts` (already renders unified diffs) fed from
`/git/diff`; gutter `+` on hover opens the note popover ("Add note for the agent",
range by shift-click). Notes show as inline markers.

---

## 8. Keyboard map (desktop)

| Action | Keys |
|---|---|
| Search everything | ⌘K |
| New workspace | ⌘N |
| New session in workspace | ⌘T |
| Close tab / reopen | ⌘W / ⌘⇧T |
| Next / prev tab | ⌃Tab / ⌃⇧Tab |
| Split right / down | ⌘\ / ⌘⇧\ |
| Next / prev pane | ⌘] / ⌘[ |
| Maximize pane | ⌘⇧Enter |
| Toggle sidebar / right panel | ⌘B / ⌘L |
| Next / prev workspace | ⌘⇧↓ / ⌘⇧↑ |
| Workspace 1–9 | ⌘1–9 |
| Server 1–9 | ⌘⌥1–9 |
| Back / forward workspace | ⌘⌥← / ⌘⌥→ |

⌘ = Ctrl on Linux/Windows. Central registry `frontend/src/lib/keymap.ts`; no handler
fires while an IME composition is active or a modal owns focus.

---

## 9. Design tokens

Move to a neutral greyscale palette; status colors carry all the color. Values below are
the target for `frontend/src/index.css` (kept as RGB triplets to stay compatible with the
current Tailwind setup).

| Token | Light | Dark | Use |
|---|---|---|---|
| `--bg` | #ffffff | #0a0a0a | app background |
| `--shell` | #f5f5f5 | #2a2a2a | sidebar + shell frame |
| `--shell-accent` | #eaeaea | #353535 | selected card / hover in sidebar |
| `--surface` | #ffffff | #171717 | panes, popovers |
| `--raised` | #f5f5f5 | #262626 | inputs, chips |
| `--border` | #e5e5e5 | rgba(255,255,255,.07) | hairlines |
| `--input-border` | #e5e5e5 | rgba(255,255,255,.15) | composer, fields |
| `--fg` | #0a0a0a | #f0f0f0 | text |
| `--muted` | #696969 | #acacac | secondary text |
| `--faint` | #a1a1a1 | #737373 | timestamps, verbs |
| `--accent` | #171717 | #e5e5e5 | primary buttons (inverted) |
| `--working` | #eab308 | #eab308 | spinner ring (text ink: amber-700 / yellow-400) |
| `--attention` | #ea580c | #f97316 | needs-you |
| `--success` | #147638 | #86efac | done dot / check |
| `--danger` | #e40014 | #ff6568 | failed |
| `--warn` | #ca8a04 | #eab308 | Full access label |
| `--unread` | #3b82f6 | #60a5fa | unread dot |
| `--git-added/modified/deleted` | #587c0c / #895503 / #ad0707 | #81b88b / #e2c08d / #c74e39 | file status |

Chat tokens (derived with `color-mix` from `--fg` into the pane background):
`--chat-canvas` 0% / 5%, `--chat-fg` 88%, `--chat-fg-strong` 98%,
`--chat-user-surface` 4% / 7%, `--chat-user-border` 7% / 6%, `--chat-composer-surface`
0% / 4%, `--chat-composer-border` 11% / 9%, `--chat-code-surface` 2% / 3.5%.

Type: **Geist** (UI, self-hosted woff2 in `frontend/src/assets/fonts/`, variable
100–900), mono stack `"Geist Mono", "JetBrains Mono", ui-monospace, Menlo, monospace`.
Sizes: 14 body, 13 chat/rows, 12 paths/meta/code, 11 captions, 10 badges. Letter-spacing
0.01em UI, 0 in chat. Radius base 10 px (sm 6, md 8, lg 10, xl 14). Shadows: hairline,
`shadow-xs`, floating `0 10px 24px rgb(0 0 0 / .18)`. Spinners: CSS ring
(`border-current/25 border-t-current`), 1 rotation/s stepped (`steps(12)`). Icons:
lucide only (already used).

Existing light/dark switching (`data-theme`, system) stays; the violet accent is retired
(kept as an opt-in "Accent color" setting later if wanted).

---

## 10. TUI (later, not in this milestone)

The TUI keeps its layout. After P2 ships, its session sidebar (`app_sessions_sidebar.rs`)
adopts the same Project → Workspace → Session grouping and status marks from
`GET /api/projects/{id}/workspaces`. No tabs/splits in the TUI.

---

## 11. Delivery plan

Every unit follows AGENTS.md §4 (gates, STATE.md, commit, push, local install) and is
sized for one executor session (1–3 files + a sibling test file). Frontend units also run
`npm test` and `npm run build` in `frontend/`.

### P1 — Workspace foundation (server)
- **U1** `db_migrations.rs`, `db_workspaces.rs` (+tests): `workspaces` table, project
  columns, `sessions.workspace_id`, `last_read_at`, `permission_mode`; backfill.
- **U2** `git_runner.rs` (+tests): timed git helper, porcelain parsers (status v2,
  worktree list).
- **U3** `workspace_create.rs`, `workspace_remove.rs` (+tests): lifecycle §4.1 incl.
  copy/link, setup script, rollback; `.mahcode/workspace.toml` parser.
- **U4** `routes_workspaces.rs` (+tests): CRUD routes, events, discovery; rewire
  `/git/worktree` onto it.
- **U5** attention + unread: `SessionRecord.attention/unread`, `SessionAttentionChanged`,
  `POST /read`; `GET /api/host`.
- **U6** `ws.rs`: `watch{session_ids}` multi-subscription (+tests).
- **U7** `routes_ui_state.rs`, `db_layouts.rs` (+tests): §4.7 ui-state + layout documents,
  revisions, events.
- **U8** session move between workspaces (§4.5) (+tests).

### P2 — Shell, sidebar, tokens (frontend)
- **U1** tokens + Geist + status mark components (`AgentStatusMark`, spinner).
- **U2** `api/workspaces.ts`, `store/workspaces.ts`, `workspace/status.ts` (+tests).
- **U3** `sidebar/workspaceTreeModel.ts` (+tests): grouping/sort/filter from prefs.
- **U4** `WorkspaceCard.tsx`, `SessionMiniRow.tsx`, project header restyle.
- **U5** `AppShell.tsx`, `HeaderBar.tsx`, `StatusBar.tsx`; `Workspace.tsx` slimmed.
- **U6** `NewWorkspaceDialog.tsx` + pending card; workspace context menu.

### P3 — Tabs & split panes
- **U1** `layout/model.ts` + reducer (+tests): open/close/move/split/ratio/MRU; sync
  client for `/layout` with debounce, revision rebase, live apply of remote changes.
- **U2** `MahcodeSocket` ref-counted watch set (+tests).
- **U3** `SessionPane` extraction from `SessionView` (prop-driven, own watch).
- **U4** `TabStrip.tsx`, `TabGroupView.tsx`, `SplitView.tsx` with drag-to-split.
- **U5** `lib/keymap.ts` + shortcuts §8; mobile single-pane fallback.

### P4 — Chat restyle
- **U1** `session/turns.ts` projection (+tests) and turn header component.
- **U2** tool line verbs/icons + run sentences (`tools/toolLineLabel.ts` +tests).
- **U3** user bubble, prose width, timeline row primitive, worker/coordinator cards.

### P5 — Composer
- **U1** spike: Claude Code `--permission-prompt-tool` under our stdin protocol; Codex
  approval flags in exec mode. Write findings into this spec (§4.3).
- **U2** server permission modes (`permission_mode`, engine flag mapping, native
  `PermissionCoordinator` policy) (+tests).
- **U3** `PermissionModePicker.tsx`, composer card + responsive overflow toolbar.
- **U4** `/files` endpoint + `@` file popover.
- **U5** queued-message cards.

### P6 — Git review loop
- **U1** `routes_git_review.rs`: status/diff/stage/unstage/discard (+tests).
- **U2** commit, commit-message drafting, push.
- **U3** PR + checks via `gh` (+tests with a fake `gh` on PATH), checks → fix prompt.
- **U4** `review_notes` table + routes + send formatting (+tests).
- **U5** `RightPanel` Changes tab (file list, inline diff, commit box).
- **U6** Checks tab + Notes tab + diff gutter note popover.

### P7 — Orchestration in workspaces
- **U1** `create_session` / `subagent` `workspace` option, lineage fields (+tests).
- **U2** `messages.origin_session_id`; "Task from" / "Message from" rendering.
- **U3** nested worker workspaces in the sidebar; "open worker in split" from the card.

### P8 — Multi-host & palette
- **U1** concurrent host connections in the client (`store/hosts.ts`), host headers.
- **U2** ⌘K palette across hosts.
- **U3** status bar host/quota/relay items finalized; `ServerTabs` retired on desktop
  (kept on mobile).

### P9 — Later
Dictation, Tasks row (GitHub issues → new workspace via `gh`), TUI grouping (§10), external-worktree import UI, automatic workspace cleanup
policy (merged / inactive N days), project icons from favicon/GitHub avatar.

Milestone review (AGENTS.md §2) after P3 and after P6: tui/ui reviewer for layout,
clipping, keyboard; security reviewer for git endpoints (path traversal on `path=`,
command injection in branch names — all args passed as argv, never through a shell).

---

## 12. Decisions & open questions

Decided 2026-12-20:
- **Default permission mode:** `full-access` (§4.3).
- **Tasks row:** not important now → deferred to P9.
- **Session ↔ workspace move:** yes, for non-running sessions (§4.5, P1-U8).
- **Layout/UI sync:** full sync; the GUI is a thin client (§4.7, P1-U7).

Open:
1. **Permission "ask" for external engines** — depends on the P5-U1 spike.

---

## Appendix A — Reference source map

Reference app: `https://github.com/stablyai/orca` (MIT), studied at the 2026-12-20 `main`
snapshot (`git clone --depth 1`). Paths relative to its root; use them when implementing
the matching unit.

| Topic | Path |
|---|---|
| Style guide | `docs/STYLEGUIDE.md`, `docs/styleguide/native-chat.md` |
| Tokens / fonts / spinners | `src/renderer/src/assets/main.css` |
| Status marks | `src/renderer/src/components/agent/status/AgentStateDot.tsx`, `AgentWorkingSpinner.tsx` |
| Shell | `src/renderer/src/app-shell/AppWorkspaceShell.tsx`, `chrome/TitlebarLeftControls.tsx` |
| Sidebar | `src/renderer/src/components/sidebar/` (`chrome/SidebarNav.tsx`, `worktree-list/rows/HostSectionHeader.tsx`, `workspace-card/`) |
| Sidebar rows / sort | `src/shared/sidebar-list/row-types.ts`, `sorting/smart-sort.ts` |
| Status rollup | `src/shared/worktree/row-display/worktree-status-rollup.ts` |
| Tab groups / splits | `src/shared/workspace-layout/tab-groups/tab-types.ts`, `src/renderer/src/components/tab-group/`, `tab-bar/` |
| New workspace | `src/renderer/src/components/new-workspace/composer/` |
| Palette | `src/renderer/src/components/worktree-jump/WorktreeJumpPalette.tsx` |
| Status bar | `src/renderer/src/components/status-bar/StatusBarSurface.tsx` |
| Chat turn status | `src/shared/native-chat/transcript/turns/native-chat-turn-status.ts`, `folding/native-chat-turn-fold.ts` |
| Tool lines | `src/renderer/src/components/native-chat/tools/lines/NativeChatToolLine.tsx`, `src/shared/native-chat/tools/native-chat-tool-line-label.ts` |
| Agent message cards | `src/renderer/src/components/native-chat/messages/rows/NativeChatAgentMessageCard.tsx` |
| Composer | `src/renderer/src/components/native-chat/composer/` (`AGENTS.md` there explains stacking) |
| Permission modes | `src/shared/agent-session/options/permissions/structured-agent-session-permission-option.ts` |
| Worktree create/remove | `src/main/workspaces/creation/`, `src/main/git/worktrees/creation/worktree-add.ts`, `src/main/workspaces/removal/` |
| Workspace config file | `src/shared/workspace-setup/orca-yaml.ts`, `docs/site/content/docs/model/orca-yaml.mdx` |
| Diff notes | `src/shared/file-review/diff-comment-types.ts`, `diff-comments-format.ts`, `src/renderer/src/components/diff-comments/` |
| Git panel | `src/renderer/src/components/right-sidebar/source-control/`, `checks-panel/ChecksPanel.tsx` |
| Commit/PR drafting, fix-checks prompt | `src/shared/source-control/ai/generation/`, `src/shared/source-control/checks/pr-checks-fix-prompt.ts` |
| Orchestration guide (behavioral spec) | `src/cli/skills/guides/orchestration.md` |
