//! Cross-session message origin (§4.8): stamping, event enrichment and API
//! annotation.
//!
//! A message delivered by another session (an MCP `send_message`, a
//! `create_session` prompt or a background subagent task) carries
//! `messages.origin_session_id`. Senders register the origin under the
//! message id *before* delivery ([`register_pending_origin`]); the row is
//! stamped by the single insert hook in `Database::insert_message*`, so every
//! delivery path (new turn, steer, queue) is covered without threading an
//! origin argument through the runner.

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use mahcode_core::event::WaitingMessage;
use mahcode_core::{Message, MessageId, SessionId, SystemEvent};
use rusqlite::{Connection, params, params_from_iter};
use serde_json::Value;
use uuid::Uuid;

use crate::db::Database;
use crate::error::ServerError;
use crate::routes::AppState;

/// Registrations never consumed (a discarded or rejected delivery) are dropped.
const PENDING_TTL: Duration = Duration::from_secs(600);

static PENDING: LazyLock<Mutex<HashMap<MessageId, (SessionId, Instant)>>> =
    LazyLock::new(Mutex::default);

static PENDING_VIA: LazyLock<Mutex<HashMap<MessageId, (&'static str, Instant)>>> =
    LazyLock::new(Mutex::default);

/// Mark `message_id` as coming through `via` (e.g. Telegram) once inserted.
pub(crate) fn register_pending_via(message_id: MessageId, via: &'static str) {
    let mut pending = PENDING_VIA.lock().unwrap_or_else(|e| e.into_inner());
    let now = Instant::now();
    // A message can wait behind a long compaction.
    pending.retain(|_, (_, at)| now.duration_since(*at) < Duration::from_secs(24 * 3600));
    pending.insert(message_id, (via, now));
}

/// Remember that `message_id` originates from `origin` until it is inserted.
pub(crate) fn register_pending_origin(message_id: MessageId, origin: SessionId) {
    let mut pending = PENDING.lock().unwrap_or_else(|e| e.into_inner());
    let now = Instant::now();
    pending.retain(|_, (_, at)| now.duration_since(*at) < PENDING_TTL);
    pending.insert(message_id, (origin, now));
}

/// What is registered for a message not yet inserted: origin and `via`.
pub(crate) fn pending(message_id: MessageId) -> (Option<SessionId>, Option<&'static str>) {
    let origin = PENDING.lock().unwrap_or_else(|e| e.into_inner()).get(&message_id).map(|(id, _)| *id);
    let via = PENDING_VIA.lock().unwrap_or_else(|e| e.into_inner()).get(&message_id).map(|(via, _)| *via);
    (origin, via)
}

/// Stamp `message_id` with its registered origin, if any. Called by the insert
/// hook while the database connection is already locked.
pub(crate) fn stamp_pending(conn: &Connection, message_id: MessageId) {
    let origin = PENDING
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .remove(&message_id);
    stamp_origin(conn, message_id, origin.map(|(id, _)| id));
    let via = PENDING_VIA
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .remove(&message_id);
    if let Some((via, _)) = via {
        let _ = conn.execute(
            "UPDATE messages SET via = ?1 WHERE id = ?2",
            params![via, message_id.0],
        );
    }
}

/// Set `origin_session_id` on `message_id` (no-op for `None` or a missing row).
pub(crate) fn stamp_origin(conn: &Connection, message_id: MessageId, origin: Option<SessionId>) {
    let Some(origin) = origin else { return };
    let _ = conn.execute(
        "UPDATE messages SET origin_session_id = ?1 WHERE id = ?2",
        params![origin.0.to_string(), message_id.0],
    );
}

impl Database {
    /// Current titles of `ids` in one query (sessions without a title or that
    /// no longer exist are absent).
    pub fn session_titles(
        &self,
        ids: &[SessionId],
    ) -> Result<HashMap<SessionId, String>, ServerError> {
        if ids.is_empty() {
            return Ok(HashMap::new());
        }
        let marks = vec!["?"; ids.len()].join(",");
        let conn = self.lock();
        let mut stmt = conn.prepare(&format!(
            "SELECT id, title FROM sessions WHERE id IN ({marks}) AND title IS NOT NULL"
        ))?;
        let rows = stmt.query_map(params_from_iter(ids.iter().map(|id| id.0)), |row| {
            Ok((SessionId(row.get::<_, Uuid>(0)?), row.get::<_, String>(1)?))
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
}

/// Publish `UserMessageAdded` for a just-persisted user message, including its
/// origin session and that session's current title when stamped.
pub(crate) fn publish_user_message_added(state: &AppState, message: &Message) {
    let origin_session_id = state.db.get_message_origin(message.id).ok().flatten();
    let origin_title = origin_session_id.and_then(|id| {
        state
            .db
            .session_titles(&[id])
            .ok()
            .and_then(|mut titles| titles.remove(&id))
    });
    let _ = state.event_bus.publish(SystemEvent::UserMessageAdded {
        session_id: message.session_id,
        message_id: message.id,
        content: message.content.clone(),
        origin_session_id,
        origin_title,
        via: state.db.get_message_via(message.id).ok().flatten(),
    });
}

/// If `caller` is a session started by an automation, mark `message_id` as
/// `via = "automation"` so the UI can render it as an automation notice even
/// if the ephemeral automation session is later deleted or has no title.
pub(crate) fn register_automation_via(
    state: &AppState,
    message_id: MessageId,
    caller: Option<SessionId>,
) {
    let Some(origin) = caller else { return };
    if state
        .db
        .get_session(&origin)
        .ok()
        .flatten()
        .is_some_and(|session| session.automation_id.is_some())
    {
        register_pending_via(message_id, "automation");
    }
}

/// Populate `origin_session_id`, `origin_title`, and `via` on waiting/held
/// messages from pending registrations and the sessions table.
pub(crate) fn annotate_waiting_messages(state: &AppState, messages: &mut [WaitingMessage]) {
    if messages.is_empty() {
        return;
    }
    let mut ids: Vec<SessionId> = Vec::new();
    for message in messages.iter_mut() {
        let (pending_origin, pending_via) = pending(message.id);
        if message.origin_session_id.is_none() {
            message.origin_session_id = pending_origin;
        }
        if message.via.is_none() {
            message.via = pending_via.map(str::to_string);
        }
        if let Some(origin) = message.origin_session_id
            && message.origin_title.is_none()
        {
            ids.push(origin);
        }
    }
    ids.sort_by_key(|id| id.0);
    ids.dedup();
    let Ok(titles) = state.db.session_titles(&ids) else {
        return;
    };
    for message in messages.iter_mut() {
        if message.origin_title.is_none()
            && let Some(origin) = message.origin_session_id
            && let Some(title) = titles.get(&origin)
        {
            message.origin_title = Some(title.clone());
        }
    }
}

/// Add `origin_session_id` / `origin_title` (string or null) to every message
/// object in `body`, using one origin query and one batched title lookup.
pub(crate) fn annotate_message_origins(
    db: &Database,
    session_id: SessionId,
    body: &mut Value,
) -> Result<(), ServerError> {
    let Some(messages) = body.as_array_mut() else {
        return Ok(());
    };
    let origins = db.list_message_origins_for_session(session_id)?;
    let mut unique: Vec<SessionId> = origins.values().copied().collect();
    unique.sort_by_key(|id| id.0);
    unique.dedup();
    let titles = db.session_titles(&unique)?;
    let vias = db.list_message_vias(session_id)?;
    for message in messages {
        let Some(object) = message.as_object_mut() else {
            continue;
        };
        let origin = object
            .get("id")
            .and_then(Value::as_str)
            .and_then(|raw| Uuid::parse_str(raw).ok())
            .and_then(|id| origins.get(&MessageId(id)).copied());
        let via = object
            .get("id")
            .and_then(Value::as_str)
            .and_then(|raw| Uuid::parse_str(raw).ok())
            .and_then(|id| vias.get(&MessageId(id)));
        if let Some(via) = via {
            object.insert("via".into(), Value::String(via.clone()));
        }
        object.insert(
            "origin_session_id".into(),
            origin.map_or(Value::Null, |id| Value::String(id.0.to_string())),
        );
        object.insert(
            "origin_title".into(),
            origin
                .and_then(|id| titles.get(&id))
                .map_or(Value::Null, |title| Value::String(title.clone())),
        );
    }
    Ok(())
}
