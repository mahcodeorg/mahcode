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
  - `SessionId`, `MessageId`, `Session`, `Message` (with `thinking: Option<String>` & `token_usage: Option<TokenUsage>`), `Role`, `ToolCall`, `ToolResult`.
  - Event Bus: Async pub/sub (`tokio::sync::broadcast`) for decoupling engine from Web UI / TUI.
  - Streaming Events: `SystemEvent` covering `ThinkingDelta`, `TokenDelta`, `ToolStarted`, `ToolCompleted`, `StepProgress`, `SubagentSpawned`, `SubagentCompleted`, `SessionCreated`, `SessionStatusChanged`, `ErrorOccurred`.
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
  - Anthropic (Claude 3.7 Sonnet thinking mode, 3.5 Sonnet, Haiku, Opus) with tool use & streaming.
  - OpenAI (GPT-4o, o1, o3-mini) with reasoning content streaming & tool calls.
  - OpenRouter / Gemini providers (Flash Thinking, Pro).
- Multi-channel Server-Sent Events (SSE) streaming accumulator:
  - Demuxes real-time `ThinkingChunk`, `ContentChunk`, `ToolCallChunk`, and `UsageChunk`.
  - Emits normalized stream deltas to the event bus.
- Verification: Mock SSE stream tests for all providers including thinking and reasoning traces.

## Phase 4: Agent Runner & Subagent Engine (`mahcode-agent`)
- `SessionRunner` loop:
  1. Assemble context (system prompt, instruction files, history, active tools).
  2. Invoke model provider via streaming client.
  3. Stream thinking reasoning tokens (`ThinkingDelta`) and assistant response tokens (`TokenDelta`) to event bus.
  4. If tool calls are generated: validate and execute tools concurrently or sequentially.
  5. Append tool results to session history.
  6. Emit step progress and token usage metrics.
  7. Check termination condition (max steps, assistant final response, or question asked).
- `subagent` tool:
  - Parses agent profiles from YAML frontmatter in `~/.config/mahcode/agents/*.md` and `.mahcode/agents/*.md`.
  - Spawns isolated child `Session` instances.
  - Supports foreground mode (synchronously returns final output to caller) and background mode (async job that pushes completion event to parent inbox).
- Unopinionated Overseer Engine (`.mahcode/overseer/`):
  - Ephemeral, parallel execution via Tokio background tasks triggered by message threshold, interval timer, or runner lifecycle events (`onstop`, post-compaction).
  - Powered strictly by standard `AsyncTool` implementations (`send_message`, `compact`, `interrupt`, `inspect_session`, `terminate`).
  - `watcher.md`: Periodic message/time drift supervisor emitting interventions (`interrupt`, `send_message`, `compact`).
  - `onstop.md`: Stall, error, and idle recovery ("poke" the manager to keep working; fires post-compaction).
  - `compact.md`: Custom compaction guidelines and threshold rules.
  - Full Execution Debuggability & Tracing:
    - Structured telemetry captured for every evaluation: trigger reason, message snapshot, thinking trace, model output, tools called, execution time, and outcome.
    - Emits typed events on `EventBus`: `OverseerRunStarted`, `OverseerRunCompleted`, `OverseerActionTaken`.
  - `/overseer` centered modal with toggles (default disabled) and automatic file scaffolding on enable.
- OpenCode-Style Context Compaction & Slash Commands:
  - Buffer-based auto-compaction and overflow triggers.
  - Manual `/compact` invocation to force checkpoint generation on demand.
  - `/summary` command for structured session progress synopsis.
  - Precomputation worker at 85% context ceiling.
  - Structured `<conversation-checkpoint>` (Objective, Requirements, Decisions, Work State, Important Context).
  - Preservation of verbatim recent message tail (`keep`).
  - Double ESC cancellation: 1st ESC prompts confirmation (`Press ESC again to abort`), 2nd ESC cancels main session + all active child subagents, coloring them red (`Interrupted`) with resume capability.

## Phase 5: Daemon Server, Storage & MCP Debugger (`mahcode-server`)
- SQLite Persistence Engine:
  - Central `~/.local/share/mahcode/mahcode.db` with WAL mode.
  - Tables: `projects`, `sessions` (with `parent_session_id` subagent tree), `messages` (persisting content & thinking CoT), `tool_calls`, `overseer_runs` (id, session_id, recipe, trigger, message_count, thinking, action_taken, tool_calls, duration_ms, created_at).
- Structured Transcript Logging:
  - Append-only JSONL transcripts (`~/.local/share/mahcode/transcripts/<session_id>.jsonl`) capturing raw step trajectories (prompts, thinking trace, tool arguments, outputs, execution time, token metrics).
  - Dedicated Overseer run logs (`~/.local/share/mahcode/transcripts/<session_id>.overseer.jsonl`).
- Axum-based local HTTP & WebSocket/SSE server:
  - Session management endpoints (create, list, get history, send message).
  - Overseer endpoints: `GET /api/sessions/:id/overseer/runs` and real-time streaming of overseer runs and evaluations.
  - Real-time WebSocket streaming of agent execution events, thinking deltas, token deltas, and tool lifecycle.
  - Multi-client capability (allows CLI, Web UI, and TUI to attach simultaneously).
  - Background daemon lifecycle (PID file, healthcheck endpoint, graceful shutdown).
  - Static asset serving (`rust-embed`) to serve the built Web UI at `http://localhost:4040`.
- Embedded MCP (Model Context Protocol) Server:
  - Expose `/mcp` (SSE) and CLI `mahcode mcp` (stdio).
  - Provide debugging resources (`mahcode://sessions`, `mahcode://transcript`, `mahcode://overseer/runs`) and debugging tools (`debug_inspect_session`, `debug_inspect_overseer`, `debug_inject_message`, `debug_cancel_subagent`).

## Phase 6: High-Fidelity Web UI (`frontend/`)
- Modern React + TypeScript + Vite + Tailwind CSS workspace:
  - Clean OpenCode-inspired typography, subtle 1px borders, and pure terminal aesthetic.
  - **Inline Main Chat Stream:**
    - Tool calls and bash executions render strictly inline in the main chat (e.g. `$ <command>`, stdout/stderr, and `(N earlier lines)` collapsible logs).
    - Collapsible Thinking Accordion: live animated thinking spinner with elapsed timer (`Thinking... (4.2s)`), collapses to `Thought for 6s` when finished with expandable full CoT trace.
    - Streaming markdown rendering with syntax highlighting and KaTeX LaTeX support.
    - Collapsible tool invocation cards showing arguments, syntax-highlighted code previews, diffs, and streaming terminal output.
    - Real-time status indicators (model badge, token counter, cache metrics, latency, cost).
  - **Right-Hand Sidebar (Telemetry & Management Only):**
    - High-level running subagents panel (active badges, timers, inspect triggers — zero raw tool/bash clutter).
    - Session context usage meter (`tokens, % used`).
    - Connected MCP servers live status list.
- Subagent Inspector Drawer:
  - Side panel opening on subagent click.
  - Displays real-time child session logs, thinking traces, and tool actions in **view-only** mode (no direct input).
- Overseer Inspector Drawer & UI Status:
  - Top header telemetry pill: `Overseer: Active (last run 2m ago — OK)` or pulse animation during evaluation.
  - Dedicated Overseer Drawer (viewable via clicking header pill or `/overseer logs`):
    - Chronological timeline of all evaluation runs with timestamps and recipe badges (`watcher`, `onstop`, `compact`).
    - Collapsible details per run: trigger reason, snapshot slice evaluated, full thinking trace, model output, and any tool calls executed.
    - Inline Main Chat Styling: If Overseer injects a message (`send_message`), it renders with a distinct amber badge (`[Overseer: onstop poke]`) and a `[Inspect Run]` button opening the exact evaluation trace in the drawer.
- Interactive Modals:
  - Interactive multi-choice modal for the `question` tool.
- Centered Command Modals (Matching OpenCode Terminal Aesthetic):
  - Model Picker Modal (`/models`): Centered modal with search filter, grouped by `Recent` and providers, cyan selected highlight, tags (`Free`, context), active model cyan dot (`●`), shortcuts `ctrl+a` (connect integration), `ctrl+f` (favorite).
  - Sessions Switcher Modal (`/sessions`): Centered modal with search filter, date grouping (`Today`, `Yesterday`), project directory badges, toggle for all projects vs current project (`ctrl+a`), rename session (`ctrl+r`), delete session (`ctrl+d`).
- Interactive Slash Commands & Cancellation:
  - `/models`, `/sessions`, `/summary`, `/compact`, `/clear`, `/help`.
  - Double `ESC` abort: 1st ESC shows `Press ESC again to abort`, 2nd ESC cancels execution and running subagents, showing red `Interrupted` status with one-click `Resume` capability.

## Phase 7: Terminal TUI Client (`mahcode-tui`)
- Built on `ratatui` and `crossterm`, connecting as a client over the daemon's WebSocket API.
- Ported terminal markdown rendering (salvaged and modularized from `jcode-tui-markdown`).
- TUI Collapsible Thinking drawer & tool cards with Syntect syntax highlighting.
- Terminal-native split panes for subagent inspection and keyboard-driven navigation.

## Phase 8: CLI Integration, Daemon Auto-Spawn & Packaging (`mahcode-cli`)
- CLI command line interface (`mahcode`, flags: `--model`, `--continue`, `--agent`, `run`, `serve`, `web`).
- Daemon auto-spawn: Checks if server is running; if not, outputs `Launching mahcode daemon...`, starts the process, and automatically opens the Web UI (or connects TUI).
- Context auto-discovery (`AGENTS.md` upward walk).
- End-to-end integration test suite and packaging.
