# MCP Server Interoperability

Mahcode discovers MCP servers registered in Codex, OpenCode, and Claude Code when it starts an agent turn. Discovered tools are added to the manager and child-agent tool registries under namespaced names such as `mcp__codex__server__tool`. Use the built-in `mcp_status` tool to see which registrations connected or why one was skipped.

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
| `create_session` | `directory` (string), `title` (string), `model` (string), `agent` (string) | Create a new session in a specified workspace directory. |
| `send_message` | `session_id` (string, required), `content` (string, required), `model` (string), `wait` (bool, default false), `timeout_seconds` (number, default 60, max 600), `timeout_ms` (number, default 60000, max 600000) | Send a prompt or user instruction to trigger an agent turn. When `wait: true`, non-blockingly waits for turn completion via event bus notifications. |
| `wait_for_session` | `session_id` (string, required), `timeout_seconds` (number, default 60, max 600), `timeout_ms` (number, default 60000, max 600000) | Wait for a session turn to finish processing without polling loops. Subscribes to internal event notifications and immediately returns final execution status, `processing: false`, `timed_out` flag, and the latest assistant response message (`latest_result`). |
| `wait_idle` | `session_id` (string, required), `timeout_seconds` (number, default 60, max 600), `timeout_ms` (number) | Alias for `wait_for_session`. |
| `get_session_status` | `session_id` (string, required) | One-shot snapshot of status, active subagents, pending question, and latest result summary. Not for waiting: use `wait_for_session` (one long call, re-call on `timed_out`) instead of polling this. |
| `get_models` | `provider` (string) | List all configured and discovered models, active default model, and token context limits. |
| `register_model` | `model_id` (string), `name` (string), `context_window_tokens` (number), `set_as_default` (bool), `provider_name` (string), `base_url` (string), `api_key` (string) | Register a model or provider gateway in `~/.config/mahcode/config.toml` programmatically and trigger instant model discovery. |

### MCP Resources

- `mahcode://sessions` — Read raw session list.
- `mahcode://transcript/{session_id}` — Read raw JSONL transcript steps for a session.

