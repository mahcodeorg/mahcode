//! OpenCode-equivalent `write` tool.
//!
//! Writes content to a file, constrained to the caller's workspace
//! directory. Parent directories are created automatically and existing
//! files are overwritten completely.

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::Deserialize;
use serde_json::json;

use crate::path::resolve_path_with_permission;

use mahcode_core::ToolResult;
use mahcode_core::tool::{AsyncTool, BoxFuture, PermissionCapability, ToolContext, ToolError};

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
        "Write content to a file. Relative paths start at the active workspace; `~` expands to the current user's home. Access outside the workspace pauses for write permission. Automatically creates parent directories and overwrites existing files."
    }

    fn parameters_schema(&self) -> serde_json::Value {
        json!({
            "type": "object",
            "properties": {
                "path": {
                    "type": "string",
                    "description": "Path to the file. Relative paths start at the workspace root; absolute and `~` paths outside it pause for write permission."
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
            let original_arguments = params.clone();
            let args: WriteArgs = serde_json::from_value(params).map_err(|e| {
                ToolError::InvalidArguments(format!("failed to parse write arguments: {e}"))
            })?;

            if ctx.is_cancelled() {
                return Err(ToolError::Cancelled);
            }

            let resolved = resolve_path_with_permission(
                ctx,
                call_id,
                self.name(),
                original_arguments,
                &args.path,
                PermissionCapability::Write,
            )
            .await?;

            if ctx.is_cancelled() {
                return Err(ToolError::Cancelled);
            }

            if let Some(parent) = resolved.parent() {
                tokio::fs::create_dir_all(parent).await.map_err(|e| {
                    ToolError::ExecutionFailed(format!(
                        "failed to create parent directories for '{}': {e}",
                        args.path
                    ))
                })?;
            }

            // Atomic write: stage the bytes in a sibling temporary file, then
            // rename it over the target path so readers never observe a
            // partially written file.
            let temp_path = temp_file_path(&resolved)?;

            if let Err(e) = tokio::fs::write(&temp_path, &args.content).await {
                let _ = tokio::fs::remove_file(&temp_path).await;
                return Err(ToolError::ExecutionFailed(format!(
                    "failed to write temporary file for '{}': {e}",
                    args.path
                )));
            }

            if ctx.is_cancelled() {
                let _ = tokio::fs::remove_file(&temp_path).await;
                return Err(ToolError::Cancelled);
            }

            if let Err(e) = tokio::fs::rename(&temp_path, &resolved).await {
                let _ = tokio::fs::remove_file(&temp_path).await;
                return Err(ToolError::ExecutionFailed(format!(
                    "failed to commit temporary file for '{}': {e}",
                    args.path
                )));
            }

            Ok(ToolResult {
                call_id: call_id.to_string(),
                output: format!(
                    "Successfully wrote {} bytes to {}",
                    args.content.len(),
                    args.path
                ),
                is_error: false,
                images: Vec::new(),
            })
        })
    }
}

/// Build a sibling temporary path next to `target`, e.g.
/// `<parent>/<file_name>.tmp.<nanos>`. Nothing is created on disk.
fn temp_file_path(target: &Path) -> Result<PathBuf, ToolError> {
    let (Some(parent), Some(file_name)) = (target.parent(), target.file_name()) else {
        return Err(ToolError::ExecutionFailed(format!(
            "cannot build a temporary path for '{}'",
            target.display()
        )));
    };

    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|e| ToolError::ExecutionFailed(format!("failed to read system time: {e}")))?
        .subsec_nanos();

    Ok(parent.join(format!("{}.tmp.{}", file_name.to_string_lossy(), nanos)))
}

#[cfg(test)]
#[path = "write_tests.rs"]
mod write_tests;
