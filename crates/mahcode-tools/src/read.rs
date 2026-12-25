//! `read` tool.
//!
//! Reads a file (numbered lines, optional offset/limit) or lists a
//! directory, constrained to the caller's workspace directory.

use std::fs::{self, File};
use std::io::{BufRead, BufReader, Read};
use std::path::Path;

use serde::Deserialize;
use serde_json::json;

use crate::document::{self, Kind};
use crate::path::resolve_path_with_permission;

use mahcode_core::{ImageAttachment, ToolResult};
use mahcode_core::tool::{AsyncTool, BoxFuture, PermissionCapability, ToolContext, ToolError};

const DEFAULT_READ_LINES: usize = 2_000;
const MAX_READ_LINES: usize = 2_000;
const MAX_READ_LINE_CHARS: usize = 2_000;
const MAX_READ_LINE_BYTES: usize = MAX_READ_LINE_CHARS * 4;
const MAX_READ_OUTPUT_BYTES: usize = 50 * 1024;
const READ_CANCEL_POLL_INTERVAL: usize = 128;

// ---------------------------------------------------------------------------
// ReadArgs
// ---------------------------------------------------------------------------

/// Arguments accepted by the [`ReadTool`].
#[derive(Debug, Deserialize)]
pub struct ReadArgs {
    /// File or directory path. Relative paths start at the active workspace;
    /// paths outside it require read permission.
    pub path: String,
    /// The 1-based line number to start reading from (inclusive).
    pub offset: Option<usize>,
    /// Maximum number of lines to read.
    pub limit: Option<usize>,
}

// ---------------------------------------------------------------------------
// ReadTool
// ---------------------------------------------------------------------------

/// `read` tool.
///
/// Reads a file or lists a directory, resolved relative to the tool
/// context's workspace directory. Paths that escape the workspace are
/// rejected.
#[derive(Debug, Default, Clone, Copy)]
pub struct ReadTool;

impl AsyncTool for ReadTool {
    fn name(&self) -> &str {
        "read"
    }

    fn description(&self) -> &str {
        "Read a file or list a directory. Relative paths are resolved from the active workspace (for example `src/main.rs` or `.mc/skills`); `~` expands to the current user's home. Access outside the workspace pauses for read permission. Use the `skill` tool's list/load actions to discover and read installed skills. File reads stream numbered lines with offset/limit pagination and are capped at 2000 lines, 2000 characters per line, and 50 KiB per result; directory reads list entries. PNG, JPEG, GIF and WebP files up to 512 KiB are returned as images. PDF, DOCX, XLSX, PPTX, ODT, ODS, ODP and RTF files are returned as their extracted text, paged the same way; read them with this tool."
    }

    fn parameters_schema(&self) -> serde_json::Value {
        json!({
            "type": "object",
            "properties": {
                "path": {
                    "type": "string",
                    "description": "File or directory path. Relative paths start at the active workspace root (examples: `src/main.rs`, `.mc/skills`). Absolute paths and `~` home paths are canonicalized; if they resolve outside the workspace, the tool pauses for read permission. Use the `skill` tool to discover or load installed skills."
                },
                "offset": {
                    "type": "integer",
                    "description": "The 1-based line number to start reading from (inclusive). Defaults to 1."
                },
                "limit": {
                    "type": "integer",
                    "description": "Maximum number of lines to read (default and maximum 2000). Output is also capped at 50 KiB; a continuation offset is returned when truncated."
                }
            },
            "required": ["path"]
        })
    }

    fn execute<'a>(
        &'a self,
        ctx: &'a ToolContext,
        call_id: &'a str,
        params: serde_json::Value,
    ) -> BoxFuture<'a, Result<ToolResult, ToolError>> {
        Box::pin(async move {
            if ctx.is_cancelled() {
                return Err(ToolError::Cancelled);
            }

            let original_arguments = params.clone();
            let args: ReadArgs = serde_json::from_value(params).map_err(|e| {
                ToolError::InvalidArguments(format!("failed to parse read arguments: {e}"))
            })?;

            let resolved = resolve_path_with_permission(
                ctx,
                call_id,
                self.name(),
                original_arguments,
                &args.path,
                PermissionCapability::Read,
            )
            .await?;

            if ctx.is_cancelled() {
                return Err(ToolError::Cancelled);
            }

            let mut images = Vec::new();
            let output = match fs::metadata(&resolved) {
                Ok(metadata) if metadata.is_dir() => {
                    list_directory(&resolved).map_err(ToolError::ExecutionFailed)?
                }
                Ok(metadata) if metadata.is_file() => {
                    if is_image_path(&resolved) {
                        let (text, image) = read_image_file(&resolved)?;
                        images.extend(image);
                        text
                    } else if let Some(kind) = Kind::of(&resolved) {
                        let offset = args.offset.unwrap_or(1).max(1);
                        let limit = args.limit.unwrap_or(DEFAULT_READ_LINES).clamp(1, MAX_READ_LINES);
                        read_document(&resolved, kind, offset, limit, ctx).await?
                    } else if let Some(note) = binary_note(&resolved, metadata.len()) {
                        note
                    } else {
                        let offset = args.offset.unwrap_or(1).max(1);
                        let limit = args
                            .limit
                            .unwrap_or(DEFAULT_READ_LINES)
                            .clamp(1, MAX_READ_LINES);
                        read_file_lines(&resolved, offset, limit, ctx)?
                    }
                }
                Ok(_) => {
                    return Ok(ToolResult {
                        call_id: call_id.to_string(),
                        output: format!(
                            "Error: '{}' is not a regular file or directory",
                            args.path
                        ),
                        is_error: true,
                        images: Vec::new(),
                    });
                }
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                    return Ok(ToolResult {
                        call_id: call_id.to_string(),
                        output: format!("Error: file or directory not found: {}", args.path),
                        is_error: true,
                        images: Vec::new(),
                    });
                }
                Err(e) => {
                    return Err(ToolError::ExecutionFailed(format!(
                        "failed to stat '{}': {e}",
                        args.path
                    )));
                }
            };

            Ok(ToolResult {
                call_id: call_id.to_string(),
                output,
                is_error: false,
                images,
            })
        })
    }
}

// ---------------------------------------------------------------------------
// File reading
// ---------------------------------------------------------------------------

/// Read `path` as text and return lines `[start, end)` numbered from `offset`.
fn read_file_lines(
    path: &Path,
    offset: usize,
    limit: usize,
    ctx: &ToolContext,
) -> Result<String, ToolError> {
    let file = File::open(path).map_err(|e| {
        ToolError::ExecutionFailed(format!("failed to read file '{}': {e}", path.display()))
    })?;
    page_lines(&mut BufReader::new(file), path, offset, limit, ctx)
}

/// A document's extracted text, paged like a text file.
async fn read_document(
    path: &Path,
    kind: Kind,
    offset: usize,
    limit: usize,
    ctx: &ToolContext,
) -> Result<String, ToolError> {
    let owned = path.to_path_buf();
    let text = tokio::task::spawn_blocking(move || document::extract(&owned, kind))
        .await
        .map_err(|e| ToolError::ExecutionFailed(format!("failed to read the document: {e}")))?;
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let text = text.map_err(|why| {
        ToolError::ExecutionFailed(format!("No text could be read from {name} ({}): {why}.", kind.label()))
    })?;
    let total = text.lines().count();
    let page = page_lines(&mut text.as_bytes(), path, offset, limit, ctx)?;
    Ok(format!("[Text of {name} ({}), {total} lines]\n{page}", kind.label()))
}

/// A short description of a file that is not text, instead of its bytes.
fn binary_note(path: &Path, size: u64) -> Option<String> {
    let mut head = Vec::new();
    File::open(path).ok()?.take(8 * 1024).read_to_end(&mut head).ok()?;
    if !head.contains(&0) {
        return None;
    }
    let kind = [
        (&b"PK\x03\x04"[..], "ZIP archive"),
        (b"\x1f\x8b", "gzip archive"),
        (b"\x7fELF", "program"),
        (b"MZ", "Windows program"),
        (b"SQLite format 3", "SQLite database"),
        (b"\xd0\xcf\x11\xe0", "old Office document (.doc/.xls/.ppt)"),
        (b"ID3", "audio"),
        (b"OggS", "audio or video"),
        (b"RIFF", "audio or video"),
    ]
    .iter()
    .find(|(magic, _)| head.starts_with(magic))
    .map(|(_, kind)| *kind)
    .or_else(|| (head.get(4..8) == Some(b"ftyp")).then_some("video, audio or HEIC picture"))
    .unwrap_or("unknown type");
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    Some(format!(
        "[{name} is a binary file ({kind}, {size} bytes), so it cannot be shown as text. read shows text, images, PDF, Office, OpenDocument and RTF files.]\n"
    ))
}

fn page_lines(
    reader: &mut impl BufRead,
    path: &Path,
    offset: usize,
    limit: usize,
    ctx: &ToolContext,
) -> Result<String, ToolError> {
    let mut line_number = 1usize;

    while line_number < offset {
        if ctx.is_cancelled() {
            return Err(ToolError::Cancelled);
        }
        let (_, _, eof) =
            read_bounded_line(reader, MAX_READ_LINE_BYTES, ctx).map_err(|e| {
                if e.kind() == std::io::ErrorKind::Interrupted {
                    ToolError::Cancelled
                } else {
                    ToolError::ExecutionFailed(format!(
                        "failed to read file '{}': {e}",
                        path.display()
                    ))
                }
            })?;
        if eof {
            return Ok(String::new());
        }
        line_number = line_number.saturating_add(1);
    }

    let mut output = String::with_capacity(MAX_READ_OUTPUT_BYTES.min(limit * 80));
    let mut returned = 0usize;
    let mut next_offset = None;
    loop {
        if ctx.is_cancelled() {
            return Err(ToolError::Cancelled);
        }
        let (line, line_truncated, eof) = read_bounded_line(reader, MAX_READ_LINE_BYTES, ctx)
            .map_err(|e| {
                if e.kind() == std::io::ErrorKind::Interrupted {
                    ToolError::Cancelled
                } else {
                    ToolError::ExecutionFailed(format!(
                        "failed to read file '{}': {e}",
                        path.display()
                    ))
                }
            })?;
        if eof && line.is_empty() {
            break;
        }

        if returned >= limit {
            next_offset = Some(line_number);
            break;
        }

        let content = line.strip_suffix('\n').unwrap_or(&line);
        let content = content.strip_suffix('\r').unwrap_or(content);
        let clipped = line_truncated || content.chars().count() > MAX_READ_LINE_CHARS;
        let content = truncate_chars(content, MAX_READ_LINE_CHARS);
        let mut rendered = format!("{line_number}: {content}\n");
        if clipped {
            rendered.push_str(&format!("[Line {line_number} clipped to {MAX_READ_LINE_CHARS} characters; remainder omitted.]\n"));
        }
        let marker_reserve = 96;
        if output
            .len()
            .saturating_add(rendered.len())
            .saturating_add(marker_reserve)
            > MAX_READ_OUTPUT_BYTES
        {
            next_offset = Some(line_number);
            break;
        }
        output.push_str(&rendered);
        returned += 1;
        line_number = line_number.saturating_add(1);
        if returned % READ_CANCEL_POLL_INTERVAL == 0 && ctx.is_cancelled() {
            return Err(ToolError::Cancelled);
        }
        if eof {
            break;
        }
    }

    if let Some(next) = next_offset {
        output.push_str(&format!(
            "\n[Output truncated. Continue reading with offset: {next}]"
        ));
    }
    Ok(output)
}

/// Read and drain one physical line while retaining at most the requested
/// number of bytes. A huge minified line therefore cannot allocate without bound.
fn read_bounded_line(
    reader: &mut impl BufRead,
    max_bytes: usize,
    ctx: &ToolContext,
) -> std::io::Result<(String, bool, bool)> {
    let mut bytes = Vec::with_capacity(max_bytes.min(8 * 1024));
    let mut truncated = false;
    let mut eof = false;
    loop {
        if ctx.is_cancelled() {
            return Err(std::io::Error::from(std::io::ErrorKind::Interrupted));
        }
        let available = reader.fill_buf()?;
        if available.is_empty() {
            eof = true;
            break;
        }
        let newline = available.iter().position(|byte| *byte == b'\n');
        let consumed = newline.map_or(available.len(), |index| index + 1);
        let retain = consumed.min(max_bytes.saturating_sub(bytes.len()));
        bytes.extend_from_slice(&available[..retain]);
        truncated |= retain < consumed;
        reader.consume(consumed);
        if newline.is_some() {
            break;
        }
    }
    let line = match std::str::from_utf8(&bytes) {
        Ok(_) => String::from_utf8(bytes).expect("validated UTF-8"),
        Err(error) if error.error_len().is_none() => {
            bytes.truncate(error.valid_up_to());
            String::from_utf8(bytes).expect("valid UTF-8 prefix")
        }
        Err(error) => return Err(std::io::Error::new(std::io::ErrorKind::InvalidData, error)),
    };
    Ok((line, truncated, eof))
}

fn truncate_chars(value: &str, max_chars: usize) -> &str {
    value
        .char_indices()
        .nth(max_chars)
        .map_or(value, |(index, _)| &value[..index])
}

// ---------------------------------------------------------------------------
// Directory listing
// ---------------------------------------------------------------------------

/// Return the sorted contents of `path` as a directory listing, marking
/// subdirectories with a trailing `[dir]` indicator.
fn list_directory(path: &Path) -> Result<String, String> {
    let mut entries: Vec<String> = fs::read_dir(path)
        .map_err(|e| format!("failed to read directory '{}': {e}", path.display()))?
        .filter_map(|entry| entry.ok())
        .map(|entry| {
            let name = entry.file_name().to_string_lossy().to_string();
            if entry.path().is_dir() {
                format!("{name}[dir]")
            } else {
                name
            }
        })
        .collect();
    entries.sort();
    Ok(entries.join("\n") + "\n")
}

// ---------------------------------------------------------------------------
// Image inspection and OCR
// ---------------------------------------------------------------------------

fn is_image_path(path: &Path) -> bool {
    let Some(ext) = path.extension().and_then(|s| s.to_str()) else {
        return false;
    };
    matches!(
        ext.to_ascii_lowercase().as_str(),
        "png" | "jpg" | "jpeg" | "webp" | "gif" | "bmp" | "ico" | "tiff"
    )
}

/// Largest image file attached to the result.
const MAX_ATTACHED_IMAGE_BYTES: u64 = 512 * 1024;

/// The text describing an image file, and the image itself when a model can be
/// sent it.
fn read_image_file(path: &Path) -> Result<(String, Option<ImageAttachment>), ToolError> {
    let failed = |e: std::io::Error| {
        ToolError::ExecutionFailed(format!("failed to read image file '{}': {e}", path.display()))
    };
    let size_bytes = fs::metadata(path).map_err(failed)?.len();
    let ext = path
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("image")
        .to_ascii_lowercase();
    let bytes = if size_bytes <= MAX_ATTACHED_IMAGE_BYTES {
        Some(fs::read(path).map_err(failed)?)
    } else {
        None
    };
    // Providers reject a whole request over a mislabelled or unknown image, so
    // the type comes from the content.
    let sniffed = bytes.as_deref().and_then(sniff_media_type);
    let mime = sniffed.unwrap_or(match ext.as_str() {
        "jpg" | "jpeg" => "image/jpeg",
        "png" => "image/png",
        "webp" => "image/webp",
        "gif" => "image/gif",
        "bmp" => "image/bmp",
        "ico" => "image/x-icon",
        "tiff" => "image/tiff",
        _ => "application/octet-stream",
    });

    let dimensions = get_image_dimensions(path);
    let ocr_text = run_ocr_if_available(path);

    let mut out = format!(
        "[Image: {} ({}, {} bytes{})]\n",
        path.display(),
        mime,
        size_bytes,
        dimensions
            .map(|(w, h)| format!(", {}x{}px", w, h))
            .unwrap_or_default()
    );

    if let Some(text) = ocr_text {
        let trimmed = text.trim();
        if !trimmed.is_empty() {
            out.push_str("\n--- Extracted Text (OCR) ---\n");
            out.push_str(trimmed);
            out.push_str("\n----------------------------\n");
        } else {
            out.push_str("\n[OCR: No text detected in this image]\n");
        }
    }

    let image = bytes.zip(sniffed).map(|(bytes, media_type)| {
        use base64::Engine;
        ImageAttachment {
            media_type: media_type.to_string(),
            data: base64::engine::general_purpose::STANDARD.encode(bytes),
        }
    });
    if image.is_none() {
        out.push_str("[Image not attached: only PNG, JPEG, GIF and WebP up to 512 KiB can be viewed.]\n");
    }

    Ok((out, image))
}

/// The media type of the image formats every provider accepts.
fn sniff_media_type(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("image/png")
    } else if bytes.starts_with(b"\xff\xd8\xff") {
        Some("image/jpeg")
    } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        Some("image/gif")
    } else if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") {
        Some("image/webp")
    } else {
        None
    }
}

fn get_image_dimensions(path: &Path) -> Option<(u32, u32)> {
    #[cfg(not(target_os = "macos"))]
    let _ = path;
    #[cfg(target_os = "macos")]
    {
        use mahcode_core::ScrubSensitiveEnv;
        use std::process::Command;
        let output = Command::new("sips")
            .scrub_sensitive_env()
            .arg("-g")
            .arg("pixelWidth")
            .arg("-g")
            .arg("pixelHeight")
            .arg(path)
            .output()
            .ok()?;
        if output.status.success() {
            let s = String::from_utf8_lossy(&output.stdout);
            let mut width = None;
            let mut height = None;
            for line in s.lines() {
                let trimmed = line.trim();
                if let Some(rest) = trimmed.strip_prefix("pixelWidth:") {
                    width = rest.trim().parse::<u32>().ok();
                } else if let Some(rest) = trimmed.strip_prefix("pixelHeight:") {
                    height = rest.trim().parse::<u32>().ok();
                }
            }
            if let (Some(w), Some(h)) = (width, height) {
                return Some((w, h));
            }
        }
    }
    None
}

/// The file name is data to the script, never part of its source: a name can
/// hold quotes and `\(...)`, which Swift would run.
#[cfg(any(target_os = "macos", test))]
const OCR_SCRIPT: &str = r#"
import Vision
import Foundation

let path = ProcessInfo.processInfo.environment["MAHCODE_OCR_PATH"]!
let imageURL = URL(fileURLWithPath: path)
let request = VNRecognizeTextRequest { (request, error) in
    guard let observations = request.results as? [VNRecognizedTextObservation] else { return }
    for o in observations {
        if let top = o.topCandidates(1).first { print(top.string) }
    }
}
request.recognitionLevel = .accurate
let handler = VNImageRequestHandler(url: imageURL, options: [:])
try? handler.perform([request])
"#;
#[cfg(any(target_os = "macos", test))]
const OCR_PATH_VAR: &str = "MAHCODE_OCR_PATH";

fn run_ocr_if_available(path: &Path) -> Option<String> {
    #[cfg(not(target_os = "macos"))]
    let _ = path;
    #[cfg(target_os = "macos")]
    {
        use mahcode_core::ScrubSensitiveEnv;
        use std::process::Command;
        let output = Command::new("swift")
            .scrub_sensitive_env()
            .arg("-e")
            .arg(OCR_SCRIPT)
            .env(OCR_PATH_VAR, path)
            .output()
            .ok()?;
        if output.status.success() {
            let text = String::from_utf8_lossy(&output.stdout).to_string();
            return Some(text);
        }
    }
    None
}

#[cfg(test)]
#[path = "read_tests.rs"]
mod read_tests;
