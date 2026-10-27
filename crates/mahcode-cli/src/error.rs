//! CLI-layer errors for `mahcode-cli`.
//!
//! Every failure raised by argument parsing, configuration discovery, the
//! daemon, the Axum server, or the TUI funnels through this enum so callers
//! can match on structured variants instead of string-matching error messages.

use thiserror::Error;

/// All errors raised by the `mahcode-cli` crate.
#[derive(Error, Debug)]
pub enum CliError {
    /// Configuration discovery, loading, or parsing failed.
    #[error("configuration error: {0}")]
    Config(String),

    /// The daemon could not be started or reached.
    #[error("daemon error: {0}")]
    Daemon(String),

    /// An underlying I/O failure.
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    /// The Axum server layer failed.
    #[error("server error: {0}")]
    Server(String),

    /// The terminal UI layer failed.
    #[error("TUI error: {0}")]
    Tui(String),

    /// A TOML document failed to parse.
    #[error("TOML error: {0}")]
    Toml(#[from] toml::de::Error),
}
