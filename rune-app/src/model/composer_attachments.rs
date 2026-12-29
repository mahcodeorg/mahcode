//! Composer file and picture attachments: validation, limits, and per-chat state.
//! Mirrors `frontend/src/lib/attachments.ts`.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use super::composer_prepare::{prepare_pasted, prepare_path};

/// Maximum attachments allowed on one message.
pub const MAX_ATTACHMENTS: usize = 20;
/// Largest file that can be attached (30 MB).
pub const MAX_FILE_BYTES: u64 = 30 * 1024 * 1024;
/// Longest side of a picture after downscaling.
pub const MAX_DIMENSION: u32 = 2048;
/// Target upload byte cap for pictures (2.75 MB).
pub const MAX_UPLOAD_BYTES: usize = 2_883_584;

/// Upload lifecycle of one composer attachment.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UploadPhase {
    Preparing,
    Ready,
    Uploading,
    Done,
    Failed(String),
}

/// Server-stored attachment result kept for resend.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoredUpload {
    pub session_id: String,
    pub name: String,
    pub lines: Vec<String>,
}

/// Picture bytes (for thumbnail + upload), ordinary file reference, or preparing placeholder.
#[derive(Clone, Debug)]
pub enum AttachmentKind {
    Preparing,
    Picture {
        bytes: Arc<[u8]>,
        mime: String,
        dims: [u32; 2],
    },
    File {
        path: Option<PathBuf>,
        bytes: Option<Arc<[u8]>>,
        mime: String,
    },
}

/// One attachment waiting in a chat's composer.
#[derive(Clone, Debug)]
pub struct ComposerAttachment {
    pub id: String,
    pub name: String,
    pub size: u64,
    pub kind: AttachmentKind,
    pub phase: UploadPhase,
    pub progress: f32,
    pub stored: Option<StoredUpload>,
    pub upload_id: Option<String>,
}

impl ComposerAttachment {
    pub fn is_picture(&self) -> bool {
        matches!(self.kind, AttachmentKind::Picture { .. })
    }
}

/// Per-chat composer attachments and inline validation/upload errors.
#[derive(Clone, Debug, Default)]
pub struct ChatAttachments {
    pub items: Vec<ComposerAttachment>,
    pub errors: Vec<String>,
}

/// Result of validating and adding files to a chat's attachments.
#[derive(Debug, Default)]
pub struct AddResult {
    pub attachments: Vec<ComposerAttachment>,
    pub errors: Vec<String>,
}

/// Human-readable file size matching `formatSize` in `attachments.ts`.
pub fn format_size(bytes: u64) -> String {
    if bytes < 1024 {
        return format!("{bytes} B");
    }
    if bytes < 1024 * 1024 {
        return format!("{} KB", bytes.div_ceil(1024));
    }
    let mb = bytes as f64 / (1024.0 * 1024.0);
    if mb < 10.0 {
        format!("{mb:.1} MB")
    } else {
        format!("{} MB", mb.ceil() as u64)
    }
}

/// Reason a file cannot be attached, matching `rejectReason` in `attachments.ts`.
pub fn reject_reason(name: &str, size: u64) -> Option<String> {
    let label = if name.is_empty() { "File" } else { name };
    if size == 0 {
        return Some(format!("{label} is empty."));
    }
    if size > MAX_FILE_BYTES {
        let mb = size.div_ceil(1024 * 1024);
        let limit_mb = MAX_FILE_BYTES / (1024 * 1024);
        return Some(format!(
            "{label} is {mb} MB. Files can be up to {limit_mb} MB."
        ));
    }
    None
}

/// Reason a folder cannot be attached, matching `folderReason` in `attachments.ts`.
pub fn folder_reason(name: &str) -> String {
    let label = if name.is_empty() { "That" } else { name };
    format!("{label} is a folder. Attach the files inside it instead.")
}

/// Reason extra files were skipped, matching `addFiles` in `attachments.ts`.
pub fn too_many_reason(skipped: usize) -> String {
    format!("Up to {MAX_ATTACHMENTS} files per message ({skipped} not added).")
}

/// Message text with the lines of the uploaded files appended after it.
pub fn build_message_content(text: &str, lines: &[String]) -> String {
    let body = text.trim();
    if lines.is_empty() {
        return body.to_owned();
    }
    if body.is_empty() {
        lines.join("\n")
    } else {
        format!("{body}\n\n{}", lines.join("\n"))
    }
}

/// True if the filename extension is one of the model-accepted image types.
pub fn is_accepted_image_ext(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|ext| {
            matches!(
                ext.to_ascii_lowercase().as_str(),
                "png" | "jpg" | "jpeg" | "gif" | "webp"
            )
        })
}

pub(crate) fn sniff_image_mime(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("image/png")
    } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some("image/jpeg")
    } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        Some("image/gif")
    } else if bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        Some("image/webp")
    } else {
        None
    }
}

/// Validates and prepares local file `paths` to append onto `current`.
pub fn add_paths(current: &[ComposerAttachment], paths: &[PathBuf]) -> AddResult {
    let mut attachments = current.to_vec();
    let mut errors = Vec::new();
    let mut skipped = 0usize;

    for path in paths {
        if attachments.len() >= MAX_ATTACHMENTS {
            // Still validate folder / empty / > 30 MB first? Match web: rejectReason before limit.
            let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("file");
            if let Ok(meta) = std::fs::metadata(path) {
                if meta.is_dir() {
                    errors.push(folder_reason(name));
                    continue;
                }
                if let Some(reason) = reject_reason(name, meta.len()) {
                    errors.push(reason);
                    continue;
                }
            }
            skipped += 1;
            continue;
        }
        let id = uuid::Uuid::new_v4().to_string();
        match prepare_path(id, path) {
            Ok(att) => attachments.push(att),
            Err(err) => errors.push(err),
        }
    }

    if skipped > 0 {
        errors.push(too_many_reason(skipped));
    }
    AddResult {
        attachments,
        errors,
    }
}

/// Validates and adds a pasted PNG image onto `current`.
pub fn add_pasted_image(
    current: &[ComposerAttachment],
    png_bytes: Vec<u8>,
    dims: [u32; 2],
) -> AddResult {
    let mut attachments = current.to_vec();
    let mut errors = Vec::new();
    if attachments.len() >= MAX_ATTACHMENTS {
        let name = "pasted-image.png";
        if let Some(reason) = reject_reason(name, png_bytes.len() as u64) {
            errors.push(reason);
        } else {
            errors.push(too_many_reason(1));
        }
    } else {
        let id = uuid::Uuid::new_v4().to_string();
        match prepare_pasted(id, png_bytes, dims) {
            Ok(att) => attachments.push(att),
            Err(err) => errors.push(err),
        }
    }
    AddResult {
        attachments,
        errors,
    }
}
