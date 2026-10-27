# Unit 8.2: Daemon Auto-Spawn & Process Lifecycle Manager

## Objective
Implement daemon health checking, background process auto-spawning, and browser opening in `crates/mahcode-cli/src/daemon_mgr.rs`.

## Files to Create/Modify
1. `crates/mahcode-cli/src/daemon_mgr.rs` & sibling `crates/mahcode-cli/src/daemon_mgr_tests.rs`:
   - `check_daemon_health(host: &str, port: u16) -> Result<bool, CliError>`:
     - Issues a fast `GET http://{host}:{port}/api/health` (500ms timeout).
     - Returns `Ok(true)` if 200 OK with valid health json.
     - Returns `Ok(false)` on connection failure or timeout.
   - `ensure_daemon_running(config: &MahcodeConfig, timeout: Duration) -> Result<(), CliError>`:
     - If healthy: no-op, returns `Ok(())`.
     - If not: outputs status message, spawns current executable with `serve --port {port} --host {host}` as a detached child process, and polls health until responsive or timeout expires.
   - `open_browser(url: &str) -> Result<(), CliError>`:
     - Cross-platform URL opener (`open` on macOS, `xdg-open` on Linux, `cmd /c start` on Windows).
2. `crates/mahcode-cli/src/lib.rs` & sibling `crates/mahcode-cli/src/lib_tests.rs`:
   - Re-export `daemon_mgr` functions.
   - Add sanity tests.

## Architecture & Code Limits
- Target: <= 300 lines per file (hard cap 1,000 lines).
- Sibling `daemon_mgr_tests.rs` with mock/local HTTP server.
- Pure Rust 2024 edition.
