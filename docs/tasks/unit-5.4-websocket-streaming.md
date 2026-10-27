# Task: Implement Unit 5.4 — WebSocket Event Multiplexer & Real-Time Streaming

## Objective
Implement real-time bidirectional WebSocket streaming in `crates/mahcode-server/src/ws.rs` with its sibling tests in `crates/mahcode-server/src/ws_tests.rs`. The WebSocket server subscribes to `EventBus` and forwards all real-time events (`ThinkingDelta`, `TokenDelta`, `StepProgress`, `ToolStarted`, `ToolCompleted`, `CompactionCompleted`, `OverseerRunCompleted`, `OverseerActionTaken`) to connected clients (Web UI, TUI, CLI), while accepting incoming client control commands (subscribe, ping, cancel, submit message).

## Scope of Work

1. **Implementation File:** `crates/mahcode-server/src/ws.rs`
   - WebSocket Messages:
     - `ClientCommand` (incoming from client):
       - `Ping` -> responds with `ServerEvent::Pong`
       - `Subscribe { session_id: Option<SessionId> }` -> filters events to specific session (or all if `None`)
       - `Cancel { session_id: SessionId }` -> signals cancellation token
       - `SendMessage { session_id: SessionId, content: String }` -> appends user message & awakens runner
     - `ServerMessage` (outgoing to client):
       - `Pong`
       - `Subscribed { session_id: Option<SessionId> }`
       - `Event(SystemEvent)`
       - `Error { message: String }`
   - Handler: `ws_handler(ws: WebSocketUpgrade, State(state): State<AppState>) -> impl IntoResponse`
     - Upgrades HTTP connection to WebSocket.
     - Spawns connection task:
       - Subscribes to `state.event_bus.subscribe()`.
       - Multiplexes two asynchronous streams via `tokio::select!`:
         1. Outgoing: reads `SystemEvent` from broadcast channel, filters by subscribed `session_id`, serializes to JSON text frame, and sends to client socket.
         2. Incoming: reads text frames from client socket, deserializes `ClientCommand`, and processes action.
   - Router Integration:
     - Add route `/api/ws` to `build_router` in `routes.rs`.

2. **Sibling Test File:** `crates/mahcode-server/src/ws_tests.rs`
   - Tests using ephemeral TCP listener (`127.0.0.1:0`) and `tokio-tungstenite`:
     - Test WebSocket connection upgrade and handshake.
     - Test client sends `Ping`, receives `Pong`.
     - Test event broadcast: publishing `SystemEvent::ThinkingDelta` on `EventBus` delivers JSON frame to client.
     - Test session subscription filtering: client subscribed to Session A ignores events for Session B.
     - Test cancel command: client sends `Cancel { session_id }`, which cancels active `CancellationToken` in `AppState`.

3. **Crate Root Integration:** `crates/mahcode-server/src/lib.rs`
   - `pub mod ws;`
   - Re-exports: `ws_handler`, `ClientCommand`, `ServerMessage`.
   - `#[cfg(test)] mod ws_tests;`

4. **Ground Rules:**
   - Pure Rust (2024 edition).
   - Hard cap 1,000 lines per file; target 300–500 lines.
   - Sibling test file `ws_tests.rs`.
   - All workspace gates pass: `cargo check --workspace`, `cargo test --workspace`, `cargo clippy --workspace --all-targets -- -D warnings`.
