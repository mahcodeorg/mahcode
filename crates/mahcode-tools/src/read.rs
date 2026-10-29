//! OpenCode-equivalent `read` tool.
//!
//! Reads a file (numbered lines, optional offset/limit) or lists a
//! directory, constrained to the caller's workspace directory.

use std::fmt::Write as FmtWrite;
use std::fs;
use std::path::Path;

use serde::Deserialize;
use serde_json::json;

use crate::path::resolve_path;

use mahcode_core::ToolResult;
use mahcode_core::tool::{AsyncTool, BoxFuture, ToolContext, ToolError};

// ---------------------------------------------------------------------------
// ReadArgs
// ---------------------------------------------------------------------------

/// Arguments accepted by the [`ReadTool`].
#[derive(Debug, Deserialize)]
pub struct ReadArgs {
    /// File or directory path relative to the active workspace. Absolute
    /// paths, `~` paths, and paths escaping the workspace are not allowed.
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
        "Read a file or list a directory inside the active workspace. `path` must be workspace-relative (for example `src/main.rs` or `.mc/skills`); absolute paths, `~` home paths, and paths escaping the workspace are not allowed. Do not try to read `~/.codex/...` directly: only files inside the active workspace are available. Use the `skill` tool's list/load actions to discover and read installed skills. File reads return numbered lines and support offset/limit; directory reads list entries."
    }

    fn parameters_schema(&self) -> serde_json::Value {
        json!({
            "type": "object",
            "properties": {
                "path": {
                    "type": "string",
                    "description": "File or directory path relative to the active workspace root. Examples: `src/main.rs`, `.mc/skills`. Absolute paths (such as `/Users/...`), `~` home paths (such as `~/.codex/...`), and paths using `..` to escape the workspace are not allowed. Use the `skill` tool to discover or load installed skills."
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

            let args: ReadArgs = serde_json::from_value(params).map_err(|e| {
                ToolError::InvalidArguments(format!("failed to parse read arguments: {e}"))
            })?;

            reject_non_relative_workspace_path(&args.path)?;
            let resolved = resolve_path(&ctx.workspace_dir, &args.path).map_err(|error| {
                if error.contains("escapes the workspace directory") {
                    ToolError::InvalidArguments(format!(
                        "{error}. Use a workspace-relative path such as `src/main.rs` or `.mc/skills`; paths outside the active workspace cannot be read. Use the `skill` tool's list/load actions for installed skills outside the workspace."
                    ))
                } else {
                    ToolError::ExecutionFailed(error)
                }
            })?;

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

/// Require workspace-relative paths and explain that Rust does not expand
/// `~`; accepting it would otherwise look like an ordinary missing path.
fn reject_non_relative_workspace_path(requested: &str) -> Result<(), ToolError> {
    if Path::new(requested).is_absolute() || requested.starts_with('~') {
        return Err(ToolError::InvalidArguments(format!(
            "path `{requested}` must be relative to the active workspace; absolute and `~` home paths are not allowed. Use a workspace-relative path such as `src/main.rs` or `.mc/skills`. Use the `skill` tool's list/load actions for installed skills outside the workspace."
        )));
    }
    Ok(())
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
