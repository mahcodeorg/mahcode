//! HTTP calls for session menu actions (rename, archive, move, fork, read/unread, delete).

use serde_json::{Value, json};

use crate::model::overview::types::Session;
use crate::model::settings::api::{call_json, encode, parse_refusal, read_only, request_json};
use crate::model::settings::types::Refusal;
use crate::model::source::Source;

fn empty_call(
    source: &Source,
    method: &str,
    path: &str,
    body: Option<&Value>,
    timeout_secs: u64,
) -> Result<(), Refusal> {
    let Source::Daemon(client) = source else {
        return Err(read_only());
    };
    let (status, text) = request_json(client, method, path, body, timeout_secs)?;
    if (200..300).contains(&status) {
        Ok(())
    } else {
        Err(parse_refusal(status, &text))
    }
}

/// `PATCH /api/sessions/{id}` with arbitrary fields (`title`, `archived`, `workspace_id`, `pinned`).
pub fn patch_session(
    source: &Source,
    session_id: &str,
    body: Value,
    what: &str,
) -> Result<Session, Refusal> {
    let Source::Daemon(client) = source else {
        return Err(read_only());
    };
    let path = format!("/api/sessions/{}", encode(session_id));
    call_json(client, "PATCH", &path, Some(&body), 30, what)
}

pub fn rename_session(source: &Source, session_id: &str, title: &str) -> Result<Session, Refusal> {
    patch_session(source, session_id, json!({ "title": title }), "session")
}

pub fn archive_session(
    source: &Source,
    session_id: &str,
    archived: bool,
) -> Result<Session, Refusal> {
    patch_session(
        source,
        session_id,
        json!({ "archived": archived }),
        "session",
    )
}

pub fn move_session(
    source: &Source,
    session_id: &str,
    workspace_id: &str,
) -> Result<Session, Refusal> {
    patch_session(
        source,
        session_id,
        json!({ "workspace_id": workspace_id }),
        "session",
    )
}

/// `POST /api/sessions/{id}/fork`
pub fn fork_session(source: &Source, session_id: &str) -> Result<Session, Refusal> {
    let Source::Daemon(client) = source else {
        return Err(read_only());
    };
    let path = format!("/api/sessions/{}/fork", encode(session_id));
    call_json(client, "POST", &path, None, 30, "forked session")
}

/// `POST /api/sessions/{id}/read` (mark read) or `DELETE /api/sessions/{id}/read` (mark unread).
pub fn set_session_read(source: &Source, session_id: &str, unread: bool) -> Result<(), Refusal> {
    let path = format!("/api/sessions/{}/read", encode(session_id));
    let method = if unread { "DELETE" } else { "POST" };
    empty_call(source, method, &path, None, 30)
}

/// `DELETE /api/sessions/{id}`
pub fn delete_session(source: &Source, session_id: &str) -> Result<(), Refusal> {
    let path = format!("/api/sessions/{}", encode(session_id));
    empty_call(source, "DELETE", &path, None, 30)
}
