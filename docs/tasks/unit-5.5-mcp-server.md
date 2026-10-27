# Task: Implement Unit 5.5 — Embedded Model Context Protocol (MCP) Server

## Objective
Implement the embedded Model Context Protocol (MCP) server in `crates/mahcode-server/src/mcp.rs` with its sibling tests in `crates/mahcode-server/src/mcp_tests.rs`. This exposes standard MCP resources (`mahcode://sessions`, `mahcode://transcript/{id}`, `mahcode://overseer/runs`) and debugging tools (`debug_inspect_session`, `debug_inspect_overseer`, `debug_inject_message`, `debug_cancel_subagent`) via JSON-RPC 2.0 at `POST /api/mcp`.

## Scope of Work

1. **Protocol Implementation (`crates/mahcode-server/src/mcp.rs`):**
   - JSON-RPC 2.0 models:
     - `JsonRpcRequest { jsonrpc: "2.0", id: Option<Value>, method: String, params: Option<Value> }`
     - `JsonRpcResponse { jsonrpc: "2.0", id: Option<Value>, result: Option<Value>, error: Option<JsonRpcError> }`
     - `JsonRpcError { code: i64, message: String, data: Option<Value> }`
   - MCP Handler: `handle_mcp_request(state: &AppState, request: JsonRpcRequest) -> JsonRpcResponse`:
     - Method `"initialize"`: returns `{ protocolVersion: "2024-11-05", capabilities: { resources: {}, tools: {} }, serverInfo: { name: "mahcode-mcp", version: "0.1.0" } }`
     - Method `"ping"`: returns `{}`
     - Method `"resources/list"`: lists resources:
       - `mahcode://sessions` (MIME: `application/json`)
       - `mahcode://transcript/{session_id}` (MIME: `application/x-jsonlines`)
       - `mahcode://overseer/runs` (MIME: `application/json`)
     - Method `"resources/read"`:
       - URI `mahcode://sessions`: reads sessions from DB and returns JSON text.
       - URI `mahcode://transcript/{id}`: reads JSONL transcript via `TranscriptManager`.
       - URI `mahcode://overseer/runs`: reads overseer runs from DB and returns JSON text.
     - Method `"tools/list"`: lists debugging tools:
       - `debug_inspect_session` (inputSchema: `session_id` string, `limit` optional number)
       - `debug_inspect_overseer` (inputSchema: `session_id` optional string, `limit` optional number)
       - `debug_inject_message` (inputSchema: `session_id` string, `content` string, `role` optional string)
       - `debug_cancel_subagent` (inputSchema: `session_id` string)
     - Method `"tools/call"`:
       - `debug_inspect_session`: fetches session metadata and message history from DB.
       - `debug_inspect_overseer`: fetches overseer runs from DB.
       - `debug_inject_message`: inserts user/system message into DB and appends to transcript.
       - `debug_cancel_subagent`: looks up `CancellationToken` in `active_cancellations` and cancels it.
     - Unknown method -> error code `-32601` (Method not found).
   - HTTP Handler: `mcp_handler(State(state): State<AppState>, Json(req): Json<JsonRpcRequest>) -> Json<JsonRpcResponse>`
   - Route Integration: Mount `POST /api/mcp` in `build_router` in `routes.rs`.

2. **Sibling Test File (`crates/mahcode-server/src/mcp_tests.rs`):**
   - Test JSON-RPC `initialize` handshake.
   - Test `ping` method.
   - Test `resources/list` returns all defined URIs.
   - Test `resources/read` for `mahcode://sessions` and `mahcode://overseer/runs`.
   - Test `tools/list` returns all 4 debug tools with valid schema definitions.
   - Test `tools/call` for `debug_inspect_session`.
   - Test `tools/call` for `debug_inspect_overseer`.
   - Test `tools/call` for `debug_inject_message` persists message to DB.
   - Test `tools/call` for `debug_cancel_subagent` cancels active token.
   - Test error response on invalid method and invalid arguments.

3. **Crate Root Integration (`crates/mahcode-server/src/lib.rs`):**
   - `pub mod mcp;`
   - Re-exports: `handle_mcp_request`, `mcp_handler`, `JsonRpcRequest`, `JsonRpcResponse`.
   - `#[cfg(test)] mod mcp_tests;`

4. **Ground Rules:**
   - Pure Rust (2024 edition).
   - Hard cap 1,000 lines per file; target 300–600 lines.
   - Sibling test file `mcp_tests.rs`.
   - All workspace gates pass: `cargo check --workspace`, `cargo test --workspace`, `cargo clippy --workspace --all-targets -- -D warnings`.
