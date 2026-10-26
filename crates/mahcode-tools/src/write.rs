//! OpenCode-equivalent `write` tool.
//!
//! Writes content to a file, constrained to the caller's workspace
//! directory. Parent directories are created automatically and existing
//! files are overwritten completely.

use std::path::{Path, PathBuf};

use serde::Deserialize;
use serde_json::json;

use mahcode_core::tool::{AsyncTool, BoxFuture, ToolContext, ToolError};
use mahcode_core::ToolResult;

// ---------------------------------------------------------------------------
// WriteArgs
// ---------------------------------------------------------------------------

/// Arguments accepted by the [`WriteTool`].
#[derive(Debug, Deserialize)]
pub struct WriteArgs {
    /// The path of the file to write to.
    pub path: String,
    /// The full content to write to the file.
    pub content: String,
}

// ---------------------------------------------------------------------------
// WriteTool
// ---------------------------------------------------------------------------

/// OpenCode-equivalent `write` tool.
///
/// Writes `content` to `path`, resolved relative to the tool context's
/// workspace directory. Parent directories are created automatically.
/// Existing files are overwritten completely. Paths that escape the
/// workspace are rejected.
#[derive(Debug, Default, Clone, Copy)]
pub struct WriteTool;

impl AsyncTool for WriteTool {
    fn name(&self) -> &str {
        "write"
    }

    fn description(&self) -> &str {
        "Writes content to a file. Automatically creates parent directories if they do not exist. Overwrites existing files completely."
    }

    fn parameters_schema(&self) -> serde_json::Value {
        json!({
            "type": "object",
            "properties": {
                "path": {
                    "type": "string",
                    "description": "The path of the file to write to."
                },
                "content": {
                    "type": "string",
                    "description": "The full content to write to the file."
                }
            },
            "required": ["path", "content"]
        })
    }

    fn execute<'a>(
        &'a self,
        ctx: &'a ToolContext,
        call_id: &'a str,
        params: serde_json::Value,
    ) -> BoxFuture<'a, Result<ToolResult, ToolError>> {
        Box::pin(async move {
            let args: WriteArgs = serde_json::from_value(params).map_err(|e| {
                ToolError::InvalidArguments(format!("failed to parse write arguments: {e}"))
            })?;

            if ctx.is_cancelled() {
                return Err(ToolError::Cancelled);
            }

            let resolved = resolve_path(&ctx.workspace_dir, &args.path)
                .map_err(ToolError::ExecutionFailed)?;

            if ctx.is_cancelled() {
                return Err(ToolError::Cancelled);
            }

            if let Some(parent) = resolved.parent() {
                tokio::fs::create_dir_all(parent)
                    .await
                    .map_err(|e| ToolError::ExecutionFailed(format!("failed to create parent directories for '{}': {e}", args.path)))?;
            }

            tokio::fs::write(&resolved, &args.content)
                .await
                .map_err(|e| ToolError::ExecutionFailed(format!("failed to write '{}': {e}", args.path)))?;

            Ok(ToolResult {
                call_id: call_id.to_string(),
                output: format!("Successfully wrote {} bytes to {}", args.content.len(), args.path),
                is_error: false,
            })
        })
    }
}

// ---------------------------------------------------------------------------
// Path resolution
// ---------------------------------------------------------------------------

/// Resolve `path` relative to `workspace_dir` and confirm it stays inside the
/// workspace, rejecting path traversal attempts.
///
/// Unlike [`std::fs::canonicalize`]-only resolution, this tolerates a target
/// path (or intermediate directories) that does not exist yet: it
/// canonicalizes the longest existing ancestor and re-attaches the
/// non-existent suffix, which is exactly what a write tool needs before
/// creating parent directories.
fn resolve_path(workspace_dir: &Path, path: &str) -> Result<PathBuf, String> {
    let workspace = workspace_dir
        .canonicalize()
        .map_err(|e| format!("workspace directory is not accessible: {e}"))?;

    let candidate = if Path::new(path).is_absolute() {
        PathBuf::from(path)
    } else {
        workspace_dir.join(path)
    };

    // Walk up to the longest existing ancestor so it can be canonicalized,
    // collecting the non-existent suffix components to re-attach afterward.
    let mut existing = candidate.clone();
    let mut suffix: Vec<std::ffi::OsString> = Vec::new();
    while !existing.exists() {
        let Some(parent) = existing.parent() else {
            break;
        };
        let file_name = existing
            .file_name()
            .ok_or_else(|| format!("path '{path}' has no file name"))?
            .to_owned();
        existing = parent.to_path_buf();
        suffix.push(file_name);
    }

    let canonical = existing
        .canonicalize()
        .map_err(|e| format!("failed to resolve path '{path}': {e}"))?;

    let mut normalized = canonical;
    for component in suffix.iter().rev() {
        normalized.push(component);
    }

    if !normalized.starts_with(&workspace) {
        return Err(format!("path '{path}' escapes the workspace directory"));
    }

    Ok(normalized)
}

#[cfg(test)]
#[path = "write_tests.rs"]
mod write_tests;
