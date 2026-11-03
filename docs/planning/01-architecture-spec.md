# Architecture Specification: `mahcode`

## 1. System Overview & Client-Server Architecture

`mahcode` is an autonomous coding agent harness designed in pure Rust. It combines the clean, battle-tested agent session model of **OpenCode** with the rich terminal UI and rendering techniques of **J-Code**.

Crucially, **`mahcode` is architected as a Client-Server system with a background service daemon**:
- The agent execution engine, session state, background subagents, and tools live in the **`mahcode-server`** daemon.
- The daemon exposes a local HTTP / WebSocket / SSE API.
- The Terminal UI (**`mahcode-tui`**) is a client that connects to the server over WebSocket.
- This decoupling allows multiple frontends (CLI one-shot commands, TUI, future Web UI, or mobile client) to connect to the same persistent sessions.
- **Auto-Launch Lifecycle:** When a user types `mahcode`, the CLI checks if the background daemon is running; if not, it outputs `Launching mahcode daemon...`, starts the server in the background, waits for readiness, and immediately connects the TUI.

```text
+-------------------------------------------------------------------------------+
|                                Frontends & Clients                            |
|   +--------------------------+   +-------------------+   +----------------+   |
|   |       mahcode TUI        |   |    mahcode CLI    |   | Web / Mobile   |   |
|   |  - Ratatui / Syntect     |   |  - One-shot tasks |   |  (Future API   |   |
|   |  - Subagent Inspector    |   |  - Automation     |   |   clients)     |   |
|   +------------+-------------+   +---------+---------+   +-------+--------+   |
+----------------|---------------------------|---------------------|------------+
                 |                           |                     |
                 +-------------------+-------+---------------------+
                                     |
                                     v Local WebSocket / HTTP SSE
+-------------------------------------------------------------------------------+
|                            mahcode-server (Daemon)                            |
|   - Axum HTTP/WebSocket API server                                            |
|   - Session Manager & Persistence                                             |
|   - Event Bus (Tokio broadcast channel)                                       |
+------------------------------------+------------------------------------------+
                                     |
                                     v
+-------------------------------------------------------------------------------+
|                             mahcode-agent                                     |
|   +-----------------------------------------------------------------------+   |
|   |                         SessionRunner                                 |   |
|   |   Context Builder -> Provider Stream -> Tool Dispatcher -> Loop       |   |
|   +-----------------------------------+-----------------------------------+   |
|                                       | Calls 'subagent' tool                 |
|                                       v                                       |
|   +-----------------------------------------------------------------------+   |
|   |                        Subagent Manager                               |   |
|   |   Discovers ~/.config/mahcode/agents/*.md or .mahcode/agents/         |   |
|   |   Parses YAML Header -> Spawns Child Session (Isolated Context)       |   |
|   +-----------------------------------------------------------------------+   |
+---------------------------------------+---------------------------------------+
                                        |
                      +-----------------+-----------------+
                      |                                   |
                      v                                   v
+-------------------------+                   +-------------------------+
|    mahcode-provider     |                   |      mahcode-tools      |
| - Anthropic Client      |                   | - read / write / edit   |
| - OpenAI Client         |                   | - patch / shell / grep  |
| - Gemini Client         |                   | - glob / todo / etc.    |
+-------------------------+                   +-------------------------+
```

---

## 2. Core Paradigms: OpenCode Hierarchy vs. J-Code Swarms

### Why We Abandoned J-Code Swarms
In `jcode`, a custom "swarm" coordination protocol was created with:
- Task DAGs, peer communication, swarm channels, and complex status voting.
- Result: Severe debugging complexity, race conditions, and massive 3,000+ line files (`communicate.rs`, `ui.rs`).
- LLMs routinely struggled to coordinate via swarm gossip channels.

### The OpenCode Subagent Model
In `mahcode`:
1. **The Main Chat is the primary workspace.** The user interacts directly with the primary agent.
2. **Subagents are on-demand task delegates.** When complex tasks arise (e.g. "audit backend security", "implement frontend responsive styles"), the primary agent calls the `subagent` tool:
   ```json
   {
     "agent": "coder",
     "description": "Fix navigation bar CSS padding",
     "prompt": "Inspect components/Navbar.tsx and update padding to match spec.",
     "background": false
   }
   ```
3. **Execution Modes:**
   - **Foreground (`background = false`):** The subagent executes to completion. The subagent's final output is returned directly as the tool result to the parent session. If the model returns multiple subagent calls in a single turn, they are executed **in parallel concurrently** via `tokio::spawn` and joined via `join_all`.
   - **Background (`background = true`):** The subagent executes asynchronously. The tool returns a `session_id` immediately. The agent can spawn 2 or more background subagents simultaneously (e.g. one researching documentation, one running long tests, one writing code). When each finishes, its completion notification and structured summary are queued into the parent session's inbox.
4. **Parallel Subagent Architecture:**
   - **Full Concurrency:** Built natively on Tokio tasks. Subagents run on independent async green threads, streaming events concurrently to the shared broadcast `EventBus`.
   - **Context Isolation:** Every subagent starts with a clean, focused context consisting only of its system prompt, relevant instructions, and the explicit task prompt. It does not inherit bloated parent chat history.
   - **Live Telemetry & Sidebar Monitoring:** The Web UI and TUI right-hand sidebar tracks all concurrently active subagents with individual progress badges, elapsed execution timers, and active tool calls.
   - **File Safety & Isolation:** When parallel subagents edit code, they should be targeted at non-overlapping file scopes (or separate git worktrees) to avoid concurrent write collisions.

---

## 3. Agent Definition & YAML Frontmatter

Specialized agents are defined as markdown files with YAML frontmatter headers. Discovery is high-to-low priority; the first valid definition for a name wins:
1. Project `.mc/agents/*.md`
2. Project `.mahcode/agents/*.md`
3. Global Mahcode config `agents/*.md` (`$XDG_CONFIG_HOME/mahcode`, or `~/.config/mahcode`)
4. Project `.opencode/agents/*.md`, then legacy `.opencode/agent/*.md`
5. Global `~/.config/opencode/agents/*.md`

Project instructions are resolved separately from agent profiles. The manager loads root `AGENTS.md`, falling back to `Agents.md`; children load `SUBAGENTS.md`, falling back to `SubAgents.md`, and then fall back to the manager instruction file if no child file exists. Uppercase spellings win if both variants exist.

## 3.1 Skill Discovery and Mentions

Skills use the OpenCode layout `<skills-root>/<skill-name>/SKILL.md`. Discovery order is:
1. Project `.mc/skills`
2. Project `.mahcode/skills`
3. Global Mahcode config `skills` (`$XDG_CONFIG_HOME/mahcode`, or `~/.config/mahcode`)
4. Project `.opencode/skills`
5. Project `.agents/skills`
6. Global Codex `$CODEX_HOME/skills` (default `~/.codex/skills`)
7. Global `~/.config/opencode/skills`
8. Global `~/.agents/skills`

Each skill must have YAML frontmatter with both `name` and a non-empty `description`; `name` must be safe and match the containing skill directory. Definitions missing either field or using a mismatched name are ignored. The session-scoped skills API exposes name, description, and source directory only. When a user message contains a recognized exact `@skill-name`, the server adds the bounded skill body to that turn's system context without rewriting the stored user message. Unknown `@` text is retained unchanged. The TUI shows matching names and source directories and replaces only the token under the cursor.

The `skill` tool is available to the manager and child agents for on-demand
discovery (`action: "list"`, optionally filtered by name/description) and exact
loading (`action: "load", name: "..."`). Listing returns metadata only; loading
returns a bounded `SKILL.md` body in the tool result. The registry can also
include bundled system skills such as `agent-authoring`; their bodies are not
added to the base system prompt. Tool access is name-based and cannot read an
arbitrary path. Skill text is task guidance and cannot override higher-priority
instructions or the user's request.

### Example Agent Spec (`refactor-cleaner.md`):
```markdown
---
description: Consolidates duplication and removes dead code.
mode: subagent
model: "wirellm/main"
tools:
  - read
  - write
  - edit
  - shell
---

You are the refactor-cleaner. Eliminate duplication and dead code without changing behaviour.
Read first: specs, AGENTS.md, and reviewer findings.
Rules: Find duplicated blocks, extract shared helpers, and verify full test suite remains green.
```

### Context Assembly When a Subagent is Spawned:
When the Manager calls `subagent(agent = "refactor-cleaner", prompt = "...")`:
1. **System Prompt:** Constructed from the agent's markdown body (the role/instructions defined in the file) plus child workspace instructions (`SUBAGENTS.md`/`SubAgents.md`, falling back to `AGENTS.md`/`Agents.md`).
2. **Initial User Message:** Set strictly to the `prompt` parameter provided by the Manager.
3. **Model Selection:** Uses the model defined in the agent's frontmatter (e.g. `wirellm/main`), falling back to the workspace default.
4. **Tool Access:** Configures the toolset allowed by the agent's frontmatter `tools` list.
5. **Session Isolation:** The child session starts with this clean, focused context. It does not inherit the Manager's chat history.

---

## 4. OpenCode-Equivalent Tool Specifications

All tools implement the standard `AsyncTool` trait in `mahcode-core`.

### A. `read`
- **Arguments:**
  - `path` (string, required): File or directory path.
  - `offset` (u64, optional): 1-based start line.
  - `limit` (u64, optional): Max lines to return (default: 2000).
- **Behavior:**
  - Prefixes each line with `<line>: <content>`.
  - Directories return entry names one per line.
  - Automatically discovers nearest `AGENTS.md` up to repository root.

### B. `edit`
- **Arguments:**
  - `path` (string, required): Target file path.
  - `oldString` (string, required): Exact string to replace.
  - `newString` (string, required): Replacement text.
  - `replaceAll` (bool, optional, default: false): Replace all occurrences vs. requiring exactly one unique match.
- **Behavior:**
  - Exact string matching with newline/quote normalization. Fails with clear diagnostic error if `oldString` occurs multiple times and `replaceAll` is false.

### C. `write`
- **Arguments:**
  - `path` (string, required): Target file path.
  - `content` (string, required): Full content.
- **Behavior:** Automatically creates parent directories.

### D. `shell`
- **Arguments:**
  - `command` (string, required): Command to execute.
  - `timeout_ms` (u64, optional): Timeout in milliseconds (default: 30,000).
  - `background` (bool, optional): Launch in background.

### E. `grep` & `glob`
- Fast filesystem inspection using `ignore` and `regex` crates (ripgrep library primitives).

### F. `subagent`
- Spawns child session and routes execution through the agent runtime.

---

## 5. User Interface (UI) Strategy: Web UI First, TUI Client Second

Aesthetics, precision padding, and visual clarity are paramount. To achieve pixel-perfect fidelity without being limited by terminal cell constraints during initial development, **`mahcode` implements a modern Web UI first, followed by the TUI terminal client**:

### A. Primary Interface: High-Fidelity Web UI (`frontend/`)
- **Tech Stack:** React, TypeScript, Tailwind CSS, Lucide icons, Vite.
- **Embedded in Daemon:** The built single-page web assets are embedded into `mahcode-server` using `rust-embed`. When the user runs `mahcode` or `mahcode serve`, the daemon serves the UI directly at `http://localhost:4040`.
- **Key UI Components:**
  1. **Main Chat Workspace:**
     - Clean typography and spacing matching OpenCode's visual elegance.
     - Streaming markdown renderer with code highlighting and KaTeX KaTeX support.
     - Tool invocation cards displaying input arguments, status badges, and expandable outputs strictly inline.
  2. **Subagent Inspector Drawer:**
     - Clicking on an active or completed subagent badge slides out an inspection drawer.
     - Streams the subagent's internal reasoning, tool calls, and outputs in **view-only mode**. The user cannot type into or disrupt the child session.
  3. **Centered Command Modals (OpenCode Aesthetic):**
     - **Model Picker Modal (`/models`):**
       - Triggered by `/models` or model chip click.
       - Centered terminal-style palette with `esc` close indicator.
       - Real-time search filter with keyboard navigation (Up/Down/Enter).
       - Grouped sections: `Recent` models and grouped providers (e.g. `Anthropic`, `OpenAI`, custom endpoints).
       - Active model highlighted with a cyan indicator dot (`●`).
       - Provider status / badge tags on the right (e.g. `Free`, context size, pricing).
       - Footer keyboard shortcuts: `Connect an integration (ctrl+a)`, `Favorite (ctrl+f)`.
     - **Sessions Switcher Modal (`/sessions`):**
       - Triggered by `/sessions` or session header.
       - Centered modal with `esc` close indicator.
       - Real-time search filter across session titles, summaries, and IDs.
       - Date-grouped listing (`Today`, `Yesterday`, `Previous 7 days`).
       - **Flexible Multi-Project Support:** Sessions are not strictly bound to the active workspace directory. By default, shows the current project's sessions, with a toggle shortcut:
         - `all projects (ctrl+a)`: Toggles between Current Project and All Projects view, displaying directory tags/badges next to session names.
       - Current active session marked with cyan indicator dot (`●`).
       - Footer actions: `delete (ctrl+d)`, `rename (ctrl+r)`, `all projects (ctrl+a)`.
  4. **Built-in Slash Commands:**
     - `/models` — Spawn centered model picker modal.
     - `/sessions` — Spawn centered session switcher modal (supports all projects).
     - `/summary` — Trigger an immediate, structured progress summary of the current session and open work items.
     - `/compact` — Manually invoke context compaction to synthesize a `<conversation-checkpoint>` and truncate message history.
     - `/clear` — Clear current chat viewport buffer.
     - `/help` — Display list of available slash commands and keybindings.
  5. **Double ESC Cancellation & Resume Lifecycle:**
     - **First `ESC`:** Triggers a visible warning banner: `Press ESC again to abort`.
     - **Second `ESC` (within 1.5s):** Dispatches immediate cancellation token to the session and all active subagent child green threads.
     - **Visual Feedback:** All executing tool calls, LLM streams, and running subagents immediately halt and render with **red warning borders and badges** (`Interrupted`).
     - **Resume Capability:** Interrupted sessions preserve their state and transcripts up to the exact cancellation point. The UI presents an immediate `Resume` action button (or `/resume` command) allowing the user to unpause or re-dispatch interrupted agents cleanly without losing accumulated context.

---

## 5.1 Configuration Architecture: `config.toml`

Where is configuration stored for `mahcode`?
- **Global User Config:** `~/.config/mahcode/config.toml`
- **Project-Local Config Override:** `<workspace>/.mahcode/config.toml`

### Example `config.toml`:
```toml
# Model selection is empty unless explicitly configured.
# Optional: this must match an entry in [models].
default_model = "openai/gpt-5"

[models."openai/gpt-5"]
name = "GPT-5"

# Provider definitions
[providers.anthropic]
api_key = "env:ANTHROPIC_API_KEY"

[providers.openai]
api_key = "env:OPENAI_API_KEY"

# Generic OpenAI-compatible custom endpoints (e.g. WireLLM, Ollama, vLLM, LocalAI)
[providers.custom_proxy]
type = "openai_compatible"
base_url = "http://127.0.0.1:8765/v1"
api_key = "none"

[models."anthropic/claude-3-7-sonnet"]
provider = "anthropic"
thinking = { budget_tokens = 4096 }

[models."openai/o3-mini"]
provider = "openai"
reasoning_effort = "medium"

[models."custom/main"]
provider = "custom_proxy"
model_name = "main"

[ui]
theme = "dark"
stream_thinking = true
all_projects_sessions = false
```

### B. Secondary Interface: Terminal TUI (`mahcode-tui`)
- Once the backend engine and Web UI are proven, `mahcode-tui` provides a terminal-native client built on `ratatui` and `crossterm`.
- Reuses the salvaged markdown and syntax highlighting capabilities from `jcode-tui-markdown`, connecting over the daemon's WebSocket API.

---

## 6. Extensible Lifecycle Hooks & Autonomous Watchdog Engine

`mahcode` embeds a first-class **Hooks & Watchdog architecture** into the core runtime. This allows external scripts, plugins, and background supervisors to intercept, observe, or steer the agent without hacking the main chat or UI loops.

### A. Lifecycle Hook Points
The engine fires typed hook events at distinct execution junctures:
1. **Session Hooks:**
   - `SessionStart` / `SessionEnd`
   - `SessionIdle` (session went quiet with unresolved tasks)
2. **Turn & Step Hooks:**
   - `TurnStart` (new user prompt or subagent dispatch received)
   - `TurnEnd` (agent finished its step or stream ended)
   - `AgentInterrupted` (user aborted or connection severed)
   - `AgentTimedOut` (step exceeded configured execution window)
   - `AgentError` (upstream provider failure, rate limit, or model crash)
3. **Tool Execution Hooks:**
   - `PreTool` (gate hook: can inspect arguments, approve, modify, or block)
   - `PostTool` (feedback hook: can append linting or compiler diagnostics to tool output)
4. **Autonomous Watchdog ("Slap" & Drift Supervisor):**
   - `WatchdogTick` (periodic ticker: e.g. every 10 seconds / 10 minutes)
   - Can inspect the last $N$ messages, check against `STATE.md`, detect circular loops, paralysis, or drift, and intervene.

### B. Hook Decisions & Intervention
A hook does not merely log data; it can return an actionable `HookDecision`:
```rust
pub enum HookDecision {
    /// Proceed normally with execution
    Pass,
    /// Block a proposed tool call with a concrete reason returned to the model
    BlockTool { reason: String },
    /// Append immediate synthetic feedback or linter errors into tool output
    ToolFeedback { output: String },
    /// Inject a corrective prompt or directive into session history
    InjectMessage { role: Role, content: String },
    /// Autonomous intervention ("Slap"): abort stalled action and force agent to refocus
    Slap { corrective_prompt: String, restart_turn: bool },
}
```

### C. Handlers: Internal Watchdogs & External Scripts
- **Internal Handlers:** High-performance async Rust handlers registered on the `HookRegistry` (such as the drift detector or timeout monitor).
- **External Handlers:** Shell scripts or executables configured in `config.toml` (e.g. `pre_tool = "scripts/lint_guard.sh"`) receiving JSON payload via stdin / env.

---

## 6.1 Current Direction: Automation Compatibility and Separate Policies

The user-facing **Overseer** concept and its TUI controls are retired. Keep the
generic watcher/on-stop engine and existing serialized events, persisted run
records, REST routes, and MCP resources compatible during this transition. Do
not add a `/overseer` command, recipe modal, telemetry section, or run-history
drawer to the TUI.

Compaction policy is separate from session automation. A future project file
`.mc/compact.md` may configure the compaction model, context threshold, and
summary prompt. The compactor always has a built-in default prompt when this
file is absent. A future `.mc/watchdog.md` may configure watchdog and on-stop
behavior alongside the compaction policy. Legacy
`.mahcode/overseer/compact.md` files are ignored by the recipe loader and are
left untouched; they are not the new compaction configuration.

The rest of this subsection records the **superseded Overseer proposal for
historical context only**. Its dedicated UI, compact recipe, and configuration
paths do not describe current direction.

### Superseded Overseer Proposal (Historical)

Sitting above the Manager is the **Overseer** — an unopinionated, user-programmable meta-supervisor. Instead of hardcoding ad-hoc magical actions or brittle control DSLs, **the Overseer is built entirely on standard, reusable System & Session Tools (`AsyncTool`)**.

The exact same underlying tools are shared across:
1. **The Overseer LLM** (via native tool calling in response to watcher/onstop prompts).
2. **The User Interface & Slash Commands** (`/compact`, `/summary`, `/sessions`, double-ESC cancellation).
3. **The Embedded MCP Debugger** (`/mcp` and `mahcode mcp` stdio tools).

### A. Core Reusable Session Management Tools

| Tool | Parameters | Description & Reusability |
| :--- | :--- | :--- |
| `send_message` | `session_id`, `text`, `role` (optional, default `"user"`) | Injects a message/directive into a session's history and awakens the runner if stalled. Used by Overseer "pokes", user inputs, and MCP injection. |
| `compact` | `session_id`, `custom_prompt` (optional), `keep_recent` (optional) | Triggers context compaction, synthesizing a `<conversation-checkpoint>`. Identical logic used by manual `/compact`, auto-compactor at 85% ceiling, and Overseer. |
| `interrupt` | `session_id`, `reason` | Signals the cancellation token for the active step and all running child subagents (coloring them red as `Interrupted`). Used by Overseer drift aborts, double-ESC keybinding, and MCP. |
| `inspect_session` | `session_id`, `limit` (optional) | Retrieves structured history, thinking CoT, tool outputs, and status. Used by Overseer watcher, UI inspector drawer, and MCP. |
| `terminate` | `session_id`, `reason` | Marks the session completed and cleanly stops background listeners. |

### B. Discovery & Recipe File Format
Overseer recipes are plain Markdown files with YAML frontmatter headers stored in:
- **Project-Local:** `.mahcode/overseer/*.md`
- **Global:** `~/.config/mahcode/overseer/*.md`

The frontmatter specifies execution triggers, context limits, and the tools the Overseer is allowed to call:

#### 1. `watcher.md` — Periodic & Frequency-Based Drift Guard
Runs periodically in the background based on message counts or elapsed time:
```markdown
---
frequency:
  messages: 30       # Execute every 30 messages
  interval: "30m"    # Or execute every 30 minutes of active session time
context_window: 25   # Ingest the last 25 messages for analysis
model: "openai/gpt-4o-mini" # Optional fast/cheap model override
tools:
  - send_message     # Inject corrective guidance or poke
  - interrupt        # Halt current runaway execution
  - compact          # Trigger compaction
  - inspect_session  # Examine detailed history if needed
---

Analyze the last N messages against the current project plan in STATE.md.
Check for:
1. Goal drift: Is the manager pursuing tasks unrelated to the current unit?
2. Repetitive loops: Has the manager run the same failing tool command more than 3 times?
3. Inactivity/paralysis: Is the manager producing non-actionable chatter?

If drifting or looping, call `interrupt(session_id, reason)` or call `send_message(session_id, text)` with corrective instruction:
"You have drifted from Unit X. Cease this investigation and refocus on..."
```

#### 2. `onstop.md` — Idle, Stall & Failure Recovery
Triggered automatically when:
- An upstream tool error or agent failure occurs.
- The agent loop has concluded, all subagents have terminated, but unresolved tasks remain in `STATE.md` and the Manager is stalling ("derping" or asking routine permission contrary to AGENTS.md Standing Rule 1).
- **Post-Compaction:** Automatically triggered immediately after context compaction completes, re-orienting the Manager with the freshly synthesized checkpoint.

```markdown
---
context_window: 20
tools:
  - send_message
---

The session has stopped or finished its immediate turn.
Inspect STATE.md and the last messages:
- Did the manager stop prematurely while unfinished work units remain?
- Is the manager asking the user for routine permission instead of executing autonomously?

If so, "poke" the manager by calling `send_message(session_id, text)`:
"Do not stop. You still have unfinished units in STATE.md. Proceed immediately to the next unit."
```

#### 3. `compact.md` — Custom Compaction Strategy
Defines the custom schema, prompts, and token threshold limits for context compaction:
```markdown
---
trigger:
  token_threshold: 100000 # Compact when session context exceeds 100k tokens
  keep_recent_messages: 10 # Preserve last 10 messages verbatim
---

Summarize the preceding conversation into a structured `<conversation-checkpoint>`:
1. Objective & Current Goal
2. Technical Constraints & Decisions
3. Verified Gate Results
4. Active Work Units & Open Blockers
```
*Chain Rule:* When `compact.md` completes compaction, `onstop.md` (if enabled) immediately fires on the newly compacted context so the Manager is smoothly re-prompted.

### C. Controls & UI Experience: `/overseer`
- **Default State:** **Disabled by default** so standard workflows remain lightweight.
- **CLI Commands:**
  - `/overseer start` — Enables active overseer recipes.
  - `/overseer stop` — Disables all overseer routines.
  - `/overseer status` — Displays active overseer rules, frequencies, and next check countdown.
- **Interactive Centered Modal (`/overseer`):**
  - Typing `/overseer` without arguments pops up a centered configuration modal:
    - Master toggle: `[ ] Enable Overseer`
    - Checkbox list of available recipes:
      - `[ ] watcher.md (every 30 msgs / 30m)`
      - `[ ] onstop.md (stall recovery & post-compaction poke)`
      - `[ ] compact.md (custom compaction rules)`
  - **Auto-Scaffolding:** When a user enables a recipe that does not yet exist on disk, `mahcode` automatically scaffolds `.mahcode/overseer/<name>.md` with production-ready defaults and comments.

### D. Observability, Debugging & UI Experience
Because Overseer runs are ephemeral background processes, **every run must be 100% debuggable, traceable, and inspectable in the UI**:

1. **Structured Telemetry & Persistence:**
   - Every Overseer invocation generates an `OverseerRunRecord`:
     - `id`: Unique run ID.
     - `session_id`: Monitored target session ID.
     - `recipe`: E.g. `"watcher"`, `"onstop"`, or `"compact"`.
     - `trigger`: E.g. `"message_count:30"`, `"interval:30m"`, `"idle_detected"`, `"post_compaction"`.
     - `messages_digested`: Number of recent messages fed to the Overseer LLM.
     - `thinking`: Model's reasoning trace / CoT.
     - `action_taken`: E.g. `"none (on track)"`, `"send_message (poke)"`, `"interrupt"`, `"compact"`.
     - `tool_calls`: JSON array of actual `AsyncTool` calls executed.
     - `duration_ms`: Execution time in milliseconds.
     - `created_at`: Timestamp.
   - Persisted in SQLite table `overseer_runs` and recorded in `~/.local/share/mahcode/transcripts/<session_id>.overseer.jsonl`.

2. **Web UI Status Pill & Inspector Drawer:**
   - **Header Status Pill:**
     - A subtle telemetry pill in the top header bar: `Overseer: Active (2m ago — OK)` or an animated pulsing dot during background evaluation.
     - Clicking the pill opens the **Overseer Inspector Drawer**.
   - **Overseer Inspector Drawer:**
     - Slides in from the right (or toggles as a secondary tab alongside Subagent Inspector).
     - Chronological timeline of all historical evaluations for the current session.
     - Expandable accordion per run showing:
       - Exact prompt and context slice evaluated.
       - Full thinking trace / reasoning.
       - Resulting action and tool call arguments.
   - **Main Chat Inline Styling for Pokes:**
     - If Overseer calls `send_message`, the injected message appears in the main chat feed with a clean supervisor badge (amber border, `[Overseer: onstop poke]`).
     - Includes a `[Inspect Run]` quick-link button that directly opens the corresponding evaluation record in the Overseer Drawer.

3. **MCP Debugging Endpoint:**
   - Exposed as an MCP resource `mahcode://overseer/runs` and MCP tool `debug_inspect_overseer(session_id)`.

---

## 7. Database Architecture: Centralized SQLite

`mahcode` uses **SQLite** for robust, embedded, zero-dependency persistence:

### Single Central Database vs. Per-Project Databases
- **Decision:** **Single Central Database** at `~/.local/share/mahcode/mahcode.db` (following OpenCode's proven pattern).
- **Why Centralized?**
  1. **Clean Workspaces:** It never litters target project repositories with `.db`, `-wal`, or `-shm` lockfiles, avoiding git conflicts and accidental commits.
  2. **Cross-Project Coordination:** The single background daemon can manage sessions across multiple workspaces without opening and locking dozens of different files.
  3. **Global History & Search:** Enables fast session resumption, global token/cost metrics, and unified search across all historical agent runs.
  4. **Performance:** Tuned with SQLite WAL mode (`PRAGMA journal_mode = WAL`, `PRAGMA synchronous = NORMAL`, `busy_timeout = 5000`), allowing concurrent reader threads without blocking writes.

### Core Schema Design
```sql
CREATE TABLE IF NOT EXISTS projects (
    id TEXT PRIMARY KEY,
    path TEXT NOT NULL UNIQUE,
    name TEXT NOT NULL,
    created_at INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS sessions (
    id TEXT PRIMARY KEY,
    project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    parent_session_id TEXT REFERENCES sessions(id) ON DELETE CASCADE, -- for subagents
    agent TEXT NOT NULL,
    title TEXT,
    status TEXT NOT NULL, -- "running", "idle", "faulted", "completed"
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS messages (
    id TEXT PRIMARY KEY,
    session_id TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
    role TEXT NOT NULL, -- "system", "user", "assistant", "tool"
    content TEXT NOT NULL,
    created_at INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS tool_calls (
    id TEXT PRIMARY KEY,
    session_id TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
    message_id TEXT NOT NULL REFERENCES messages(id) ON DELETE CASCADE,
    tool_name TEXT NOT NULL,
    arguments TEXT NOT NULL,
    result TEXT,
    is_error INTEGER NOT NULL DEFAULT 0,
    duration_ms INTEGER,
    created_at INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS overseer_runs (
    id TEXT PRIMARY KEY,
    session_id TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
    recipe TEXT NOT NULL, -- "watcher", "onstop", "compact"
    trigger TEXT NOT NULL, -- "message_count:30", "interval:30m", "onstop", "post_compaction"
    messages_digested INTEGER NOT NULL,
    thinking TEXT,
    action_taken TEXT NOT NULL, -- "none", "send_message", "interrupt", "compact"
    tool_calls TEXT, -- JSON array of tool calls invoked
    duration_ms INTEGER NOT NULL,
    created_at INTEGER NOT NULL
);
```

---

## 8. Embedded MCP Debugging Server

To enable instantaneous live debugging when an agent drifts, stalls, or throws unexpected faults, `mahcode` embeds an **MCP (Model Context Protocol) Server**:

### Communication Transports
1. **Daemon Endpoint:** `/mcp` (HTTP SSE) exposed on the local `mahcode-server`.
2. **Direct CLI Stdio:** `mahcode mcp` command for seamless integration with Cursor, Claude Desktop, Antigravity, or custom inspection scripts.

### Exposed MCP Capabilities
- **Resources:**
  - `mahcode://sessions`: Live list of active, idle, and faulted sessions.
  - `mahcode://sessions/{id}/transcript`: Real-time formatted transcript of all messages and tool invocations.
  - `mahcode://sessions/{id}/state`: Internal runner status (step counter, active model, token usage, subagent tree).
  - `mahcode://agents`: Discovered agent definitions and loaded YAML prompts.
- **Tools:**
  - `debug_inspect_session`: Retrieve call stack, last tool execution error, and pending inputs.
  - `debug_inject_message`: Force-inject an administrative steering message or slap instruction directly into a running session.
  - `debug_cancel_subagent`: Instantly terminate a hung or runaway subagent process.
  - `debug_resume_session`: Force-trigger the session runner to retry or resume execution after a fault.

---

## 9. Context Management & OpenCode-Style Compaction

Long-running autonomous workflows inevitably exceed LLM context windows (or degrade model attention). `mahcode` replicates OpenCode's battle-tested **Checkpoint Compaction Architecture**:

### A. Triggers
1. **Auto-Compaction (`auto`):** Fires when active prompt tokens reach the compaction ceiling (keeping a configured `buffer` free, default: 15% or $\ge 16k$ tokens).
2. **Context Overflow (`overflow`):** Triggered reactively if an upstream LLM provider returns a context window overflow error.
3. **Manual Command (`manual`):** User triggers `/compact` in the chat or CLI.

### B. Background Precomputation
- When token usage crosses **85%** of the compaction threshold (and $\ge 64k$ tokens), a background worker generates a precomputed summary off the critical path.
- When the threshold is reached, the precomputed checkpoint is swapped in instantaneously with zero user-facing latency.

### C. Conversation Checkpoint Structure
Instead of naive truncation, the conversation is split into:
1. **Summarized History:** Older turns before `keepID` are compacted into a structured `<conversation-checkpoint>`.
2. **Verbatim Tail (`keep`):** The most recent turns (default: ~20k–30k tokens) are preserved **verbatim** beside the checkpoint to maintain immediate conversational nuance.

```xml
<conversation-checkpoint>
  <summary>
    ## Objective
    ...
    ## Requirements
    ...
    ## Decisions
    ...
    ## Work State
    ### Completed
    ### In Progress
    ### Blocked
    ## Important Context (exact paths, symbols, commit/branch state)
  </summary>
</conversation-checkpoint>
<!-- Verbatim recent messages follow directly -->
```

### D. Strict Summary Invariants
- **Do not restate static instructions:** Excludes `AGENTS.md`, environment specs, or tool docs (which are injected freshly on every turn anyway).
- **Preserve exact technical tokens:** Exact file paths, git status (staged/uncommitted), error traces, and function signatures must never be paraphrased or hallucinated.
- **Recursive updates:** When a checkpoint already exists, subsequent compactions consolidate into a single clean checkpoint rather than nesting summaries inside summaries.

---

## 10. Main Chat Streaming, Thinking Protocol & OpenCode Parity

To match and exceed **OpenCode**'s user experience, `mahcode` treats reasoning, streaming telemetry, tool cards, and structured logging as core protocol invariants rather than UI afterthoughts.

### A. Streaming Thinking & Reasoning Protocol
Modern frontier models (Claude 3.7 Sonnet in thinking mode, OpenAI o1/o3-mini, Gemini Flash Thinking, DeepSeek-R1) generate distinct reasoning blocks before emitting text.
1. **Multi-Channel SSE Demuxing:** The provider client (`mahcode-provider`) parses SSE streams and separates reasoning deltas from response text.
2. **Real-Time Thinking Events:** Emits `SystemEvent::ThinkingDelta { session_id, message_id, delta }` over the broadcast event bus and WebSocket stream.
3. **Collapsible Thinking Accordion in UI:**
   - **Active State:** Displays an animated thinking spinner with real-time elapsed timer (`Thinking... (4.2s)`).
   - **Streaming Content:** Streaming reasoning tokens render inside an expandable disclosure box with dimmed monospace styling.
   - **Settled State:** On completion of reasoning, the accordion collapses to `Thought for 6 seconds` to keep the chat tidy, but remains fully expandable for auditability.
4. **Domain Persistence:** The `Message` struct in `mahcode-core` persists `thinking: Option<String>` alongside `content: String`, guaranteeing complete provenance in SQLite and JSONL transcripts.

### B. Live Token, Cost & Performance Telemetry
OpenCode tracks real-time usage per step. `mahcode` emits:
- `SystemEvent::StepProgress { step_index, input_tokens, output_tokens, reasoning_tokens, cache_read_tokens, cache_write_tokens, duration_ms }`.
- Live calculation of token accumulation, cost estimation, and percentage towards the context compaction threshold (85% precomputation trigger).
- Displayed persistently in the chat footer / TUI status bar.

### C. Collapsible Tool Execution Cards
Tool invocations are never dumped as raw JSON into the transcript. Each tool call renders as a dedicated interactive card:
- **Card Header:** Tool name (e.g. `read`, `write`, `edit`, `patch`, `shell`, `subagent`), target path or summary, status indicator (`Running`, `Success`, `Error`), and runtime in milliseconds.
- **Diff View:** For `edit` and `patch`, displays syntax-highlighted unified diffs (red removals, green additions).
- **Code Preview:** For `read` and `write`, displays syntax-highlighted code with line numbers.
- **Scrollable Terminal:** For `shell`, displays an embedded terminal container with stderr/stdout separation and auto-scroll.

### D. Structured Transcripts & JSONL Logging
Following OpenCode's auditing architecture:
1. **Central SQLite:** Stores relational metadata, session trees, messages, and tool executions.
2. **Append-Only JSONL Transcripts:** Written to `~/.local/share/mahcode/transcripts/<session_id>.jsonl`.
   - Records every step chronologically: prompt, thinking trace, tool arguments, stdout/stderr, token deltas, and hook events.
   - Enables instant session replay, offline eval benchmarking, and MCP debugging.

### E. View-Only Subagent Inspection Drawer
When a primary agent executes the `subagent` tool:
- The main chat renders a lightweight status badge showing the subagent role (e.g. `rust-coder`, `security-reviewer`) and activity spinner.
- Clicking or focusing on the badge opens a **view-only inspection drawer** in both Web UI and TUI.
- The drawer displays the child session's full isolated streaming transcript (thinking, tool cards, steps) in real time without polluting or cluttering the primary user conversation.

### F. Layout Boundaries: Inline Chat Stream vs. Right-Hand Sidebar
To avoid visual fragmentation and ensure chronological clarity, `mahcode` strictly partitions what renders in the main chat versus the right-hand sidebar:
1. **Main Chat (The Single Source of Execution Truth):**
   - All tool calls, bash commands, and command outputs live **strictly inline** within the main conversation stream.
   - **Bash & Shell Invocations:** Rendered as terminal prompts (`$ <command>`) with mono typography, standard error/output separation, and collapsible previous output blocks (e.g. `(21 earlier lines)`).
   - **File Edits & Diffs:** Rendered inline as syntax-highlighted diffs (`+` green, `-` red).
   - **Thinking & CoT:** Rendered inline as collapsible accordions (`+ Thought · 21.2s`).
   - Tool calls and bash execution are **never** hidden or relegated to sidebars.
2. **Right-Hand Sidebar (Pure Telemetry & Overview — Zero Execution Clutter):**
   - **Context Meter:** Token usage (`63,287 tokens, 6% used`) with compaction threshold gauge.
   - **MCP Server Status:** Real-time health list (`● gsd Connected`, `● macos-mcp Connected`, etc.).
   - **Running Subagents Panel:** High-level overview of active child sessions across the workspace (agent badge, elapsed duration `18m 2s`, active state `Running`). Clicking a subagent opens its isolated view drawer; it contains zero raw tool calls or terminal logs.

---

## 11. Code Structure & Size Management

- **File Limit:** Hard cap of 1,000 lines. Aim for 200–400 lines per file.
- **Separation of Tests:** Unit test logic must live in sibling test files (`<module>_tests.rs`) or `tests/`.
- **Crate Modularity:** No more than 6 crates in workspace to prevent micro-crate compile latency and dependency bloat.
