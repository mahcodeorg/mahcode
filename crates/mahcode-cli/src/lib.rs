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
//! - [`error`] — `CliError`, the crate-wide error type

pub mod cli;
pub mod config;
pub mod error;

pub use cli::{Cli, Commands};
pub use config::{load_config, MahcodeConfig};
pub use error::CliError;

/// Crate version, mirrored from `Cargo.toml` at build time.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

#[cfg(test)]
mod lib_tests;
