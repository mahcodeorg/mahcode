//! OpenCode-equivalent `edit` tool.
//!
//! Performs exact string replacements in a file, constrained to the
//! caller's workspace directory. The target `old_string` must match the
//! file content exactly (including whitespace and indentation). When the
//! target appears more than once, the edit fails unless `replace_all` is
//! set, preventing unintended changes.

use std::path::{Path, PathBuf};

use serde::Deserialize;
use serde_json::json;

use mahcode_core::tool::{AsyncTool, BoxFuture, ToolContext, ToolError};
use mahcode_core::ToolResult;

// ---------------------------------------------------------------------------
// EditArgs
// ---------------------------------------------------------------------------

/// Arguments accepted by the [`EditTool`].
#[derive(Debug, Deserialize)]
pub struct EditArgs {
    /// The path of the file to edit.
    pub path: String,
    /// The exact character sequence to replace, including exact whitespace
    /// and indentation.
    pub old_string: String,
    /// The replacement text.
    pub new_string: String,
    /// When true, replaces all occurrences. When false, replaces only if
    /// exactly one occurrence exists. Defaults to false.
    pub replace_all: Option<bool>,
}

// ---------------------------------------------------------------------------
// EditTool
// ---------------------------------------------------------------------------

/// OpenCode-equivalent `edit` tool.
///
/// Performs exact string replacements in a file resolved relative to the
/// tool context's workspace directory. Paths that escape the workspace are
/// rejected.
#[derive(Debug, Default, Clone, Copy)]
pub struct EditTool;

impl AsyncTool for EditTool {
    fn name(&self) -> &str {
        "edit"
    }

    fn description(&self) -> &str {
        "Performs exact string replacements in a file. The target old_string must match existing file content exactly (including whitespace and indentation). If multiple occurrences exist and replace_all is false, the edit fails to prevent unintended changes."
    }

    fn parameters_schema(&self) -> serde_json::Value {
        json!({
            "type": "object",
            "properties": {
                "path": {
                    "type": "string",
                    "description": "The path of the file to edit."
                },
                "old_string": {
                    "type": "string",
                    "description": "The exact character sequence to replace, including exact whitespace and indentation."
                },
                "new_string": {
                    "type": "string",
                    "description": "The replacement text."
                },
                "replace_all": {
                    "type": "boolean",
                    "description": "When true, replaces all occurrences. When false, replaces only if exactly one occurrence exists. Defaults to false."
                }
            },
            "required": ["path", "old_string", "new_string"]
        })
    }

    fn execute<'a>(
        &'a self,
        ctx: &'a ToolContext,
        call_id: &'a str,
        params: serde_json::Value,
    ) -> BoxFuture<'a, Result<ToolResult, ToolError>> {
        Box::pin(async move {
            let args: EditArgs = serde_json::from_value(params).map_err(|e| {
                ToolError::InvalidArguments(format!("failed to parse edit arguments: {e}"))
            })?;

            if ctx.is_cancelled() {
                return Err(ToolError::Cancelled);
            }

            let resolved = resolve_path(&ctx.workspace_dir, &args.path)
                .map_err(ToolError::ExecutionFailed)?;

            if !tokio::fs::try_exists(&resolved)
                .await
                .map_err(|e| {
                    ToolError::ExecutionFailed(format!("failed to stat '{}': {e}", args.path))
                })?
            {
                return Ok(ToolResult {
                    call_id: call_id.to_string(),
                    output: format!("Error: file not found: {}", args.path),
                    is_error: true,
                });
            }

            let content = tokio::fs::read_to_string(&resolved)
                .await
                .map_err(|e| {
                    ToolError::ExecutionFailed(format!("failed to read '{}': {e}", args.path))
                })?;

            if args.old_string.is_empty() {
                return Ok(ToolResult {
                    call_id: call_id.to_string(),
                    output: format!(
                        "old_string must not be empty: nothing to search for in {}",
                        args.path
                    ),
                    is_error: true,
                });
            }

            let count = content.matches(args.old_string.as_str()).count();

            if count == 0 {
                return Ok(ToolResult {
                    call_id: call_id.to_string(),
                    output: format!(
                        "Could not find old_string in {}. It must match exactly, including whitespace and indentation.",
                        args.path
                    ),
                    is_error: true,
                });
            }

            if count > 1 && !args.replace_all.unwrap_or(false) {
                return Ok(ToolResult {
                    call_id: call_id.to_string(),
                    output: format!(
                        "Target string appears {} times in {}. Set replace_all: true or provide more surrounding context to uniquely identify the match.",
                        count, args.path
                    ),
                    is_error: true,
                });
            }

            let new_content =
                content.replace(args.old_string.as_str(), args.new_string.as_str());

            tokio::fs::write(&resolved, &new_content)
                .await
                .map_err(|e| {
                    ToolError::ExecutionFailed(format!("failed to write '{}': {e}", args.path))
                })?;

            Ok(ToolResult {
                call_id: call_id.to_string(),
                output: format!(
                    "Successfully replaced {} occurrence(s) in {}",
                    count, args.path
                ),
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
/// non-existent suffix.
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
#[path = "edit_tests.rs"]
mod edit_tests;
