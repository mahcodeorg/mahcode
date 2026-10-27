//! Unit tests for the `mahcode-server` crate root.
//!
//! Lives in a sibling file per the project's mandatory test-separation rule:
//! never at the bottom of `lib.rs`.

use chrono::Utc;
use rusqlite::{Error, types::Type};

use super::*;

#[test]
fn test_crate_root_exports_are_public() {
    // All of these must be reachable from `mahcode_server` directly.
    let _db: Database = Database::open_in_memory().expect("in-memory database opens cleanly");
    let project = ProjectRecord {
        id: "proj-001".to_string(),
        path: "/tmp/mahcode-demo".to_string(),
        name: "demo".to_string(),
        created_at: Utc::now(),
    };
    let _err = ServerError::DuplicatePath("/tmp/mahcode-demo".to_string());
    drop((_db, project, _err));
}

#[test]
fn test_server_error_display_strings() {
    assert_eq!(
        ServerError::DuplicatePath("/tmp/foo".to_string()).to_string(),
        "duplicate project path: /tmp/foo"
    );
    assert_eq!(
        ServerError::NotFoundSession("deadbeef".to_string()).to_string(),
        "session not found: deadbeef"
    );
    assert_eq!(
        ServerError::NotFoundProject("cafebab".to_string()).to_string(),
        "project not found: cafebab"
    );
}

#[test]
fn test_io_error_converts_into_server_error() {
    let io_err = std::io::Error::new(std::io::ErrorKind::NotFound, "database file missing");
    let server_err: ServerError = io_err.into();
    assert!(matches!(server_err, ServerError::Io(_)));
    assert!(server_err
        .to_string()
        .starts_with("I/O error: database file missing"));
}

#[test]
fn test_serde_error_converts_into_server_error() {
    let serde_err =
        serde_json::from_str::<serde_json::Value>("[unterminated").unwrap_err();
    let server_err: ServerError = serde_err.into();
    assert!(matches!(server_err, ServerError::Serialization(_)));
    assert!(server_err
        .to_string()
        .starts_with("serialization error:"));
}

#[test]
fn test_rusqlite_error_converts_into_server_error() {
    let sqlite_err =
        Error::InvalidColumnType(0, "created_at".to_string(), Type::Integer);
    let server_err: ServerError = sqlite_err.into();
    assert!(matches!(server_err, ServerError::Sqlite(_)));
}
