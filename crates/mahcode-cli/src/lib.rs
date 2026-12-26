//! # `mahcode-cli`
//!
//! CLI entry point for the `mahcode` agent harness.
//!
//! This crate is the final binary/integration crate of the workspace. It ties
//! together [`mahcode-core`], [`mahcode-agent`], [`mahcode-provider`],
//! [`mahcode-server`], and [`mahcode-tui`] behind a single [`clap`]-derive
//! command line interface (`run`, `serve`, `web`, `tui`, `config`) and owns
//! hierarchical configuration discovery ([`load_config`]) plus structured
//! error handling ([`CliError`]).
//!
//! - [`cli`] — `Cli` argument definition and `Commands` subcommands
//! - [`config`] — `MahcodeConfig` and layered TOML config loading
//! - [`daemon_mgr`] — daemon health checking (`check_daemon_health`),
//!   auto-spawning (`ensure_daemon_running`), and browser opening (`open_browser`)
//! - [`service`] — `mahcode server …`: the daemon as a launchd / systemd user service
//! - [`error`] — `CliError`, the crate-wide error type
//! - [`handlers`] — subcommand handlers (`handle_serve`, `handle_web`,
//!   `handle_tui`, `handle_run`, `handle_config`) and [`dispatch`]

#[cfg(all(unix, feature = "browser"))]
pub mod browser_cmd;
#[cfg(all(unix, feature = "browser"))]
pub mod browser_stop;
pub mod cli;
pub mod config;
pub mod daemon_mgr;
pub mod error;
pub mod handlers;
pub mod herdr;
pub mod mcp_relay;
pub mod mcp_stdio;
pub mod privilege;
pub mod relay_cmd;
pub mod relay_pair;
pub mod resume;
pub mod service;
pub mod update;

pub use cli::{AuthAction, Cli, Commands, McpAction, RelayAction, ServerAction};
pub use config::{MahcodeConfig, load_config};
pub use daemon_mgr::{check_daemon_health, ensure_daemon_running, open_browser};
pub use error::CliError;
pub use handlers::{
    dispatch, handle_auth, handle_config, handle_mcp, handle_run, handle_serve, handle_tui,
    handle_web,
};

/// Crate version, mirrored from `Cargo.toml` at build time.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

#[cfg(test)]
mod lib_tests;
