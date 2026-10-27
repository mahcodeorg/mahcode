# Unit 8.3: Main Binary Entry Point & Subcommand Handlers

## Objective
Author the subcommand handlers (`handlers.rs`) and the `mahcode` binary entry point (`src/main.rs`) in `crates/mahcode-cli`, tying together CLI arguments, configuration, daemon auto-spawn, Web UI browser launching, and TUI raw-mode execution.

## Files to Create/Modify
1. `crates/mahcode-cli/Cargo.toml`:
   - Add `[[bin]]` section for `name = "mahcode"`, `path = "src/main.rs"`.
   - Ensure `mahcode-server` has `features = ["web-ui"]` enabled so the binary ships with the embedded Web UI.
2. `crates/mahcode-cli/src/handlers.rs` & sibling `crates/mahcode-cli/src/handlers_tests.rs`:
   - `handle_serve(port: Option<u16>, host: Option<String>, config: &MahcodeConfig) -> Result<(), CliError>`:
     - Runs the Axum daemon in foreground with graceful shutdown.
   - `handle_web(port: Option<u16>, no_open: bool, config: &MahcodeConfig) -> Result<(), CliError>`:
     - Ensures daemon is alive (auto-spawn if down).
     - Opens browser unless `--no-open` is set.
     - Prints active Web UI URL.
   - `handle_tui(session: Option<String>, config: &MahcodeConfig) -> Result<(), CliError>`:
     - Ensures daemon is running.
     - Enters terminal raw mode with `TerminalGuard`.
     - Connects `TuiWsClient` and runs `App` event loop.
   - `handle_run(prompt: Option<String>, continue_session: Option<String>, config: &MahcodeConfig) -> Result<(), CliError>`:
     - Dispatches to `handle_tui` if prompt is None, or submits message via REST/WS if prompt is given.
   - `handle_config(key: Option<String>, config: &MahcodeConfig) -> Result<(), CliError>`:
     - Outputs resolved configuration in TOML format or specific key.
3. `crates/mahcode-cli/src/main.rs`:
   - `#[tokio::main] async fn main()` binary entry point initializing tracing, parsing `Cli`, and calling `dispatch()`.
4. `crates/mahcode-cli/src/lib.rs` & sibling `crates/mahcode-cli/src/lib_tests.rs`:
   - Re-export `handlers` and `dispatch`.

## Architecture & Code Limits
- Target: <= 350 lines per file (hard cap 1,000 lines).
- Sibling tests in `src/handlers_tests.rs`.
- Pure Rust 2024 edition.
