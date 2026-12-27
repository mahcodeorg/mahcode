//! Asking for a folder and answering, with the limits against flooding. A
//! request is answered once: the update of its row decides who was first.

use std::path::{Path, PathBuf};

use chrono::Utc;
use mahcode_core::MessageId;
use rusqlite::{Connection, params};

use crate::AppState;
use crate::db_bots::BotRecord;
use crate::telegram::TelegramHandle;

use super::store::{Request, Status, request_in, requests_in};
use super::{announce, folders};

pub(crate) const MAX_OPEN: usize = 3;
pub(crate) const DENIED_FOR_SECS: i64 = 24 * 3600;
pub(crate) const EXPIRES_SECS: i64 = 7 * 24 * 3600;
const REASON_CHARS: usize = 500;

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Answer {
    Allow,
    ReadOnly,
    Deny,
}

/// Why an answer changed nothing.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Refused {
    Unknown,
    /// Already answered or expired.
    Closed(Status),
    /// The folder can no longer be shared; the request is cancelled.
    NotShareable,
    Failed,
}

/// The real folder a bot means: a file stands for its folder.
pub(crate) fn asked_folder(own: &Path, raw: &str) -> Result<PathBuf, String> {
    let raw = raw.trim();
    if raw.is_empty() {
        return Err("`path` is required".into());
    }
    let expanded = match raw.strip_prefix('~') {
        Some(rest) if rest.is_empty() || rest.starts_with('/') => mahcode_core::platform::home_dir()
            .unwrap_or_default()
            .join(rest.trim_start_matches('/')),
        _ => own.join(raw),
    };
    let real = expanded
        .canonicalize()
        .map_err(|_| format!("there is no file or folder at {raw}"))?;
    let folder = match real.is_dir() {
        true => real,
        false => real
            .parent()
            .map(Path::to_path_buf)
            .ok_or("that has no folder")?,
    };
    match folder.to_str() {
        Some(text) if !text.chars().any(char::is_control) => Ok(folder),
        _ => Err("that folder's name can't be shown, so it can't be shared".into()),
    }
}

pub(crate) fn expire(conn: &Connection, now: i64) -> rusqlite::Result<usize> {
    conn.execute(
        "UPDATE bot_access_requests SET status = 'expired', decided_at = ?1
          WHERE status = 'pending' AND created_at <= ?2",
        params![now, now - EXPIRES_SECS],
    )
}

/// Ask the owner for `raw` on behalf of `bot`.
pub(crate) fn ask(
    state: &AppState,
    bot: &BotRecord,
    raw: &str,
    write: bool,
    reason: &str,
) -> Result<Request, String> {
    let failed = |_| "that did not work".to_string();
    let reason = reason.split_whitespace().collect::<Vec<_>>().join(" ");
    if reason.is_empty() {
        return Err("`reason` is required: say in one sentence why you need it".into());
    }
    let reason: String = match reason.char_indices().nth(REASON_CHARS) {
        Some((at, _)) => format!("{}…", &reason[..at]),
        None => reason,
    };
    let own = folders::own_folder(state, &bot.id).ok_or("your own folder is missing")?;
    let path = asked_folder(&own, raw)?;
    if mahcode_core::platform::path_is_within(&path, &own) {
        return Err("that is inside your own folder: you already have it".into());
    }
    if let Some(why) = folders::refusal(state, &bot.id, &path) {
        return Err(format!("that folder can never be shared, because {why}"));
    }
    if folders::covering(&folders::usable(state, &bot.id), &path, write).is_some() {
        return Err("you already have that access; use the file tools".into());
    }
    let follow_chat = TelegramHandle::asking_chat(state, bot);
    let text = path.to_string_lossy().into_owned();
    let now = Utc::now().timestamp();
    let id = crate::telegram::new_id().ok_or("no randomness")?;
    let request = {
        let conn = state.db.lock();
        expire(&conn, now).map_err(failed)?;
        let open = requests_in(&conn, "bot_id = ?1 AND status = 'pending'", params![bot.id])
            .map_err(failed)?;
        if open.iter().any(|r| r.path == text) {
            return Err("you already asked for that folder; wait for the answer".into());
        }
        if open.len() >= MAX_OPEN {
            return Err(format!(
                "{MAX_OPEN} requests are already waiting for the owner; wait for an answer"
            ));
        }
        let denied = requests_in(
            &conn,
            "bot_id = ?1 AND path = ?2 AND status = 'denied' AND decided_at > ?3",
            params![bot.id, text, now - DENIED_FOR_SECS],
        )
        .map_err(failed)?;
        if !denied.is_empty() {
            return Err(
                "the owner said no to that folder. It can't be asked for again for 24 hours".into(),
            );
        }
        conn.execute(
            "INSERT INTO bot_access_requests
               (id, bot_id, path, write, reason, status, created_at, follow_chat)
             VALUES (?1, ?2, ?3, ?4, ?5, 'pending', ?6, ?7)",
            params![id, bot.id, text, write, reason, now, follow_chat],
        )
        .map_err(failed)?;
        request_in(&conn, &id)
            .map_err(failed)?
            .ok_or("that did not work")?
    };
    announce(state, bot);
    Ok(request)
}

/// Close a pending request. `false` when it was not pending any more.
fn close(conn: &Connection, id: &str, status: Status) -> rusqlite::Result<bool> {
    let changed = conn.execute(
        "UPDATE bot_access_requests
            SET status = ?2, decided_at = ?3, notice_due = 1, notice_id = ?4
          WHERE id = ?1 AND status = 'pending'",
        params![
            id,
            status.as_str(),
            Utc::now().timestamp(),
            MessageId::new().to_string()
        ],
    )?;
    Ok(changed == 1)
}

/// The owner's answer, from the app or Telegram.
pub(crate) fn decide(state: &AppState, id: &str, answer: Answer) -> Result<Request, Refused> {
    let request = state.db.access_request(id).map_err(|_| Refused::Failed)?;
    let request = request.ok_or(Refused::Unknown)?;
    let bot = state
        .db
        .get_bot(&request.bot_id)
        .ok()
        .flatten()
        .ok_or(Refused::Unknown)?;
    let path = PathBuf::from(&request.path);
    // What was asked may have changed since: a symlink, a new bot's folder.
    let shareable = answer == Answer::Deny
        || path
            .canonicalize()
            .is_ok_and(|real| real == path && real.is_dir())
            && folders::refusal(state, &bot.id, &path).is_none();
    let write = answer == Answer::Allow && request.write;
    let status = match answer {
        _ if !shareable => Status::Cancelled,
        Answer::Deny => Status::Denied,
        _ if request.write && !write => Status::ReadOnly,
        _ => Status::Allowed,
    };
    let result = (|| -> Result<Request, Refused> {
        let failed = |_| Refused::Failed;
        let mut conn = state.db.lock();
        expire(&conn, Utc::now().timestamp()).map_err(failed)?;
        let tx = conn.transaction().map_err(failed)?;
        if !close(&tx, id, status).map_err(failed)? {
            let now = request_in(&tx, id)
                .map_err(failed)?
                .ok_or(Refused::Unknown)?;
            return Err(Refused::Closed(now.status));
        }
        if matches!(status, Status::Allowed | Status::ReadOnly) {
            folders::insert(&tx, &bot.id, &path, write, false).map_err(|_| Refused::Failed)?;
        }
        let done = request_in(&tx, id)
            .map_err(failed)?
            .ok_or(Refused::Unknown)?;
        tx.commit().map_err(failed)?;
        Ok(done)
    })();
    announce(state, &bot);
    match result {
        Ok(_) if !shareable => Err(Refused::NotShareable),
        other => other,
    }
}

/// The owner shared a folder by hand: what was waiting for it is answered.
pub(crate) fn settle_covered(state: &AppState, bot: &BotRecord) {
    let shared = folders::usable(state, &bot.id);
    let conn = state.db.lock();
    let open = requests_in(&conn, "bot_id = ?1 AND status = 'pending'", params![bot.id]);
    for request in open.unwrap_or_default() {
        let covered = folders::covering(&shared, Path::new(&request.path), request.write);
        if covered.is_some()
            && let Err(error) = close(&conn, &request.id, Status::Allowed)
        {
            tracing::warn!(%error, "could not close a covered request");
        }
    }
}
