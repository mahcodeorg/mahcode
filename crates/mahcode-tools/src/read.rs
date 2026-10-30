//! OpenCode-equivalent `read` tool.
//!
//! Reads a file (numbered lines, optional offset/limit) or lists a
//! directory, constrained to the caller's workspace directory.

use std::fmt::Write as FmtWrite;
use std::fs;
use std::path::Path;

use serde::Deserialize;
use serde_json::json;

use crate::path::resolve_path_with_permission;

use mahcode_core::ToolResult;
use mahcode_core::tool::{AsyncTool, BoxFuture, PermissionCapability, ToolContext, ToolError};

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
        "Read a file or list a directory. Relative paths are resolved from the active workspace (for example `src/main.rs` or `.mc/skills`); `~` expands to the current user's home. Access outside the workspace pauses for read permission. Use the `skill` tool's list/load actions to discover and read installed skills. File reads return numbered lines and support offset/limit; directory reads list entries."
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
                    "description": "Maximum number of lines to read. Defaults to 2000."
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
                    let offset = args.offset.unwrap_or(1);
                    let limit = args.limit.unwrap_or(2000);
                    read_file_lines(&resolved, offset, limit).map_err(ToolError::ExecutionFailed)?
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
fn read_file_lines(path: &Path, offset: usize, limit: usize) -> Result<String, String> {
    let content = fs::read_to_string(path)
        .map_err(|e| format!("failed to read file '{}': {e}", path.display()))?;
    let lines: Vec<&str> = content.lines().collect();
    let total = lines.len();
    let start = offset.saturating_sub(1).min(total);
    let end = (start + limit).min(total);

    let mut output = String::new();
    for (i, line) in lines[start..end].iter().enumerate() {
        writeln!(output, "{}: {}", start + 1 + i, line)
            .map_err(|e| format!("failed to format output: {e}"))?;
    }
    Ok(output)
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
