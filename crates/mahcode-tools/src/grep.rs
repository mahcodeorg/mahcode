//! OpenCode-equivalent `grep` tool.
//!
//! Searches files in the workspace for a regular expression, respecting
//! `.gitignore`, and returns matching lines with file paths and line
//! numbers.

use std::io::{BufRead, Read, BufReader};
use std::path::{Component, Path, PathBuf};

use glob::Pattern;
use ignore::WalkBuilder;
use regex::Regex;
use serde::Deserialize;
use serde_json::json;

use mahcode_core::tool::{AsyncTool, BoxFuture, ToolContext, ToolError};
use mahcode_core::ToolResult;

// ---------------------------------------------------------------------------
// GrepArgs
// ---------------------------------------------------------------------------

/// Arguments accepted by the [`GrepTool`].
#[derive(Debug, Deserialize)]
pub struct GrepArgs {
    /// The regular expression pattern to search for.
    pub pattern: String,
    /// Directory or file to search in. Defaults to workspace root.
    pub path: Option<String>,
    /// File pattern filter to include (e.g. `'*.rs'`, `'*.{ts,tsx}'`).
    pub include: Option<String>,
}

/// Maximum number of matches returned before output is truncated.
const MAX_MATCHES: usize = 500;
/// How many walked files pass between cancellation flag polls.
const CANCEL_POLL_INTERVAL: usize = 64;
/// Number of bytes inspected to detect binary files.
const BINARY_PEEK_BYTES: usize = 512;

// ---------------------------------------------------------------------------
// GrepTool
// ---------------------------------------------------------------------------

/// OpenCode-equivalent `grep` tool.
///
/// Searches workspace files for `pattern`, reporting
/// `<path>:<line>: <text>` for every matching line. Binary and unreadable
/// files are skipped gracefully.
#[derive(Debug, Default, Clone, Copy)]
pub struct GrepTool;

impl AsyncTool for GrepTool {
    fn name(&self) -> &str {
        "grep"
    }

    fn description(&self) -> &str {
        "Searches for a regular expression pattern across files in the workspace. Returns matching lines with line numbers and file paths. Respects .gitignore."
    }

    fn parameters_schema(&self) -> serde_json::Value {
        json!({
            "type": "object",
            "properties": {
                "pattern": {
                    "type": "string",
                    "description": "The regular expression pattern to search for."
                },
                "path": {
                    "type": "string",
                    "description": "Directory or file to search in. Defaults to workspace root."
                },
                "include": {
                    "type": "string",
                    "description": "File pattern filter to include (e.g. '*.rs', '*.{ts,tsx}')."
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

            let args: GrepArgs = serde_json::from_value(params).map_err(|e| {
                ToolError::InvalidArguments(format!("failed to parse grep arguments: {e}"))
            })?;

            if ctx.is_cancelled() {
                return Err(ToolError::Cancelled);
            }

            let regex = Regex::new(&args.pattern).map_err(|e| {
                ToolError::InvalidArguments(format!("invalid regular expression: {e}"))
            })?;

            let include = match &args.include {
                Some(pattern) => Some(
                    Pattern::new(pattern).map_err(|e| {
                        ToolError::InvalidArguments(format!("invalid include pattern: {e}"))
                    })?,
                ),
                None => None,
            };

            let target = match &args.path {
                Some(requested) => resolve_within_workspace(&ctx.workspace_dir, requested)?,
                None => ctx.workspace_dir.clone(),
            };

            let mut matches = Vec::new();

            if target.is_file() {
                search_file(&target, &ctx.workspace_dir, &regex, &mut matches);
            } else {
                let mut walked = 0usize;
                for entry in WalkBuilder::new(&target)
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
                    if let Some(include) = &include {
                        let Some(name) = entry.path().file_name() else {
                            continue;
                        };
                        if !include.matches_path(Path::new(name)) {
                            continue;
                        }
                    }
                    search_file(entry.path(), &ctx.workspace_dir, &regex, &mut matches);
                    if matches.len() >= MAX_MATCHES {
                        break;
                    }
                }
            }

            let output = if matches.is_empty() {
                "No matches found for pattern".to_string()
            } else {
                let truncated = matches.len() > MAX_MATCHES;
                let limited: Vec<String> = matches.into_iter().take(MAX_MATCHES).collect();
                let text = limited.join("\n");
                if truncated {
                    format!(
                        "{text}\n... (truncated: showing first 500 matches)"
                    )
                } else {
                    text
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
// Workspace path guards
// ---------------------------------------------------------------------------

/// Resolve `requested` relative to `workspace`, rejecting anything that
/// escapes the workspace directory lexically (no filesystem access required).
fn resolve_within_workspace(workspace: &Path, requested: &str) -> Result<PathBuf, ToolError> {
    let joined = workspace.join(requested);
    let normalized = normalize_path(&joined);
    if !normalized.starts_with(workspace) {
        return Err(ToolError::InvalidArguments(format!(
            "path `{requested}` escapes the workspace directory"
        )));
    }
    Ok(normalized)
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

// ---------------------------------------------------------------------------
// File searching
// ---------------------------------------------------------------------------

/// Returns `true` when `path` appears to be a binary file, detected by a
/// NUL byte in the first [`BINARY_PEEK_BYTES`] bytes. Files that cannot be
/// opened are treated as binary so callers can skip them gracefully.
fn is_binary_file(path: &Path) -> bool {
    let Ok(mut file) = std::fs::File::open(path) else {
        return true;
    };
    let mut buf = [0u8; BINARY_PEEK_BYTES];
    match file.read(&mut buf) {
        Ok(n) => buf[..n].contains(&0),
        Err(_) => true,
    }
}

/// Search `path` line by line for `regex`, appending
/// `<relative-path>:<line-number>: <text>` to `matches`.
///
/// Binary files and files that turn out to be unreadable or non-UTF-8 midway
/// through are skipped gracefully.
fn search_file(
    path: &Path,
    workspace: &Path,
    regex: &Regex,
    matches: &mut Vec<String>,
) {
    if is_binary_file(path) {
        return;
    }

    let Ok(file) = std::fs::File::open(path) else {
        return;
    };
    let reader = BufReader::new(file);
    let rel = path.strip_prefix(workspace).unwrap_or(path);

    for (index, line) in reader.lines().enumerate() {
        let Ok(line) = line else {
            break;
        };
        if regex.is_match(&line) {
            matches.push(format!("{}:{}: {}", rel.display(), index + 1, line));
        }
    }
}

#[cfg(test)]
#[path = "grep_tests.rs"]
mod grep_tests;
