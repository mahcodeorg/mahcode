//! Error types for the `mahcode-tui` crate.
//!
//! Every failure surfaced by the terminal layer (raw mode, alternate screen,
//! event streaming, event-channel shutdown) is represented here.

use thiserror::Error;

/// Errors produced by the TUI layer: terminal I/O, crossterm operations, and
/// event-channel shutdown.
#[derive(Debug, Error)]
pub enum TuiError {
    /// An underlying I/O operation (stdout writes, raw mode tcsetattr, ...)
    /// failed.
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    /// A crossterm terminal operation failed, with the operation's context.
    #[error("crossterm error: {0}")]
    Crossterm(String),

    /// The event channel was closed (the [`EventHandler`] background task has
    /// shut down) before the next event arrived.
    #[error("event channel closed: {0}")]
    Channel(String),

    /// An operation requiring a live terminal guard was attempted before
    /// [`TerminalGuard::new`] succeeded or after the guard was released.
    #[error("terminal guard is not active")]
    NotActive,
}
