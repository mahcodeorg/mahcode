//! Image attachments for user messages sent from the web client.
//!
//! The TUI attaches an image by putting the absolute path of an image file
//! into the user message text; the OpenAI-compatible provider then inlines
//! every existing image path of the latest user turn as a base64 `image_url`
//! part (see `mahcode_provider::openai::find_image_files_in_text`). Remote
//! clients cannot reference files on the daemon host, so they first upload
//! the image here, receive its absolute daemon-side path, and append that path
//! to the message text exactly as the TUI would.
//!
//! - `POST /api/sessions/{id}/attachments` — JSON `{ "data": "<base64>",
//!   "mime_type"?: "image/png" }`; stores the image under
//!   `<transcripts>/attachments/<session_id>/<uuid>.<ext>` and answers `201`
//!   with [`AttachmentRecord`].
//! - `GET /api/sessions/{id}/attachments/{name}` — the stored image bytes,
//!   so clients can render thumbnails of sent messages.

use axum::{
    extract::{DefaultBodyLimit, Path, State},
    http::{HeaderValue, StatusCode, header},
    response::{IntoResponse, Json, Response},
    routing::{MethodRouter, get, post},
};
use base64::Engine;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::error::ServerError;
use crate::routes::{AppState, parse_session_id};

/// Maximum decoded image size accepted by the upload route (10 MiB), matching
/// the provider's inline limit for image files.
pub const MAX_ATTACHMENT_BYTES: usize = 10 * 1024 * 1024;
/// Request body cap for uploads: base64 (4/3) of the image plus JSON framing.
const MAX_UPLOAD_BODY: usize = MAX_ATTACHMENT_BYTES / 3 * 4 + 64 * 1024;

/// Upload request body.
#[derive(Debug, Deserialize)]
pub struct UploadAttachmentRequest {
    /// Standard base64 of the image bytes (a `data:` URL prefix is tolerated).
    pub data: String,
    /// Client-declared media type; informational, the stored type is sniffed.
    #[serde(default)]
    pub mime_type: Option<String>,
}

/// A stored attachment.
#[derive(Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct AttachmentRecord {
    /// File name (`<uuid>.<ext>`), used by the download route.
    pub name: String,
    /// Absolute daemon-side path to put into the user message text.
    pub path: String,
    /// Sniffed media type.
    pub mime_type: String,
    /// Stored size in bytes.
    pub size: usize,
}

/// Routes for uploading and downloading session attachments.
pub(crate) fn upload_route() -> MethodRouter<AppState> {
    post(upload_attachment).layer(DefaultBodyLimit::max(MAX_UPLOAD_BODY))
}

pub(crate) fn download_route() -> MethodRouter<AppState> {
    get(download_attachment)
}

/// Media type and file extension of a supported image, from its magic bytes.
pub fn sniff_image(bytes: &[u8]) -> Option<(&'static str, &'static str)> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some(("image/png", "png"))
    } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some(("image/jpeg", "jpg"))
    } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        Some(("image/gif", "gif"))
    } else if bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        Some(("image/webp", "webp"))
    } else {
        None
    }
}

/// Media type for a stored attachment name, or `None` when the name is not
/// one this module produces (`<uuid>.<png|jpg|gif|webp>`).
pub fn attachment_mime(name: &str) -> Option<&'static str> {
    let (stem, ext) = name.rsplit_once('.')?;
    Uuid::parse_str(stem).ok()?;
    if stem.len() != 36 {
        return None;
    }
    match ext {
        "png" => Some("image/png"),
        "jpg" => Some("image/jpeg"),
        "gif" => Some("image/gif"),
        "webp" => Some("image/webp"),
        _ => None,
    }
}

fn decode_payload(data: &str) -> Result<Vec<u8>, ServerError> {
    let encoded = match data.split_once(";base64,") {
        Some((prefix, rest)) if prefix.starts_with("data:") => rest,
        _ => data,
    };
    let encoded = encoded.trim();
    if encoded.len() > MAX_UPLOAD_BODY {
        return Err(ServerError::BadRequest("attachment is too large".into()));
    }
    base64::engine::general_purpose::STANDARD
        .decode(encoded)
        .map_err(|_| ServerError::BadRequest("attachment data is not valid base64".into()))
}

async fn upload_attachment(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(body): Json<UploadAttachmentRequest>,
) -> Result<Response, ServerError> {
    let session_id = parse_session_id(&id)?;
    if state.db.get_session(&session_id)?.is_none() {
        return Err(ServerError::NotFoundSession(id));
    }
    let bytes = decode_payload(&body.data)?;
    if bytes.is_empty() {
        return Err(ServerError::BadRequest("attachment is empty".into()));
    }
    if bytes.len() > MAX_ATTACHMENT_BYTES {
        return Err(ServerError::BadRequest(format!(
            "attachment exceeds {} MiB",
            MAX_ATTACHMENT_BYTES / (1024 * 1024)
        )));
    }
    let Some((mime_type, ext)) = sniff_image(&bytes) else {
        return Err(ServerError::BadRequest(
            "unsupported attachment type (png, jpeg, gif, webp)".into(),
        ));
    };
    let dir = state.transcript_mgr.attachments_dir(&session_id);
    tokio::fs::create_dir_all(&dir).await?;
    let name = format!("{}.{ext}", Uuid::new_v4());
    let path = std::path::absolute(dir.join(&name))?;
    tokio::fs::write(&path, &bytes).await?;
    let record = AttachmentRecord {
        name,
        path: path.to_string_lossy().into_owned(),
        mime_type: mime_type.to_string(),
        size: bytes.len(),
    };
    Ok((StatusCode::CREATED, Json(record)).into_response())
}

async fn download_attachment(
    State(state): State<AppState>,
    Path((id, name)): Path<(String, String)>,
) -> Result<Response, ServerError> {
    let session_id = parse_session_id(&id)?;
    let Some(mime_type) = attachment_mime(&name) else {
        return Err(ServerError::BadRequest(format!(
            "invalid attachment name: {name}"
        )));
    };
    let path = state.transcript_mgr.attachments_dir(&session_id).join(&name);
    let bytes = match tokio::fs::read(&path).await {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok((
                StatusCode::NOT_FOUND,
                Json(serde_json::json!({ "error": "attachment not found" })),
            )
                .into_response());
        }
        Err(error) => return Err(error.into()),
    };
    let mut response = bytes.into_response();
    let headers = response.headers_mut();
    headers.insert(header::CONTENT_TYPE, HeaderValue::from_static(mime_type));
    headers.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, max-age=31536000, immutable"),
    );
    Ok(response)
}
