//! OpenCode-equivalent `glob` tool.
//!
//! Finds files matching a glob pattern inside the workspace, respecting
//! `.gitignore`, and returns the matching relative paths sorted
//! alphabetically.

use std::path::{Component, Path, PathBuf};

use glob::Pattern;
use ignore::WalkBuilder;
use serde::Deserialize;
use serde_json::json;

use mahcode_core::ToolResult;
use mahcode_core::tool::{AsyncTool, BoxFuture, ToolContext, ToolError};

// ---------------------------------------------------------------------------
// GlobArgs
// ---------------------------------------------------------------------------

/// Arguments accepted by the [`GlobTool`].
#[derive(Debug, Deserialize)]
pub struct GlobArgs {
    /// The glob pattern to search for (e.g. `'**/*.rs'`).
    pub pattern: String,
    /// Workspace-relative directory to search. Omit this to search from the
    /// workspace root. Absolute paths, `~` paths, and paths that escape the
    /// workspace are not allowed.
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
        "Find files matching a glob pattern inside the active workspace. `path` is workspace-relative; omit it to search from the workspace root. Absolute paths, `~` home paths, and paths escaping the workspace are not allowed. For example, use path `src` or `.mc/skills`, not `/Users/...` or `~/.codex/...`. To find installed skills, use the `skill` tool's list/load actions instead of filesystem paths. Returns relative matches alphabetically and respects .gitignore."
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
                    "description": "Optional directory relative to the active workspace root; omit to search the entire workspace. Examples: `src`, `.mc/skills`. Do not use absolute paths or `~` home paths, and do not use `..` to escape the workspace. Use the `skill` tool to find or load installed skills."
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

            let args: GlobArgs = serde_json::from_value(params).map_err(|e| {
                ToolError::InvalidArguments(format!("failed to parse glob arguments: {e}"))
            })?;

            if ctx.is_cancelled() {
                return Err(ToolError::Cancelled);
            }

            let pattern = Pattern::new(&args.pattern)
                .map_err(|e| ToolError::InvalidArguments(format!("invalid glob pattern: {e}")))?;

            let search_root = match &args.path {
                Some(requested) => {
                    reject_non_relative_workspace_path(requested)?;
                    resolve_within_workspace(&ctx.workspace_dir, requested)?
                }
                None => ctx.workspace_dir.clone(),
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

                let Ok(rel) = entry.path().strip_prefix(&ctx.workspace_dir) else {
                    continue;
                };
                if pattern.matches_path(rel) {
                    matches.push(rel.to_path_buf());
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

// ---------------------------------------------------------------------------
// Workspace path guards
// ---------------------------------------------------------------------------

/// Resolve `requested` relative to `workspace`, rejecting anything that
/// escapes the workspace directory lexically (no filesystem access required).
fn resolve_within_workspace(workspace: &Path, requested: &str) -> Result<PathBuf, ToolError> {
    let joined = workspace.join(requested);
    let normalized = normalize_path(&joined);
    if !normalized.starts_with(workspace) {
        return Err(ToolError::InvalidArguments(format!(
            "path `{requested}` escapes the active workspace. Use a workspace-relative directory such as `src` or `.mc/skills`, or omit `path` to search from the workspace root. Use the `skill` tool's list/load actions for installed skills outside the workspace."
        )));
    }
    Ok(normalized)
}

/// Reject absolute and home-relative spellings before joining them to the
/// workspace. `Path::join` treats absolute paths specially, while `~` is not
/// expanded by Rust and would otherwise misleadingly search for a literal
/// directory named `~` inside the workspace.
fn reject_non_relative_workspace_path(requested: &str) -> Result<(), ToolError> {
    if Path::new(requested).is_absolute() || requested.starts_with('~') {
        return Err(ToolError::InvalidArguments(format!(
            "path `{requested}` must be relative to the active workspace; absolute and `~` home paths are not allowed. Use a workspace-relative path such as `src` or `.mc/skills`, or omit `path` to search from the workspace root. Use the `skill` tool's list/load actions for installed skills outside the workspace."
        )));
    }
    Ok(())
}

/// Lexically collapse `.` and `..` components without touching the
/// filesystem. A `..` that cannot be popped is preserved so escapes remain
/// detectable.
fn normalize_path(path: &Path) -> PathBuf {
    let mut result = PathBuf::new();
    for component in path.components() {
        match component {
            Component::ParentDir => {
                if !result.pop() {
                    result.push("..");
                }
            }
            Component::CurDir => {}
            component => result.push(component.as_os_str()),
        }
    }
    result
}

#[cfg(test)]
#[path = "glob_tests.rs"]
mod glob_tests;
