# Task: Implement Unit 5.6 — Daemon Lifecycle & Static Web UI Serving

## Objective
Implement daemon process lifecycle (PID file management, graceful shutdown, health checks) in `crates/mahcode-server/src/daemon.rs` and static Web UI asset serving with SPA fallback in `crates/mahcode-server/src/assets.rs`, complete with their sibling tests (`daemon_tests.rs`, `assets_tests.rs`).

## Scope of Work

1. **Assets & SPA Fallback (`crates/mahcode-server/src/assets.rs`):**
   - Use `rust-embed` to embed frontend static files if present, with fallback HTML if empty.
   - `static_handler(uri: axum::http::Uri) -> axum::response::Response`:
     - Checks uri path (e.g. `/assets/index.js`, `/favicon.ico`).
     - Detects MIME type from file extension (HTML, JS, CSS, PNG, SVG, JSON).
     - If path exists in embedded assets, returns bytes with correct `Content-Type`.
     - If path not found (e.g. client router paths `/sessions/123`), returns embedded `index.html` (SPA fallback).
     - If no assets embedded, returns default HTML status page: `<html><body><h1>mahcode daemon running</h1><p>Web UI bundle not built yet.</p></body></html>` with 200 OK.
   - Add fallback handler to `build_router` in `routes.rs` so any non-`/api` request is routed to `static_handler`.

2. **Daemon Lifecycle & PID File (`crates/mahcode-server/src/daemon.rs`):**
   - `PidFile`:
     - Fields: `path: PathBuf`, `pid: u32`
     - `acquire(path: impl AsRef<Path>) -> Result<Self, ServerError>`:
       - Reads existing file at `path` if present.
       - Checks if recorded PID is actively running. On Unix, checks if process is alive (e.g. via `libc` or `std::process::Command` or nix/kill 0 check). If alive and not current process, returns `ServerError::AlreadyRunning(pid)`.
       - If stale or file doesn't exist, writes current PID (`std::process::id()`).
       - Implements `Drop` to automatically remove `path` when `PidFile` falls out of scope.
   - `DaemonConfig`:
     - `host: String` (default `"127.0.0.1"`)
     - `port: u16` (default `4040`)
     - `pid_file: PathBuf`
     - `db_path: PathBuf`
     - `transcripts_dir: PathBuf`
   - `start_server(config: DaemonConfig, shutdown_rx: Option<tokio::sync::oneshot::Receiver<()>>) -> Result<(), ServerError>`:
     - Acquires `PidFile`.
     - Initializes `Database` at `config.db_path`.
     - Initializes `TranscriptManager` at `config.transcripts_dir`.
     - Builds `AppState` and router.
     - Binds `tokio::net::TcpListener` to `{host}:{port}`.
     - Runs `axum::serve(listener, router)` with graceful shutdown waiting on `shutdown_rx` or SIGINT/SIGTERM.

3. **Sibling Test Files:**
   - `crates/mahcode-server/src/assets_tests.rs`:
     - Test `static_handler` returns 200 OK HTML for root `/`.
     - Test `static_handler` returns 200 OK for SPA fallback route (e.g. `/sessions/abc-123`).
     - Test non-API route served via `build_router`.
   - `crates/mahcode-server/src/daemon_tests.rs`:
     - Test `PidFile::acquire` writes current PID to file.
     - Test `PidFile` cleanup on drop.
     - Test `PidFile::acquire` detects already running active PID and returns error.
     - Test `PidFile::acquire` overwrites stale dead PID.

4. **Crate Root Integration (`crates/mahcode-server/src/lib.rs`):**
   - `pub mod assets;`
   - `pub mod daemon;`
   - Re-exports: `DaemonConfig`, `PidFile`, `start_server`.
   - `#[cfg(test)] mod assets_tests;`
   - `#[cfg(test)] mod daemon_tests;`

5. **Ground Rules:**
   - Pure Rust (2024 edition).
   - Target 200–500 lines per file; hard cap 1,000 lines.
   - Sibling test files `assets_tests.rs`, `daemon_tests.rs`.
   - All workspace gates pass: `cargo check --workspace`, `cargo test --workspace`, `cargo clippy --workspace --all-targets -- -D warnings`.
