# Unit 7.3: WebSocket Client & Daemon Streaming Sync

## Objective
Implement `TuiWsClient` inside `crates/mahcode-tui` to connect to `mahcode-server`'s WebSocket endpoint (`ws://127.0.0.1:4040/api/ws`), multiplex incoming events (`SystemEvent`, `Pong`, `Subscribed`, `Error`), and provide a clean command interface for sending user messages, subscriptions, and cancellations.

## Files to Create/Modify
1. `crates/mahcode-tui/Cargo.toml`:
   - Add `tokio-tungstenite = { workspace = true }`
2. `crates/mahcode-tui/src/client.rs` & sibling `crates/mahcode-tui/src/client_tests.rs`:
   - Wire protocol types `WsCommand` (`#[serde(tag = "command", rename_all = "snake_case")]`) and `WsServerMessage` (`#[serde(tag = "kind", rename_all = "snake_case")]`) matching `mahcode-server` contracts.
   - `WsClientConfig` with `url`, `session_id`, `reconnect_interval`.
   - `TuiWsClient`:
     - Connects via `tokio_tungstenite::connect_async`.
     - Handles incoming frames, parses `WsServerMessage`, routes to an `mpsc::Sender<WsServerMessage>`.
     - Automatically subscribes to `session_id` upon successful connection if configured.
     - Outbound command channel through `TuiWsSender`.
     - Auto-reconnect on disconnect with configurable delay.
3. `crates/mahcode-tui/src/lib.rs` & sibling `crates/mahcode-tui/src/lib_tests.rs`:
   - Re-export `TuiWsClient`, `TuiWsSender`, `WsCommand`, `WsServerMessage`, `WsClientConfig`.
   - Add integration tests.

## Architecture & Code Limits
- Target: <= 350 lines per file (hard cap 1,000 lines).
- Unit tests in sibling `src/client_tests.rs` using a local in-memory or TCP mock WebSocket server.
- Pure Rust 2024 edition.
