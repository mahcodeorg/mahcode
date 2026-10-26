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
   - **Foreground (`background = false`):** The subagent executes to completion. The subagent's final output is returned directly as the tool result to the parent session.
   - **Background (`background = true`):** The subagent executes asynchronously. The tool returns a `sessionID` immediately. When the subagent finishes, a completion notification is queued into the parent session's inbox.
4. **Context Isolation:** Every subagent starts with a clean, focused context consisting only of its system prompt, relevant instructions, and the explicit task prompt. It does not inherit bloated parent chat history.

---

## 3. Agent Definition & YAML Frontmatter

Specialized agents are defined as markdown files with YAML frontmatter headers located in:
- Global: `~/.config/mahcode/agents/<name>.md`
- Project-local: `.mahcode/agents/<name>.md`

### Example Agent Spec (`coder.md`):
```markdown
---
name: coder
description: Generalist software engineer for implementing features and fixing bugs
model: anthropic/claude-3-7-sonnet
tools:
  - read
  - write
  - edit
  - patch
  - shell
  - grep
  - glob
---

You are an expert software engineer. Follow repository conventions, keep changes minimal and precise, and verify your changes by running tests.
```

The `mahcode-agent` crate parses the YAML frontmatter at startup and registers available agents.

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

## 5. Terminal User Interface (TUI) & Visual Polish

Aesthetics and visual clarity are primary design requirements.

### Visual Invariants
1. **Layout & Padding:**
   - Clean margin padding around main view (1-2 cells).
   - Solid, subtle borders with clean junction characters.
   - Model info, token usage, and latency badges formatted elegantly in the header/status bar.
2. **Markdown Presentation:**
   - Full Syntect syntax highlighting for code blocks with theme support.
   - Clean blockquotes, headers, bullet points, and tables.
3. **Subagent View:**
   - In J-Code, subagents intermingled with main chat sessions, causing confusion and state corruption.
   - In `mahcode`, subagents are displayed as distinct running cards in the main chat. The user can hit a shortcut (e.g. `Tab` or click) to open a side drawer/inspector to watch the subagent's live tool execution in **view-only** mode without any input interference.

---

## 6. Code Structure & Size Management

- **File Limit:** Hard cap of 1,000 lines. Aim for 200–400 lines per file.
- **Separation of Tests:** Unit test logic must live in sibling test files (`<module>_tests.rs`) or `tests/`.
- **Crate Modularity:** No more than 6 crates in workspace to prevent micro-crate compile latency and dependency bloat.
