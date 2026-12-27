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

    /// A session already has active processing and cannot accept another API message.
    #[error("session is already processing: {0}")]
    SessionBusy(String),

    /// A session is locked by an in-progress or paused combine job.
    #[error("session is locked by a combine job: {0}")]
    SessionLocked(String),

    /// The accepted message could not start an agent turn.
    #[error("session failed before processing started: {0}")]
    SessionStartFailed(String),

    /// An agent is waiting for an explicit answer to its structured question.
    #[error("session is waiting for a question answer: {0}")]
    PendingQuestion(String),

    /// An idempotency key or stable message ID was reused with different input.
    #[error("idempotency key conflicts with an existing request: {0}")]
    IdempotencyConflict(String),

    /// Child sessions are inspectable but do not accept user messages directly.
    #[error("child session is view-only: {0}")]
    ChildSessionViewOnly(String),

    /// A project with the given id does not exist.
    #[error("project not found: {0}")]
    NotFoundProject(String),

    /// A bot with the given id does not exist.
    #[error("bot not found: {0}")]
    NotFoundBot(String),

    /// The request was malformed (e.g. an invalid UUID path segment).
    #[error("bad request: {0}")]
    BadRequest(String),

    /// A background job the user started has no model it may use.
    #[error("Choose a utility model first. The {} one is not set.", .0.label())]
    UtilityModelNeeded(crate::db_utility::Section),

    /// A utility model call failed for good: its transport retries are used
    /// up or the failure is permanent, so callers must not restart it.
    #[error("{0}")]
    UtilityModel(String),

    /// Requested permission mode is not supported by the session's engine.
    #[error("unsupported_permission_mode")]
    UnsupportedPermissionMode,

    /// The `git` executable is not installed or not on `PATH`.
    #[error("Git is not installed on this machine.")]
    GitNotInstalled,

    /// The target folder is not inside a Git repository.
    #[error("This folder is not a Git repository.")]
    NotAGitRepo,

    /// The PID file records a live process that is not this one, so a
    /// daemon instance is already running.
    #[error("daemon already running: pid {0} is active")]
    AlreadyRunning(u32),
}
