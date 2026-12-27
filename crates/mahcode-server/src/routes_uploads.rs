//! Files of any type attached in the app, sent in pieces so that one path
//! works both locally and through the relay's 4 MiB request cap.
//!
//! - `POST /api/sessions/{id}/uploads` — `{ "name", "size" }`, answers
//!   `{ "upload_id", "chunk_size" }`.
//! - `PUT /api/sessions/{id}/uploads/{upload_id}` — `{ "offset", "data" }`
//!   (base64), in order. The piece that completes the file answers with the
//!   stored [`AttachmentRecord`]; sending it again answers the same.
//! - `DELETE /api/sessions/{id}/uploads/{upload_id}` — give up, removing what
//!   was stored.
//!
//! Bytes go to a `.part` file that is renamed when whole. Nothing is run or
//! unpacked; a document's text is extracted beside it for engines whose own
//! file tools cannot open it.

use std::collections::HashMap;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path as FsPath, PathBuf};
use std::sync::{Arc, LazyLock, Mutex, Once};
use std::time::{Duration, Instant, SystemTime};

use axum::{
    extract::{DefaultBodyLimit, Path, State},
    http::StatusCode,
    response::{IntoResponse, Json, Response},
    routing::{MethodRouter, post, put},
};
use base64::Engine;
use mahcode_core::SessionId;
use mahcode_tools::document;
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

use crate::error::ServerError;
use crate::received::{self, Kept};
use crate::routes::{AppState, parse_session_id};
use crate::routes_attachments::AttachmentRecord;

/// Largest file, as the app tells people.
pub const MAX_FILE_BYTES: u64 = 30 * 1024 * 1024;
/// Bytes in one piece: its base64 stays well under the relay's cap.
pub const CHUNK_BYTES: usize = 1536 * 1024;
const MAX_CHUNK_BODY: usize = CHUNK_BYTES / 3 * 4 + 64 * 1024;
/// Unfinished uploads one session may hold.
const MAX_PENDING: usize = 40;
/// How long an upload may rest before it is dropped.
const IDLE: Duration = Duration::from_secs(30 * 60);
const PART_PREFIX: &str = ".upload-";

struct Upload {
    name: String,
    size: u64,
    received: u64,
    part: PathBuf,
    /// Set once the file is whole, with what was written.
    done: Option<(AttachmentRecord, Vec<PathBuf>, Vec<Kept>)>,
    cancelled: bool,
}

struct Entry {
    session_id: SessionId,
    touched: Instant,
    upload: Arc<tokio::sync::Mutex<Upload>>,
    part: PathBuf,
}

static UPLOADS: LazyLock<Mutex<HashMap<Uuid, Entry>>> = LazyLock::new(Default::default);

fn uploads() -> std::sync::MutexGuard<'static, HashMap<Uuid, Entry>> {
    UPLOADS.lock().unwrap_or_else(|e| e.into_inner())
}

#[derive(Debug, Deserialize)]
struct Start {
    name: String,
    size: u64,
}

#[derive(Debug, Deserialize)]
struct Piece {
    offset: u64,
    data: String,
}

pub(crate) fn start_route() -> MethodRouter<AppState> {
    post(start)
}

pub(crate) fn piece_route() -> MethodRouter<AppState> {
    put(piece).delete(cancel).layer(DefaultBodyLimit::max(MAX_CHUNK_BODY))
}

fn refusal(status: StatusCode, message: impl Into<String>) -> Response {
    (status, Json(json!({ "error": message.into() }))).into_response()
}

fn too_large(name: &str, size: u64) -> Response {
    let mb = size.div_ceil(1024 * 1024);
    refusal(
        StatusCode::PAYLOAD_TOO_LARGE,
        format!("{name} is {mb} MB. Files can be up to {} MB.", MAX_FILE_BYTES / (1024 * 1024)),
    )
}

/// Remove `.part` files in `dir` that nothing has written to for [`IDLE`].
fn sweep_dir(dir: &FsPath, now: SystemTime) {
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let ours = entry.file_name().to_string_lossy().starts_with(PART_PREFIX);
        let old = entry
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|at| now.duration_since(at).ok())
            .is_some_and(|age| age >= IDLE);
        if ours && old {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// Drop uploads nobody finished; once per run also those of earlier runs.
fn sweep(all_attachments: &FsPath) {
    let mut held = uploads();
    held.retain(|_, entry| {
        let live = entry.touched.elapsed() < IDLE;
        if !live {
            let _ = std::fs::remove_file(&entry.part);
        }
        live
    });
    drop(held);
    static EARLIER: Once = Once::new();
    EARLIER.call_once(|| {
        for dir in std::fs::read_dir(all_attachments).into_iter().flatten().flatten() {
            sweep_dir(&dir.path(), SystemTime::now());
        }
    });
}

async fn start(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(body): Json<Start>,
) -> Result<Response, ServerError> {
    let session_id = parse_session_id(&id)?;
    if state.db.get_session(&session_id)?.is_none() {
        return Err(ServerError::NotFoundSession(id));
    }
    let name = received::safe_name(&body.name);
    if body.size == 0 {
        return Ok(refusal(StatusCode::BAD_REQUEST, format!("{name} is empty.")));
    }
    if body.size > MAX_FILE_BYTES {
        return Ok(too_large(&name, body.size));
    }
    sweep(&state.transcript_mgr.all_attachments_dir());
    let dir = state.transcript_mgr.attachments_dir(&session_id);
    tokio::fs::create_dir_all(&dir).await?;
    let upload_id = Uuid::new_v4();
    let part = std::path::absolute(dir.join(format!("{PART_PREFIX}{upload_id}.part")))?;
    let mut held = uploads();
    let pending = held
        .values()
        .filter(|e| e.session_id == session_id && e.upload.try_lock().is_ok_and(|u| u.done.is_none()))
        .count();
    if pending >= MAX_PENDING {
        return Ok(refusal(StatusCode::TOO_MANY_REQUESTS, "Too many uploads at once."));
    }
    std::fs::OpenOptions::new().write(true).create_new(true).open(&part)?;
    let upload = Upload {
        name,
        size: body.size,
        received: 0,
        part: part.clone(),
        done: None,
        cancelled: false,
    };
    held.insert(
        upload_id,
        Entry {
            session_id,
            touched: Instant::now(),
            upload: Arc::new(tokio::sync::Mutex::new(upload)),
            part,
        },
    );
    let answer = json!({ "upload_id": upload_id, "chunk_size": CHUNK_BYTES });
    Ok((StatusCode::CREATED, Json(answer)).into_response())
}

fn find(session_id: SessionId, upload_id: Uuid) -> Option<Arc<tokio::sync::Mutex<Upload>>> {
    let mut held = uploads();
    let entry = held.get_mut(&upload_id).filter(|e| e.session_id == session_id)?;
    entry.touched = Instant::now();
    Some(Arc::clone(&entry.upload))
}

fn unknown() -> Response {
    refusal(StatusCode::NOT_FOUND, "This upload has expired. Please try again.")
}

fn append(part: &FsPath, offset: u64, bytes: &[u8]) -> std::io::Result<()> {
    let mut options = std::fs::OpenOptions::new();
    options.write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.custom_flags(crate::open_file::NO_FOLLOW);
    }
    let mut file = options.open(part)?;
    // Windows opens the link itself where Unix fails to open it.
    #[cfg(windows)]
    if !file.metadata()?.is_file() {
        return Err(std::io::ErrorKind::InvalidInput.into());
    }
    file.seek(SeekFrom::Start(offset))?;
    file.write_all(bytes)
}

fn progress(received: u64, attachment: Option<&AttachmentRecord>) -> Response {
    Json(json!({ "received": received, "attachment": attachment })).into_response()
}

async fn piece(
    State(state): State<AppState>,
    Path((id, upload_id)): Path<(String, Uuid)>,
    Json(body): Json<Piece>,
) -> Result<Response, ServerError> {
    let session_id = parse_session_id(&id)?;
    let Some(upload) = find(session_id, upload_id) else {
        return Ok(unknown());
    };
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(body.data.trim())
        .map_err(|_| ServerError::BadRequest("the piece is not valid base64".into()))?;
    let mut upload = upload.lock().await;
    if upload.cancelled {
        return Ok(unknown());
    }
    if let Some((record, ..)) = &upload.done {
        return Ok(progress(upload.received, Some(record)));
    }
    let end = body.offset.saturating_add(bytes.len() as u64);
    if body.offset != upload.received {
        // A repeat of a piece already written; anything else is out of order.
        if end <= upload.received {
            return Ok(progress(upload.received, None));
        }
        return Ok((
            StatusCode::CONFLICT,
            Json(json!({ "error": "piece out of order", "received": upload.received })),
        )
            .into_response());
    }
    if bytes.is_empty() || bytes.len() > CHUNK_BYTES {
        return Err(ServerError::BadRequest("a piece has 1 byte to 1.5 MiB".into()));
    }
    if end > upload.size {
        uploads().remove(&upload_id);
        upload.cancelled = true;
        let _ = tokio::fs::remove_file(&upload.part).await;
        return Ok(refusal(StatusCode::PAYLOAD_TOO_LARGE, "The file is larger than it said."));
    }
    let (part, offset) = (upload.part.clone(), upload.received);
    tokio::task::spawn_blocking(move || append(&part, offset, &bytes))
        .await
        .map_err(std::io::Error::other)??;
    upload.received = end;
    if upload.received < upload.size {
        return Ok(progress(upload.received, None));
    }
    let (name, part) = (upload.name.clone(), upload.part.clone());
    let stored = tokio::task::spawn_blocking(move || store(&state, session_id, &name, &part))
        .await
        .map_err(std::io::Error::other)?;
    match stored {
        Ok(stored) => {
            let response = progress(upload.received, Some(&stored.0));
            upload.done = Some(stored);
            Ok(response)
        }
        Err(error) => {
            uploads().remove(&upload_id);
            upload.cancelled = true;
            let _ = tokio::fs::remove_file(&upload.part).await;
            Err(error.into())
        }
    }
}

async fn cancel(
    Path((id, upload_id)): Path<(String, Uuid)>,
) -> Result<Response, ServerError> {
    let session_id = parse_session_id(&id)?;
    if let Some(upload) = find(session_id, upload_id) {
        uploads().remove(&upload_id);
        let mut upload = upload.lock().await;
        upload.cancelled = true;
        let _ = tokio::fs::remove_file(&upload.part).await;
        if let Some((_, files, kept)) = upload.done.take() {
            for file in files {
                let _ = tokio::fs::remove_file(file).await;
            }
            kept.iter().for_each(received::remove);
        }
    }
    Ok(StatusCode::NO_CONTENT.into_response())
}

/// The media type for a record; only pictures are told apart by content.
fn media_type(image: Option<&str>) -> &'static str {
    match image {
        Some("png") => "image/png",
        Some("jpg") => "image/jpeg",
        Some("gif") => "image/gif",
        Some("webp") => "image/webp",
        _ => "application/octet-stream",
    }
}

/// Rename the whole file into place, give a personal bot its copy, and write
/// the lines that hand it to the model.
fn store(
    state: &AppState,
    session_id: SessionId,
    name: &str,
    part: &FsPath,
) -> std::io::Result<(AttachmentRecord, Vec<PathBuf>, Vec<Kept>)> {
    let mut start = Vec::new();
    std::fs::File::open(part)?.take(16).read_to_end(&mut start)?;
    let size = std::fs::metadata(part)?.len();
    let image = received::image_of(&start)
        .filter(|_| size <= crate::routes_attachments::MAX_ATTACHMENT_BYTES as u64);
    let id = Uuid::new_v4();
    let stored = match image {
        Some(ext) => format!("{id}.{ext}"),
        None => format!("{id}-{}", received::not_a_picture(name.to_string())),
    };
    let path = part.with_file_name(&stored);
    std::fs::rename(part, &path)?;

    let bot = state.db.governing_bot(&session_id).ok().flatten();
    let folder = bot.and_then(|bot| received::own_folder(&state.db, &bot));
    let copy_name = match image {
        Some(ext) => format!("{}.{ext}", name.rsplit_once('.').map_or(name, |(stem, _)| stem)),
        None => received::not_a_picture(name.to_string()),
    };
    let mut kept = Vec::new();
    let mut unkept = None;
    if let Some(folder) = &folder {
        match received::keep(folder, received::APP_DIR, &copy_name, &std::fs::read(&path)?) {
            Ok(copy) => kept.push(copy),
            Err(why) => unkept = Some(received::not_kept_note(&why)),
        }
    }
    let shown = path.display().to_string();
    let mut files = vec![path.clone()];
    let mut lines = Vec::new();
    if image.is_some() {
        lines.push(shown.clone());
        lines.extend(kept.first().map(received::picture_note));
        lines.extend(unkept);
    } else {
        let place = match kept.first() {
            Some(_) => "saved in your folder at the path below",
            None => "saved at the path below",
        };
        let head = received::head("Attached file", name, size, place);
        lines.extend(unkept);
        lines.push(format!("[{head} Ref {session_id}/{stored}]"));
        lines.push(kept.first().map_or_else(|| shown.clone(), Kept::relative));
        // A locked bot reads documents with mahcode's own tool; the others
        // may be on an engine that cannot.
        let locked = crate::personal::policy_for(&state.db, session_id).is_some_and(|p| p.locked());
        let text = document::Kind::of(&path)
            .filter(|_| !locked)
            .and_then(|kind| document::extract(&path, kind).ok());
        if let Some(text) = text {
            let beside = match (&folder, kept.first()) {
                (Some(folder), Some(copy)) => {
                    let name = format!("{}.txt", copy.name);
                    received::keep(folder, received::APP_DIR, &name, text.as_bytes())
                        .ok()
                        .map(|extra| {
                            let at = extra.relative();
                            kept.push(extra);
                            at
                        })
                }
                _ => {
                    let at = PathBuf::from(format!("{shown}.txt"));
                    std::fs::write(&at, text).ok().map(|()| {
                        files.push(at.clone());
                        at.display().to_string()
                    })
                }
            };
            lines.extend(beside.map(|at| format!("[Its text, extracted, is at {at}]")));
        }
    }
    let record = AttachmentRecord {
        name: stored,
        path: shown,
        mime_type: media_type(image).to_string(),
        size: size as usize,
        lines,
    };
    Ok((record, files, kept))
}

#[cfg(test)]
#[path = "routes_uploads_tests.rs"]
mod tests;
