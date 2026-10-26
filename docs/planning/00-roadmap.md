# Project Roadmap & Execution Plan

This document details the multi-phase implementation roadmap for `mahcode`.

---

## Phase 0: Foundations & Architecture Alignment (Current)
- Establish ground rules, autonomy directive, and documentation framework.
- Finalize architectural specification comparing OpenCode and J-Code.
- Commit initial documentation baseline.

## Phase 1: Workspace Skeleton & Core Domain (`mahcode-core`)
- Root `Cargo.toml` configured with workspace inheritance (`tokio`, `serde`, `thiserror`, `anyhow`, `tracing`).
- Define core domain entities:
  - `SessionId`, `MessageId`, `Session`, `Message`, `Role`, `ToolCall`, `ToolResult`.
  - Event Bus: Async pub/sub for decoupling the engine from terminal UIs.
  - Lifecycle Hooks: `HookRegistry`, `HookEvent` (TurnStart, TurnEnd, Interrupted, TimedOut, Error, PreTool, PostTool, WatchdogTick), and `HookDecision` (Pass, Block, InjectMessage, Slap).
  - `AsyncTool` trait: Specification, parameter schema (JSON Schema via `schemars`), async execution, error handling.
- Verification: Unit tests in dedicated `*_tests.rs` files; zero compiler warnings.

## Phase 2: OpenCode-Equivalent Tooling Suite (`mahcode-tools`)
Implement tools matching OpenCode's interfaces:
1. `read`: File and directory reader with 1-based line numbering prefix `<line>: <content>`, offset, and line limit.
2. `write`: File writer with recursive parent directory creation.
3. `edit`: Exact string search & replace (`oldString`, `newString`, `replaceAll`), strictly verifying exact matches.
4. `patch`: Unified diff application.
5. `shell`: Sandboxed command execution with timeouts and output truncation guards.
6. `grep`: Fast ripgrep-based search across workspace.
7. `glob`: File pattern matching.
8. `todo`: Task management tool maintaining structured checklists.
- Verification: Test suite for each tool in separate `tool_name_tests.rs` files.

## Phase 3: LLM Provider Client (`mahcode-provider`)
- Unified interface for multi-model interactions:
  - Anthropic (Claude 3.5 Sonnet, Haiku, Opus) with tool use & streaming.
  - OpenAI (GPT-4o, o1, o3-mini) with tool use & streaming.
  - OpenRouter / Gemini providers.
- Server-Sent Events (SSE) streaming accumulator returning tokens, reasoning chunks, and parsed tool calls.
- Verification: Mock SSE stream tests for all providers.

## Phase 4: Agent Runner & Subagent Engine (`mahcode-agent`)
- `SessionRunner` loop:
  1. Assemble context (system prompt, instruction files, history, active tools).
  2. Invoke model provider via streaming client.
  3. Stream tokens to event bus.
  4. If tool calls are generated: validate and execute tools concurrently or sequentially.
  5. Append tool results to session history.
  6. Check termination condition (max steps, assistant final response, or question asked).
- `subagent` tool:
  - Parses agent profiles from YAML frontmatter in `~/.config/mahcode/agents/*.md` and `.mahcode/agents/*.md`.
  - Spawns isolated child `Session` instances.
  - Supports foreground mode (synchronously returns final output to caller) and background mode (async job that pushes completion event to parent inbox).
- OpenCode-Style Context Compaction:
  - Buffer-based auto-compaction and overflow triggers.
  - Precomputation worker at 85% context ceiling.
  - Structured `<conversation-checkpoint>` (Objective, Requirements, Decisions, Work State, Important Context).
  - Preservation of verbatim recent message tail (`keep`).

## Phase 5: Daemon Server, Storage & MCP Debugger (`mahcode-server`)
- SQLite Persistence Engine:
  - Central `~/.local/share/mahcode/mahcode.db` with WAL mode.
  - Tables: `projects`, `sessions` (with `parent_session_id` subagent tree), `messages`, `tool_calls`.
- Axum-based local HTTP & WebSocket/SSE server:
  - Session management endpoints (create, list, get history, send message).
  - Real-time WebSocket streaming of agent execution events, token deltas, and tool lifecycle.
  - Multi-client capability (allows CLI, Web UI, and TUI to attach simultaneously).
  - Background daemon lifecycle (PID file, healthcheck endpoint, graceful shutdown).
  - Static asset serving (`rust-embed`) to serve the built Web UI at `http://localhost:4040`.
- Embedded MCP (Model Context Protocol) Server:
  - Expose `/mcp` (SSE) and CLI `mahcode mcp` (stdio).
  - Provide debugging resources (`mahcode://sessions`, `mahcode://transcript`) and debugging tools (`debug_inspect_session`, `debug_inject_message`, `debug_cancel_subagent`).

## Phase 6: High-Fidelity Web UI (`frontend/`)
- Modern React + TypeScript + Tailwind CSS workspace:
  - Clean OpenCode-inspired typography, subtle borders, and precise paddings.
  - Streaming markdown rendering with syntax highlighting and KaTeX LaTeX support.
  - Collapsible tool invocation cards showing execution arguments and streaming output.
  - Real-time status indicators (model badge, token counter, latency metrics).
- Subagent Inspector Drawer:
  - Side panel opening on subagent click.
  - Displays real-time child session logs and tool actions in **view-only** mode (no direct input).
- Interactive Modals:
  - Interactive multi-choice modal for the `question` tool.
  - Model selection modal with provider filtering.

## Phase 7: Terminal TUI Client (`mahcode-tui`)
- Built on `ratatui` and `crossterm`, connecting as a client over the daemon's WebSocket API.
- Ported terminal markdown rendering (salvaged and modularized from `jcode-tui-markdown`).
- Terminal-native split panes for subagent inspection and keyboard-driven navigation.

## Phase 8: CLI Integration, Daemon Auto-Spawn & Packaging (`mahcode-cli`)
- CLI command line interface (`mahcode`, flags: `--model`, `--continue`, `--agent`, `run`, `serve`, `web`).
- Daemon auto-spawn: Checks if server is running; if not, outputs `Launching mahcode daemon...`, starts the process, and automatically opens the Web UI (or connects TUI).
- Context auto-discovery (`AGENTS.md` upward walk).
- End-to-end integration test suite and packaging.
