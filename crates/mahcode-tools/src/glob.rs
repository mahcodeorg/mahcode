//! OpenCode-equivalent `glob` tool.
//!
//! Finds files matching a glob pattern inside the workspace, respecting
//! `.gitignore`, and returns the matching relative paths sorted
//! alphabetically.

use std::path::PathBuf;

use glob::Pattern;
use ignore::WalkBuilder;
use serde::Deserialize;
use serde_json::json;

use mahcode_core::ToolResult;
use mahcode_core::tool::{AsyncTool, BoxFuture, PermissionCapability, ToolContext, ToolError};

use crate::path::resolve_path_with_permission;

// ---------------------------------------------------------------------------
// GlobArgs
// ---------------------------------------------------------------------------

/// Arguments accepted by the [`GlobTool`].
#[derive(Debug, Deserialize)]
pub struct GlobArgs {
    /// The glob pattern to search for (e.g. `'**/*.rs'`).
    pub pattern: String,
    /// Directory to search. Relative paths start at the active workspace;
    /// paths outside it require read permission.
    pub path: Option<String>,
}

/// Maximum number of matches returned before output is truncated.
const MAX_RESULTS: usize = 1000;
/// How many walked entries pass between cancellation flag polls.
const CANCEL_POLL_INTERVAL: usize = 64;

// ---------------------------------------------------------------------------
// GlobTool
// ---------------------------------------------------------------------------

/// OpenCode-equivalent `glob` tool.
///
/// Walks the workspace directory (respecting `.gitignore`) and returns the
/// relative paths of files matching `pattern`, sorted alphabetically.
#[derive(Debug, Default, Clone, Copy)]
pub struct GlobTool;

impl AsyncTool for GlobTool {
    fn name(&self) -> &str {
        "glob"
    }

    fn description(&self) -> &str {
        "Find files matching a glob pattern. Relative `path` values start at the active workspace; `~` expands to the current user's home. Access outside the workspace pauses for read permission. Omit `path` to search the workspace root. Use the `skill` tool's list/load actions for installed skills. Returns matching paths alphabetically and respects .gitignore."
    }

    fn parameters_schema(&self) -> serde_json::Value {
        json!({
            "type": "object",
            "properties": {
                "pattern": {
                    "type": "string",
                    "description": "The glob pattern to search for (e.g. '**/*.rs', 'src/**/*.ts')."
                },
                "path": {
                    "type": "string",
                    "description": "Optional directory to search. Relative paths start at the workspace root (examples: `src`, `.mc/skills`); omit to search the workspace root. Absolute and `~` paths outside the workspace pause for read permission. Use the `skill` tool to find or load installed skills."
                }
            },
            "required": ["pattern"]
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
            let args: GlobArgs = serde_json::from_value(params).map_err(|e| {
                ToolError::InvalidArguments(format!("failed to parse glob arguments: {e}"))
            })?;

            if ctx.is_cancelled() {
                return Err(ToolError::Cancelled);
            }

            let pattern = Pattern::new(&args.pattern)
                .map_err(|e| ToolError::InvalidArguments(format!("invalid glob pattern: {e}")))?;

            let workspace_root = ctx.workspace_dir.canonicalize().map_err(|error| {
                ToolError::ExecutionFailed(format!(
                    "workspace directory is not accessible: {error}"
                ))
            })?;
            let search_root = match &args.path {
                Some(requested) => {
                    resolve_path_with_permission(
                        ctx,
                        call_id,
                        self.name(),
                        original_arguments,
                        requested,
                        PermissionCapability::Read,
                    )
                    .await?
                }
                None => workspace_root.clone(),
            };

            let mut matches = Vec::new();
            let mut walked = 0usize;

            for entry in WalkBuilder::new(&search_root)
                .require_git(false)
                .git_ignore(true)
                .build()
            {
                walked += 1;
                if walked % CANCEL_POLL_INTERVAL == 0 && ctx.is_cancelled() {
                    return Err(ToolError::Cancelled);
                }

                let entry = match entry {
                    Ok(entry) => entry,
                    Err(_) => continue,
                };
                if !entry.file_type().is_some_and(|ft| ft.is_file()) {
                    continue;
                }

                let workspace_relative = entry.path().strip_prefix(&workspace_root).ok();
                let match_path = workspace_relative.unwrap_or_else(|| {
                    entry
                        .path()
                        .strip_prefix(&search_root)
                        .unwrap_or(entry.path())
                });
                if pattern.matches_path(match_path) {
                    matches.push(workspace_relative.unwrap_or(entry.path()).to_path_buf());
                }
            }

            matches.sort();
            let total = matches.len();
            let limited: Vec<PathBuf> = matches.into_iter().take(MAX_RESULTS).collect();
            let text = limited
                .iter()
                .map(|path| path.to_string_lossy().to_string())
                .collect::<Vec<String>>()
                .join("\n");

            let output = if total == 0 {
                "No files matched pattern".to_string()
            } else if total > MAX_RESULTS {
                format!("{text}\n... (truncated: showing first 1000 matches)")
            } else {
                text
            };

            Ok(ToolResult {
                call_id: call_id.to_string(),
                output,
                is_error: false,
            })
        })
    }
}

#[cfg(test)]
#[path = "glob_tests.rs"]
mod glob_tests;
