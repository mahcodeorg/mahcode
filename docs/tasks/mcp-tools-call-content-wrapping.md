# Bug: MCP `tools/call` results are invisible to MCP clients (Claude Code)

**Status:** resolved · **Found:** 2026-11-14 · **Resolved:** 2026-11-14 · **Area:** `crates/mahcode-server/src/mcp.rs` (+ tool modules)

## Symptom

Every tool on the mahcode MCP server (remote `https://mahcode.example.com/api/mcp` and local
`http://127.0.0.1:4040/api/mcp`) appears to return **nothing** in Claude Code:

```
mcp__remote-mahcode__search_sessions      -> "(completed with no output)"
mcp__remote-mahcode__preview_schedule     -> "(completed with no output)"
mcp__remote-mahcode__list_automations     -> "(completed with no output)"
```

The server itself works. The same calls made as raw JSON-RPC over HTTP return correct data:

```json
{"jsonrpc":"2.0","id":1,"result":{"description":"Once on 2026-11-16 at 14:15 (Etc/UTC)","error":null,
 "next_runs":["2026-11-16T14:15:00.000Z"],"valid":true}}
```

The workaround so far has been calling the endpoint directly with the configured auth header. This bypasses
the MCP client, its permission prompts and its logging.

## Root cause

`handle_tools_call` returns each tool handler's domain JSON **directly as the JSON-RPC `result`**
(`mcp.rs` → `handle_mcp_request` → `ok_response(id, value)`).

The MCP spec (`2024-11-05`, the `PROTOCOL_VERSION` we advertise, and every later version) requires a
`tools/call` result to be a **`CallToolResult`**:

```json
{
  "content": [ { "type": "text", "text": "<payload>" } ],
  "isError": false
}
```

From spec `2025-06-18` onward, a result may also include `"structuredContent": { ... }`.

Clients render only `content[]`. Our result has no `content` key, so the client shows an empty result. The data
is dropped silently, without an error.

The other methods (`initialize`, `tools/list`, `resources/*`) are fine. Only `tools/call` is affected, and it
affects every tool:
- debug_*
- search_sessions, get_session_logs, create_session, send_message, wait_for_session/wait_idle, get_session_status
- get_models, register_model, set_session_ttl
- relay_* tools (`mcp_relay_tools.rs`)
- automation tools (`mcp_automation_tools.rs`)

## Fix (single choke point)

Wrap the result once, in `handle_tools_call` (or at the `"tools/call"` arm of `handle_mcp_request`). Leave the
individual handlers unchanged.

```rust
// mcp.rs — after the match in handle_tools_call
fn to_call_tool_result(value: Value) -> Value {
    let text = serde_json::to_string_pretty(&value).unwrap_or_else(|_| value.to_string());
    let mut out = serde_json::json!({
        "content": [ { "type": "text", "text": text } ],
        "isError": false,
    });
    if value.is_object() {
        out["structuredContent"] = value; // newer clients use this; older ones ignore it
    }
    out
}
```

Handle **tool-level errors** (unknown session, bad arguments that pass schema validation, upstream
failure) as a successful JSON-RPC response with `isError: true` and the message in `content`. That way the model
sees the error text:

```json
{ "content": [ { "type": "text", "text": "session not found: …" } ], "isError": true }
```

Keep JSON-RPC `error` responses only for protocol problems: an unknown method, missing `params`, or a missing
`name`. An unknown tool name can stay as a JSON-RPC `-32602` error, which the spec allows.

Optional: if we bump `PROTOCOL_VERSION` to `2025-06-18`, `tools/list` may also declare `outputSchema` per tool.
That isn't needed for the fix.

## Things to check while fixing

1. **Tests:** `mcp_tests.rs`, `mcp_automation_tools_tests.rs`, `session_ttl_tests.rs` and
   `mcp_client_tests.rs` may assert on the raw `result` shape. Update them to read `result.structuredContent`,
   or parse `result.content[0].text`. Add one test that asserts the `CallToolResult` shape (`content` is an
   array, `content[0].type == "text"`, `isError` is a bool) for a sample tool, plus one for the `isError: true` path.
2. **Our own MCP client** (`crates/mahcode-server/src/mcp_client/*`, `web_provider/client.rs`): if mahcode
   consumes its own server anywhere and reads the raw `result`, switch it to read `structuredContent`, falling
   back to parsing `content[0].text`. Reading external MCP servers already expects `content[]`.
3. **Callers that rely on the raw shape:** the `llm_trading` repo's scheduler/automation code, scripts and the
   web UI. Grep for direct `/api/mcp` callers. The web UI most likely uses the HTTP session API
   (`docs/session-api.md`), not MCP. Confirm that.
4. **`wait_for_session`/`wait_idle`:** long-running calls. Make sure the wrapping doesn't change timeout
   behaviour.

## Acceptance

- [x] In Claude Code, `mcp__remote-mahcode__preview_schedule {"type":"once","at":"2026-12-01T09:00:00Z"}`
  shows the description and next runs.
- [x] `search_sessions`, `list_automations` and `get_session_logs` show data for both `remote-mahcode` and `local-mahcode`.
- [x] A bad `session_id` shows the error text (`isError: true`), not an empty result.
- [x] `cargo check && cargo test && cargo clippy` pass. Deploy the remote with `deploy.sh` / helm.

## Context

Found while scheduling a one-off read-only automation from Claude Code. The automation was created via raw
JSON-RPC as a workaround: id `2aee44b9-3f62-4041-9ff3-b732e929f49b`, project `trading`, which records the OKX
order book at the 2026-11-16 open.
