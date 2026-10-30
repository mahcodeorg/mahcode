//! OpenCode-equivalent `read` tool.
//!
//! Reads a file (numbered lines, optional offset/limit) or lists a
//! directory, constrained to the caller's workspace directory.

use std::fs::{self, File};
use std::io::{BufRead, BufReader};
use std::path::Path;

use serde::Deserialize;
use serde_json::json;

use crate::path::resolve_path_with_permission;

use mahcode_core::ToolResult;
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

/// OpenCode-equivalent `read` tool.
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
        "Read a file or list a directory. Relative paths are resolved from the active workspace (for example `src/main.rs` or `.mc/skills`); `~` expands to the current user's home. Access outside the workspace pauses for read permission. Use the `skill` tool's list/load actions to discover and read installed skills. File reads stream numbered lines with offset/limit pagination and are capped at 2000 lines, 2000 characters per line, and 50 KiB per result; directory reads list entries."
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

            let output = match fs::metadata(&resolved) {
                Ok(metadata) if metadata.is_dir() => {
                    list_directory(&resolved).map_err(ToolError::ExecutionFailed)?
                }
                Ok(metadata) if metadata.is_file() => {
                    let offset = args.offset.unwrap_or(1).max(1);
                    let limit = args
                        .limit
                        .unwrap_or(DEFAULT_READ_LINES)
                        .clamp(1, MAX_READ_LINES);
                    read_file_lines(&resolved, offset, limit, ctx)?
                }
                Ok(_) => {
                    return Ok(ToolResult {
                        call_id: call_id.to_string(),
                        output: format!(
                            "Error: '{}' is not a regular file or directory",
                            args.path
                        ),
                        is_error: true,
                    });
                }
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                    return Ok(ToolResult {
                        call_id: call_id.to_string(),
                        output: format!("Error: file or directory not found: {}", args.path),
                        is_error: true,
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
    let mut reader = BufReader::new(file);
    let mut line_number = 1usize;

    while line_number < offset {
        if ctx.is_cancelled() {
            return Err(ToolError::Cancelled);
        }
        let (_, _, eof) =
            read_bounded_line(&mut reader, MAX_READ_LINE_BYTES, ctx).map_err(|e| {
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
        let (line, line_truncated, eof) = read_bounded_line(&mut reader, MAX_READ_LINE_BYTES, ctx)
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

#[cfg(test)]
#[path = "read_tests.rs"]
mod read_tests;
