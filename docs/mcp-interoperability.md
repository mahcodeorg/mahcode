# MCP Server Interoperability

Mahcode discovers MCP servers registered in Codex, OpenCode, and Claude Code when it starts an agent turn. Discovered tools are available to the manager and child agents under namespaced names such as `mcp__server__tool` (loaded on demand, see below). Use the built-in `mcp_status` tool to see which registrations connected or why one was skipped.

## Built-in mahcode tools (native sessions)

Sessions on an API provider have mahcode's own tools built in, as `mcp__local-mahcode__<tool>`. No MCP configuration is needed. They are the catalog and handlers of `POST /api/mcp` (table below), run in process with the calling session as caller: no subprocess, no HTTP, and a waiting call does not block others. Cancelling the turn stops it.

- **Left out:** `permission_prompt` (the permission broker for external CLIs) and `debug_inspect_session`, `debug_inject_message`, `debug_cancel_subagent` (operator debugging). `memory_search` / `memory_remember` follow the "expose memory to agents" setting.
- **Caller defaults:** `create_automation` defaults `project_id` to the current project, `create_session` without `directory` or `parent_session_id` targets it too, and memory calls are scoped to the current session.
- **Guards:** sessions produced by an automation, and subagents, cannot create, change, delete or run automations; automation-produced sessions cannot call `memory_remember`. In the `ask` permission mode each automation change asks for approval; other modes do not prompt. A session created this way keeps its creator's automation origin and a stricter permission mode.
- **Subagents** get the built-in tools only when your MCP configuration has an enabled entry for this daemon (which is when they had them before).
- **Imported entries for this daemon** are ignored: `mahcode mcp serve` without `--relay` that reaches this daemon's port and data directory, or an HTTP entry with its loopback `/api/mcp` URL. Relay entries and other mahcode daemons stay; one of those named `local-mahcode` is exposed as `local-mahcode-external`.
- **Former native tools:** `automations` is replaced by the automation tools; `memory` only keeps `list` and `forget` alongside `memory_search` / `memory_remember`. Agent profiles that name `automations` or `memory` still get the matching tools.

`mcp_status` and `GET /api/sessions/{id}/mcp` show `local-mahcode` as `built in` and connected.

## Project Bots never wait

A Project Bot is woken in its chat when a session it created finishes, fails, is stopped or needs input, so it is given no way to block (`bot_catalog.rs`, applied to the native tools and to `tools/list`):

- `wait_for_session` and `wait_idle` are not listed, and `send_message` has no `wait`, `stream`, `include_thinking` or `timeout_*`. Built-in agent tools (`spawn_agent`, `subagent`, `agents`, child-session controls) are not registered.
- A bot that calls a wait tool or passes `wait` anyway (old history, a cached list) gets an immediate answer. On a session it does not own this registers a one-time wake (`bot_wakes` table). Two bots cannot watch each other.
- `create_session` from a bot without `parent_session_id` makes the bot the owner; `hidden` and TTL keep their defaults.
- A wake the bot cannot take (stopped, or asking the user a question) is kept and delivered later. A daemon restart turns watches and interrupted workers into kept wakes.
- The caller is known natively, and for external CLIs from `MAHCODE_SESSION_ID`, which the daemon sets on a bot's CLI and `mahcode mcp serve` sends as `X-Mahcode-Session-Id`. Claude Code and Antigravity pass it to their MCP servers. Codex filters the environment of MCP servers, so a Codex bot is likely treated as an unknown caller: it sees the shared list and its wait calls block.

Every other caller keeps the wait tools.

## On-demand tool loading (native sessions)

A request carries full schemas only for the core tools. Everything else is listed by name under "More tools" in the system prompt and reached through `tool_search` and `tool_call`. External CLI sessions are not affected.

- **Always loaded** (`ALWAYS_LOADED` in `mahcode-agent/src/on_demand.rs`): `read`, `write`, `edit`, `patch`, `shell`, `process_*`, `glob`, `grep`, `todo`, `question`, `skill`, `agents`, `spawn_agent`, `web_search`, `web_fetch`, and mahcode's `create_session`, `send_message`, `get_models`, `create_automation`, `list_automations`, `memory_search`, `memory_remember`. The last group has shorter wording than the shared catalog (`native_mcp_brief.rs`).
- **Deferred:** all other mahcode tools, every external MCP tool, browser tools, child-session controls, `subagent`, `memory`, `mcp_status`, `web_crawl`, `web_screenshot`. Under 6,000 characters of deferrable schemas, they are sent directly instead.
- **`tool_search`:** keywords (typo-tolerant, over names and descriptions), `select:name1,name2`, or `server:<name>`.
- **Calls** are resolved to the real tool before anything sees them, so permission prompts, profile allow/deny lists, guards, transcripts and tool cards show the real name. Calling a deferred tool directly by name works too. Arguments that do not fit return the schema.
- **Live catalog:** `tool_search` re-reads the configuration and re-lists every external server; `tool_call` picks up configuration changes and `notifications/tools/list_changed`; a miss or failure re-reads once (rate-limited). Added, changed and removed tools and servers therefore apply within the running turn, with the same trust and profile rules. The name list in the system prompt updates at the next turn.
- **Prompt cache:** the tool array and name list are identical between requests while the catalog is unchanged. The list is capped at 3,000 characters; past that, the largest servers are shown as a tool count.
- `mcp_status` shows the servers as of the start of the turn.

`mahcode mcp serve` (used by external CLIs) declares no `listChanged` capability and sends no `tools/list_changed`, so a CLI keeps the catalog it listed until it lists again.

## Configuration sources

- **Codex:** project `.codex/config.toml` and `$CODEX_HOME/config.toml` (or `~/.codex/config.toml`)
- **OpenCode:** project `opencode.json` / `opencode.jsonc` and `.opencode/opencode.json[c]`; global files under `OPENCODE_CONFIG_DIR`, `XDG_CONFIG_HOME/opencode`, `~/.config/opencode`, or `~/.opencode`; `OPENCODE_CONFIG` is also read
- **Claude Code:** project `.mcp.json`, user `~/.claude.json`, and user-configured project entries in `~/.claude.json`

Project-local MCP declarations are disabled until the user trusts that exact project root. From the project directory, run:

```sh
mahcode mcp trust
```

Revoke access with `mahcode mcp untrust`. Trust decisions are stored in `trusted-mcp-projects.json` under the user's Mahcode config directory (`$XDG_CONFIG_HOME/mahcode` or `~/.config/mahcode`) and are keyed by canonical project path. Global user-owned registrations remain available without a project trust entry. Untrusted project entries do not shadow global entries.

## Transport support and limits

Local stdio servers and remote Streamable HTTP servers are supported. Stdio commands are launched as a program plus argument list, without shell evaluation. HTTP sessions reuse the negotiated MCP protocol version and session identifier. Credentials are resolved from configured environment references and omitted from status output.

## Inbound MCP Server (Controlling Mahcode via MCP)

In addition to consuming external MCP servers, **Mahcode provides first-class native MCP server support** right on start of the server. Other AI coding agents (Antigravity, Claude Code, Codex, or custom scripts) can connect to Mahcode as an MCP server to manage sessions, fuzzy-search conversation logs, stream prompts, and register models without editing configuration files directly.

### Connecting to Mahcode's MCP Server

1. **Stdio Mode (for Antigravity, Claude Code, Codex):**
   Add `mahcode` to your agent's MCP configuration (`.mcp.json` or config file):
   ```json
   {
     "mcpServers": {
       "mahcode": {
         "command": "mahcode",
         "args": ["mcp", "serve"]
       }
     }
   }
   ```
   Or using the `mc` alias:
   ```json
   {
     "mcpServers": {
       "mahcode": {
         "command": "mc",
         "args": ["mcp", "serve"]
       }
     }
   }
   ```

2. **HTTP JSON-RPC 2.0 Mode:**
   When the daemon is running (`mahcode serve`, default `http://127.0.0.1:4040`), POST JSON-RPC 2.0 messages directly:
   ```http
   POST http://127.0.0.1:4040/api/mcp
   Content-Type: application/json
   ```

### First-Class MCP Tools

| Tool | Parameters | Description |
|---|---|---|
| `search_sessions` | `query` (string), `directory` (string), `status` (string), `parent_only` (bool), `subagents_only` (bool), `parent_session_id` (string), `order_by` ("created_at" \| "updated_at" \| "title"), `ascending` (bool), `limit` (number, default 20), `offset` (number) | Search and filter sessions with fuzzy search, workspace directory filtering, subagent vs parent session filtering, sorting, and pagination. |
| `get_session_logs` | `session_id` (string, required), `query` (string), `around_index` (number), `context_window` (number, default 10), `role` ("user" \| "assistant" \| "system" \| "tool"), `order` ("desc" \| "asc", default "desc"), `limit` (number, default 20), `offset` (number), `include_thinking` (bool, default false) | Paginated inspection of session messages, tool executions, and chronological message index offsets. Supports case-insensitive fuzzy search (`query`), context exploration around a match (`around_index`), and omits verbose thinking blocks by default to conserve tokens. |
| `create_session` | `directory` (string), `title` (string), `model` (string; effort after `#`, e.g. `claude-code/sonnet#medium`), `agent` (string), `ttl_seconds` (integer, 300–7776000), `browser` (object: `{ pid?, browser_pid?, user_data_dir? }`) | Create a new session in a specified workspace directory. With `ttl_seconds`, the session (and its subagents) is deleted after that many seconds of inactivity; see [Session TTL](#session-ttl-auto-delete). With `browser`, externally pins the session to one connected Chromium instance before the first turn (when compiled with `--features browser`); see [browser guide](guides/browser.md#pinning-a-session-to-a-specific-browser). |
| `list_browsers` | *(none)* | *(Requires `--features browser`)* List Chromium instances connected to the daemon (`name`, `version`, `extension_version`, host `pid`, Chrome `browser_pid`, and `user_data_dir` when set). |
| `pin_browser` | `session_id` (string, required), `pid` (integer), `browser_pid` (integer), `user_data_dir` (string) | *(Requires `--features browser`)* Externally pin a session to one connected browser (at least one selector required). Prevents `browser_select` overrides and fails closed if the pinned browser disconnects. |
| `set_session_ttl` | `session_id` (string, required), `ttl_seconds` (integer 300–7776000, or `null`; required) | Change or clear the inactivity TTL of a top-level session. `null` keeps the session forever. Unknown sessions and subagent sessions are rejected. |
| `send_message` | `session_id` (string, required), `content` (string, required), `model` (string), `mode` ("auto" \| "steer" \| "queue", default "auto"), `wait` (bool, default false), `timeout_seconds` (number, default 60, max 600), `timeout_ms` (number, default 60000, max 600000) | Send a prompt or user instruction. An idle session starts a turn. A busy session gets the message injected into its **running** turn (seen at the next step boundary), not queued behind it; see [Sending to a busy session](#sending-to-a-busy-session). The result carries `message_id` and `delivery` (`"steered"`, `"started"` or `"queued"`). When `wait: true`, waits for the session to go idle via event bus notifications (for a steered message: the turn that received it). |
| `wait_for_session` | `session_id` (string, required), `timeout_seconds` (number, default 60, max 600), `timeout_ms` (number, default 60000, max 600000) | Wait for a session turn to finish processing without polling loops. Not offered to Project Bots (see [Project Bots never wait](#project-bots-never-wait)). Subscribes to internal event notifications and immediately returns final execution status, `processing: false`, `timed_out` flag, the latest assistant response message (`latest_result`), and `error` (the failure text from `ErrorOccurred`, e.g. a provider 429 / quota message, when `status` is `"failed"`; `null` otherwise). The REST endpoint `GET /api/v1/sessions/{id}/wait` includes the same `error` field. |
| `wait_idle` | `session_id` (string, required), `timeout_seconds` (number, default 60, max 600), `timeout_ms` (number) | Alias for `wait_for_session`. |
| `get_session_status` | `session_id` (string, required) | One-shot snapshot of status, active subagents, pending question, `latest_result`, and `error` (when failed). Not for waiting: use `wait_for_session` (one long call, re-call on `timed_out`) instead of polling this. |
| `list_automations` | `project_id` (string) | List automations (scheduled prompts that start a new session in a project) with `schedule_description`, `next_run_at` and `last_run`. |
| `get_automation` | `id` (string, required) | One automation plus its 20 most recent runs (`recent_runs`). |
| `create_automation` | `name`, `project_id`, `prompt`, `schedule` (required); `enabled`, `model`, `agent`, `session_ttl_seconds` (300–7776000), `overlap` ("skip" \| "allow"), `catch_up` ("skip" \| "run_once") | Create an automation. `schedule` is `{"type":"cron","expr","timezone"?}`, `{"type":"interval","every_seconds"≥300,"start_at"?}` or `{"type":"once","at"}`; cron/interval also accept `active_from`/`active_until`. See [automations guide](guides/automations.md). |
| `update_automation` | `id` (required) + any create field (`null` clears `model`/`agent`/`session_ttl_seconds`) | Partial update; changing the schedule or re-enabling recomputes `next_run_at`. |
| `delete_automation` | `id` (string, required) | Delete an automation and its run history; produced sessions are kept. |
| `run_automation` | `id` (string, required) | Run now (`trigger: manual`); with `overlap: skip` and a busy previous run, a `skipped` run is recorded. |
| `preview_schedule` | `schedule` (object, required) | Validate a schedule; returns `valid`, `error`, English `description` and the next 5 runs. No writes. |
| `get_models` | `provider` (string) | List all configured and discovered models, active default model, and token context limits. |
| `register_model` | `model_id` (string), `name` (string), `context_window_tokens` (number), `set_as_default` (bool), `provider_name` (string), `base_url` (string), `api_key` (string) | Register a model or provider gateway in `~/.config/mahcode/config.toml` programmatically and trigger instant model discovery. |

### Sending to a busy session

`send_message` is built for orchestrators that correct an agent while it works:

- **`mode: "auto"` (default):** if the session has a running turn, the message is handed to it as a steer, exactly like the websocket `steer` command. The runner takes it at its next safe step boundary (after the current model response and its tool calls; it cancels neither), persists it once with the returned `message_id`, and continues the same turn with it. No separate turn runs afterwards. If the session is idle, a new turn starts.
- **Never lost:** if the running turn ends before reaching a step boundary (the steer is refused by its final drain), the message is started as a new turn with the same `message_id`.
- **Forcing a waiting message:** people can push it through with "Interrupt and send now" in a client (websocket `force_steer`). It cancels the running response or tools, keeps finished results and continues the same turn with every waiting message. There is deliberately no MCP parameter for it.
- **Stops win:** a steer is only accepted by a live turn. A turn whose cancellation fired refuses it, and a steer still waiting when `debug_cancel_subagent` / `POST /api/sessions/{id}/cancel` stops the session is discarded together with queued turns (it counts in `discarded_turns`). Neither clears the manual stop latch.
- **`mode: "steer"`:** only steer. Returns a tool error and sends nothing when no turn is running. Once handed to a running turn it behaves like `auto`.
- **`mode: "queue"`:** the previous behaviour: always a separate new turn, which waits for the running turn to release the session.
- **`delivery`:** `"steered"` (handed to the running turn), `"started"` (new turn started on an idle session) or `"queued"` (new turn waiting for another turn). Without `wait`, the call returns as soon as the steer is handed off, so it does not block until the next step boundary; with `wait: true` the reported `delivery` is the final one (a refused steer reports `"started"`/`"queued"`).

The HTTP `POST /api/v1/sessions/{id}/messages` endpoint is unchanged: it still answers `409` while the session is busy.

### Session TTL (auto-delete)

Sessions created by agents through MCP can clean themselves up.

- **Where it is set:** only through MCP: `create_session.ttl_seconds` or `set_session_ttl`. Sessions created through the HTTP API, the app or the TUI have no TTL and never expire. Existing sessions have no TTL either. The TTL is stored in `sessions.ttl_seconds` (nullable). It is read-only in API responses: session records include `ttl_seconds`, and `get_session_status` also returns `expires_at`.
- **Bounds:** at least 300 s (5 minutes) and at most 7,776,000 s (90 days). Out-of-range or non-integer values are rejected with a tool error. A TTL can only be set on a top-level session; subagent sessions are deleted together with their parent.
- **Inactivity:** a session's last activity is the newest timestamp anywhere in its tree. This covers the session and all of its descendant subagent sessions, using their `created_at`, `updated_at` and `status_changed_at`, plus their newest message and tool call. A session whose subagent is still producing output therefore does not expire. A session is expired when `now - last_activity > ttl_seconds`.
- **Sweeper:** a background task in the daemon runs about 2 minutes after startup, then every 30 minutes. Set `MAHCODE_SESSION_SWEEP_INTERVAL_SECS` to change the interval (minimum 60 s). Each sweep deletes every expired tree through the same path as `DELETE /api/v1/sessions/{id}`. That path removes transcript files, messages, tool calls, todo state and child-control handles, and broadcasts `SessionDeleted` for each session, descendants first. A tree is skipped and retried on the next sweep while it is busy: a turn lock is held, a session is `running`, a background reaction is pending, a cancellation token is registered, or a subagent runner is active. Deleted ids are logged at `info`; errors are logged per session and never stop the loop.

### MCP Resources

- `mahcode://sessions` — Read raw session list.
- `mahcode://transcript/{session_id}` — Read raw JSONL transcript steps for a session.

