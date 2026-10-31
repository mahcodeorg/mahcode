//! Server-layer errors for `mahcode-server`.
//!
//! Every failure raised by the SQLite persistence engine and the HTTP
//! daemon funnels through this enum so callers can match on structured
//! variants instead of string-matching error messages.

use thiserror::Error;

/// All errors raised by the `mahcode-server` crate.
#[derive(Error, Debug)]
pub enum ServerError {
    /// An underlying I/O failure (opening or creating the database file).
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    /// An underlying SQLite error from `rusqlite`.
    #[error("SQLite error: {0}")]
    Sqlite(#[from] rusqlite::Error),

    /// A JSON serialization or deserialization failure.
    #[error("serialization error: {0}")]
    Serialization(#[from] serde_json::Error),

    /// A project with this path already exists (`projects.path` is unique).
    #[error("duplicate project path: {0}")]
    DuplicatePath(String),

    /// A session with the given id does not exist.
    #[error("session not found: {0}")]
    NotFoundSession(String),

    /// A running session cannot be deleted.
    #[error("session is running and cannot be deleted: {0}")]
    RunningSession(String),

    /// A project with the given id does not exist.
    #[error("project not found: {0}")]
    NotFoundProject(String),

    /// The request was malformed (e.g. an invalid UUID path segment).
    #[error("bad request: {0}")]
    BadRequest(String),

    /// The PID file records a live process that is not this one, so a
    /// daemon instance is already running.
    #[error("daemon already running: pid {0} is active")]
    AlreadyRunning(u32),
}
