# Background Processes — Design (Phase 12)

Goal: nothing an agent starts runs untracked or invisibly. Long-running commands
from **native** sessions, **Antigravity** and **Claude Code** surface as one
first-class concept — a *background process* — shown identically in the right
overview panel (web) with live log, status, elapsed time and (where possible) kill.

## 1. Record (mahcode-core)

```rust
pub struct BackgroundProcess {
    pub id: String,                 // "bp_<uuid>" (native) | engine id ("task-229", "bt1vfoklo")
    pub session_id: SessionId,
    pub engine: ProcessEngine,      // Native | Antigravity | ClaudeCode
    pub command: String,            // display command (first line, untruncated in DB)
    pub cwd: Option<String>,
    pub status: ProcessStatus,      // Running | Exited | Killed | Lost
    pub exit_code: Option<i32>,
    pub pid: Option<u32>,
    pub started_at: DateTime<Utc>,
    pub ended_at: Option<DateTime<Utc>>,
    pub log_path: PathBuf,          // native: <data>/processes/<id>.log ; engines: their log file
    pub killable: bool,             // native true; engines false until a kill path exists
    pub detached: bool,             // native leftover that escaped the process group (best effort)
    pub tool_call_id: Option<String>, // call that started it (links transcript card ↔ panel)
}
```

Serialized camelCase-free snake_case like the rest of the API (`serde` default),
enums lowercase (`"running"`, `"native"`, …).

## 2. Events (mahcode-core `SystemEvent`)

- `ProcessStarted { session_id, process: BackgroundProcess }`
- `ProcessOutput { session_id, process_id, tail: String }` — throttled (≤ 2/s per
  process), `tail` = last ≤ 4 KB of the log (clients replace, never append).
- `ProcessFinished { session_id, process: BackgroundProcess }` — final record.

## 3. Server (mahcode-server)

- `process_registry.rs`: `ProcessRegistry` in `AppState` — in-memory map + DB
  persistence (`background_processes` table, migration in `db_migrations.rs`),
  log tailing (`tail(id, max_bytes)`), throttled `ProcessOutput` publisher,
  `kill(id)` (native only: SIGTERM group → 3 s → SIGKILL), startup recovery:
  rows `running` whose pid is dead (or whose pid start-time mismatches) → `lost`.
- Watchers for engine processes: poll the log file (size/mtime, 1 s) — no new deps.
- REST:
  - `GET  /api/sessions/:id/processes` → `[BackgroundProcess]` (newest first)
  - `GET  /api/processes/:id/log?tail_bytes=65536` → `{ "text": "...", "truncated": bool }`
  - `POST /api/processes/:id/kill` → 200 `BackgroundProcess` | 409 not killable / not running
- MCP tools / native tools route through the same registry.

## 4. Native shell (mahcode-tools + server glue)

- `shell` args: `command`, `timeout_ms` (LLM chooses; default 120 000, max
  7 200 000), `background: bool` (default false), `description` (optional label).
- Foreground run past `timeout_ms` is **promoted**, not killed: output so far is
  kept, process keeps running in the registry, tool returns
  `"Still running after Ns — moved to background process <id>. Output so far: …"`.
- `background: true` → spawn, register, return immediately with id + first lines
  captured within ~1 s.
- Leftover detection: after the group leader exits, any live members of its
  process group are registered as one background process (`detached: false`,
  killable via group). Processes that escaped via `setsid`/double-fork cannot be
  tracked on macOS — documented limitation.
- Tools: `process_list`, `process_output { id, tail_bytes? }`, `process_kill { id }`.
- Completion while the session is idle → deliver a message into the session
  (same path as `send_message`) so the agent resumes:
  `[background process <id> finished: exit <code> after <dur>] <last 40 lines>`.
  While a turn is running → steer it in instead. Never deliver twice.
- Tool abstraction: `mahcode-tools` must not depend on server; it gets the
  registry through a trait object on `ToolContext` (`process_host:
  Option<Arc<dyn ProcessHost>>`, trait in mahcode-core). Without a host (tests,
  TUI-only) shell behaves as before except promote → falls back to kill.

## 5. Engine adapters

- **Antigravity**: tool output contains
  `running as a background task with task id: <conv>/task-N` and
  `Task logs are available at: file://…/tasks/task-N.log`. Register
  (engine=antigravity, killable=false), tail log. Finished when the transcript
  gets the SYSTEM_MESSAGE for that task (or the log is closed + AG reports
  done). After the turn ends with running tasks, keep tailing the transcript
  and stream AG's self-wake reply into the session (no lost messages).
- **Claude Code**: Bash result contains
  `Command running in background with ID: <id>. Output is being written to: <path>`.
  Register (engine=claude_code, killable=false), tail `<path>`. Detect finish
  from Claude's own notification/BashOutput result; if the session is idle,
  send Claude a follow-up message so it continues.

## 6. Frontend (web UI, removed after v1.12.0)

- Overview card section **"Background processes"** (below Subagents): count of
  running; rows = spinner/✓/✗ + command (mono, truncated) + elapsed/exit +
  last log line; engine icon when not native. Click → log drawer (live tail,
  auto-scroll, copy, kill button if `killable && running`).
- Activity line: "N background processes running" when the turn is idle but
  processes run.
- Tool card of a call that spawned a process links to the panel row.
- State: `useSessionProcesses(api, socket, sessionId)` — initial GET + live events.

## 7. Delivery units

1. Core types + events + server registry + DB + REST (+ tests).
2. Native shell: timeout/background/promotion/leftovers + tools + wake-up.
3. Frontend panel + log drawer + activity line.
4. Antigravity adapter (+ post-turn transcript tailing).
5. Claude Code adapter.
