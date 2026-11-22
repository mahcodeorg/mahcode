//! Serves image files that agents produced on the daemon host (for example a
//! screenshot tool writing `/tmp/shot.png`) so GUI clients can render them.
//!
//! `GET /api/sessions/{id}/image?path=<absolute path>`
//!
//! The path is only served when it is absolute, free of `..` components, and
//! appears verbatim in the stored content of this session (or a direct child
//! session). The file must be a regular file of at most
//! [`MAX_ATTACHMENT_BYTES`] whose magic bytes identify a png/jpeg/gif/webp.

use std::path::{Component, Path as FsPath};

use axum::{
    extract::{Path, Query, State},
    http::{HeaderValue, StatusCode, header},
    response::{IntoResponse, Json, Response},
    routing::{MethodRouter, get},
};
use serde::Deserialize;

use crate::error::ServerError;
use crate::routes::{AppState, parse_session_id};
use crate::routes_attachments::{MAX_ATTACHMENT_BYTES, sniff_image};

/// Query string of the image preview route.
#[derive(Debug, Deserialize)]
pub struct ImageQuery {
    pub path: String,
}

pub(crate) fn image_route() -> MethodRouter<AppState> {
    get(serve_image)
}

fn not_found(message: &str) -> Response {
    (
        StatusCode::NOT_FOUND,
        Json(serde_json::json!({ "error": message })),
    )
        .into_response()
}

/// Validates the requested path syntactically, before any filesystem access.
pub(crate) fn validate_image_path(path: &str) -> Result<&FsPath, ServerError> {
    if path.contains('\0') {
        return Err(ServerError::BadRequest("path contains NUL".into()));
    }
    let fs_path = FsPath::new(path);
    if !fs_path.is_absolute() {
        return Err(ServerError::BadRequest("path must be absolute".into()));
    }
    if fs_path.components().any(|c| matches!(c, Component::ParentDir)) {
        return Err(ServerError::BadRequest("path must not contain `..`".into()));
    }
    Ok(fs_path)
}

async fn serve_image(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(query): Query<ImageQuery>,
) -> Result<Response, ServerError> {
    let session_id = parse_session_id(&id)?;
    let fs_path = validate_image_path(&query.path)?;
    if state.db.get_session(&session_id)?.is_none() {
        return Ok(not_found("session not found"));
    }
    if !state.db.session_mentions_text(&session_id, &query.path)? {
        return Ok(not_found("image not referenced by session"));
    }
    let Ok(canonical) = tokio::fs::canonicalize(fs_path).await else {
        return Ok(not_found("image not found"));
    };
    let Ok(metadata) = tokio::fs::metadata(&canonical).await else {
        return Ok(not_found("image not found"));
    };
    if !metadata.is_file() {
        return Ok(not_found("image not found"));
    }
    if metadata.len() > MAX_ATTACHMENT_BYTES as u64 {
        return Ok((
            StatusCode::PAYLOAD_TOO_LARGE,
            Json(serde_json::json!({ "error": "image exceeds 10 MiB" })),
        )
            .into_response());
    }
    let bytes = match tokio::fs::read(&canonical).await {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(not_found("image not found"));
        }
        Err(error) => return Err(error.into()),
    };
    if bytes.len() > MAX_ATTACHMENT_BYTES {
        return Ok((
            StatusCode::PAYLOAD_TOO_LARGE,
            Json(serde_json::json!({ "error": "image exceeds 10 MiB" })),
        )
            .into_response());
    }
    let Some((mime_type, _)) = sniff_image(&bytes) else {
        return Ok(not_found("not an image"));
    };
    let mut response = bytes.into_response();
    let headers = response.headers_mut();
    headers.insert(header::CONTENT_TYPE, HeaderValue::from_static(mime_type));
    headers.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, max-age=60"),
    );
    Ok(response)
}
