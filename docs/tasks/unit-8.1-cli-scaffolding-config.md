# Unit 8.1: mahcode-cli Crate Setup, CLI Arguments & Configuration Discovery

## Objective
Establish `crates/mahcode-cli` as the final binary and integration crate for the `mahcode` workspace, providing:
1. `clap` derive CLI command definition with commands (`run`, `serve`, `web`, `tui`, `config`) and global options (`--model`, `--agent`, `--project`, `--config`).
2. Hierarchical configuration loader (`config.rs`) discovering global `~/.config/mahcode/config.toml` and project-local `.mahcode/config.toml` with serde/toml support.
3. Structured error types in `error.rs`.
4. Comprehensive sibling unit tests.

## Files to Create/Modify
1. Root `Cargo.toml`:
   - Add `"crates/mahcode-cli"` to `members` and `default-members`.
   - Add `clap = { version = "4.6", features = ["derive"] }` and `toml = "0.8"` to `[workspace.dependencies]`.
2. `crates/mahcode-cli/Cargo.toml`:
   - Package metadata (name "mahcode-cli", edition 2024, rust-version 1.85).
   - Dependencies: `mahcode-core`, `mahcode-server`, `mahcode-tui`, `mahcode-agent`, `mahcode-provider`, `clap`, `toml`, `tokio`, `thiserror`, `tracing`, `tracing-subscriber`, `serde`, `serde_json`, `reqwest`.
3. `crates/mahcode-cli/src/error.rs`:
   - `CliError` enum: `Config`, `Daemon`, `Io`, `Server`, `Tui`, etc.
4. `crates/mahcode-cli/src/config.rs` & sibling `crates/mahcode-cli/src/config_tests.rs`:
   - `MahcodeConfig`:
     - `default_model`: Option<String>
     - `default_agent`: Option<String>
     - `server_port`: Option<u16> (default 4040)
     - `server_host`: Option<String> (default "127.0.0.1")
     - `wirellm_url`: Option<String>
   - `load_config(custom_path: Option<&Path>, project_root: Option<&Path>) -> Result<MahcodeConfig, CliError>`:
     - Discovers and merges: default values -> `~/.config/mahcode/config.toml` -> `.mahcode/config.toml` -> custom path.
5. `crates/mahcode-cli/src/cli.rs` & sibling `crates/mahcode-cli/src/cli_tests.rs`:
   - `Cli`:
     - `config`: Option<PathBuf>
     - `model`: Option<String>
     - `agent`: Option<String>
     - `project`: Option<PathBuf>
     - `command`: Option<Commands> (default to `Run` if omitted)
   - `Commands` enum:
     - `Run { prompt: Option<String>, continue_session: Option<String> }`
     - `Serve { port: Option<u16>, host: Option<String> }`
     - `Web { port: Option<u16>, no_open: bool }`
     - `Tui { session: Option<String> }`
     - `Config { key: Option<String> }`
6. `crates/mahcode-cli/src/lib.rs` & sibling `crates/mahcode-cli/src/lib_tests.rs`:
   - Public re-exports and basic sanity tests.

## Architecture & Code Limits
- Target: <= 350 lines per file (hard cap 1,000 lines).
- Tests strictly in sibling `*_tests.rs` files.
- Pure Rust 2024 edition.
