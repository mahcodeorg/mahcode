//! OpenCode-equivalent `patch` tool.
//!
//! Applies a unified diff patch to a file inside the caller's workspace
//! directory. Each hunk is applied sequentially in the order it appears in
//! the diff, with context lines verified against the current file content.
//! Paths that escape the workspace are rejected.

use std::path::{Path, PathBuf};

use serde::Deserialize;
use serde_json::json;

use mahcode_core::tool::{AsyncTool, BoxFuture, ToolContext, ToolError};
use mahcode_core::ToolResult;

// ---------------------------------------------------------------------------
// PatchArgs
// ---------------------------------------------------------------------------

/// Arguments accepted by the [`PatchTool`].
#[derive(Debug, Deserialize)]
pub struct PatchArgs {
    /// The path of the file to patch.
    pub path: String,
    /// The unified diff content to apply.
    pub patch: String,
}

// ---------------------------------------------------------------------------
// PatchTool
// ---------------------------------------------------------------------------

/// OpenCode-equivalent `patch` tool.
///
/// Applies a unified diff to `path`, resolved relative to the tool
/// context's workspace directory. Paths that escape the workspace are
/// rejected. Each hunk is applied sequentially; context lines must match
/// the current file content exactly or the patch is aborted with an
/// error result.
#[derive(Debug, Default, Clone, Copy)]
pub struct PatchTool;

impl AsyncTool for PatchTool {
    fn name(&self) -> &str {
        "patch"
    }

    fn description(&self) -> &str {
        "Applies a unified diff patch to a file. Supports standard unified diff format with hunk headers, context lines, deletions, and additions."
    }

    fn parameters_schema(&self) -> serde_json::Value {
        json!({
            "type": "object",
            "properties": {
                "path": {
                    "type": "string",
                    "description": "The path of the file to patch."
                },
                "patch": {
                    "type": "string",
                    "description": "The unified diff content to apply."
                }
            },
            "required": ["path", "patch"]
        })
    }

    fn execute<'a>(
        &'a self,
        ctx: &'a ToolContext,
        call_id: &'a str,
        params: serde_json::Value,
    ) -> BoxFuture<'a, Result<ToolResult, ToolError>> {
        Box::pin(async move {
            let args: PatchArgs = serde_json::from_value(params).map_err(|e| {
                ToolError::InvalidArguments(format!("failed to parse patch arguments: {e}"))
            })?;

            if ctx.is_cancelled() {
                return Err(ToolError::Cancelled);
            }

            let resolved = match resolve_path(&ctx.workspace_dir, &args.path) {
                Ok(resolved) => resolved,
                Err(msg) => {
                    return Ok(ToolResult {
                        call_id: call_id.to_string(),
                        output: msg,
                        is_error: true,
                    });
                }
            };

            let hunks = match parse_patch(&args.patch) {
                Ok(hunks) => hunks,
                Err(msg) => {
                    return Ok(ToolResult {
                        call_id: call_id.to_string(),
                        output: msg,
                        is_error: true,
                    });
                }
            };

            let content = if tokio::fs::try_exists(&resolved)
                .await
                .map_err(|e| {
                    ToolError::ExecutionFailed(format!("failed to stat '{}': {e}", args.path))
                })?
            {
                tokio::fs::read_to_string(&resolved)
                    .await
                    .map_err(|e| {
                        ToolError::ExecutionFailed(format!("failed to read '{}': {e}", args.path))
                    })?
            } else {
                // Creating a new file: patch against empty content.
                String::new()
            };

            let new_content = match apply_hunks(&content, &hunks) {
                Ok(new_content) => new_content,
                Err(msg) => {
                    return Ok(ToolResult {
                        call_id: call_id.to_string(),
                        output: msg,
                        is_error: true,
                    });
                }
            };

            tokio::fs::write(&resolved, &new_content)
                .await
                .map_err(|e| {
                    ToolError::ExecutionFailed(format!("failed to write '{}': {e}", args.path))
                })?;

            Ok(ToolResult {
                call_id: call_id.to_string(),
                output: format!("Successfully applied patch to {}", args.path),
                is_error: false,
            })
        })
    }
}

// ---------------------------------------------------------------------------
// Unified diff parsing
// ---------------------------------------------------------------------------

/// A single line inside a hunk.
#[derive(Debug, Clone)]
enum HunkLine {
    /// Context line: present unchanged in both old and new file.
    Context(String),
    /// Deletion line: present in the old file, removed in the new.
    Delete(String),
    /// Addition line: absent from the old file, added in the new.
    Add(String),
}

/// Parsed hunk header `@@ -start,count +start,count @@`.
///
/// Counts default to 1 when omitted. All fields are retained so the parsed
/// hunk shape can be validated and reported in error messages.
#[derive(Debug, Clone)]
#[allow(dead_code)]
struct HunkHeader {
    old_start: usize,
    old_count: usize,
    new_start: usize,
    new_count: usize,
}

/// A single hunk: header plus its body lines.
#[derive(Debug, Clone)]
struct Hunk {
    header: HunkHeader,
    lines: Vec<HunkLine>,
}

/// Parse a unified diff string into a sequence of hunks.
///
/// Metadata lines (`diff --git`, `---`, `+++`, `index`) are skipped. Every
/// line inside a hunk must start with ` ` (context), `-` (deletion), or `+`
/// (addition); the `\ No newline at end of file` marker is ignored. Returns
/// an error when no hunk is found, a hunk header is malformed, a body line
/// is malformed, or the declared old/new counts disagree with the body.
fn parse_patch(patch: &str) -> Result<Vec<Hunk>, String> {
    let mut hunks: Vec<Hunk> = Vec::new();
    let mut current: Option<Hunk> = None;

    for raw_line in patch.lines() {
        if raw_line.starts_with("@@ ") {
            if let Some(hunk) = current.take() {
                hunks.push(validate_hunk(hunk)?);
            }
            let header = parse_hunk_header(raw_line).ok_or_else(|| {
                format!("malformed hunk header: {raw_line}")
            })?;
            current = Some(Hunk {
                header,
                lines: Vec::new(),
            });
        } else if raw_line.starts_with("--- ")
            || raw_line.starts_with("+++ ")
            || raw_line.starts_with("diff ")
            || raw_line.starts_with("index ")
        {
            // File/header metadata — not part of any hunk body.
            continue;
        } else if let Some(hunk) = current.as_mut() {
            if raw_line.starts_with('\\') {
                // "\ No newline at end of file" marker.
                continue;
            }
            match raw_line.as_bytes().first() {
                Some(b' ') => hunk.lines.push(HunkLine::Context(raw_line[1..].to_string())),
                Some(b'-') => hunk.lines.push(HunkLine::Delete(raw_line[1..].to_string())),
                Some(b'+') => hunk.lines.push(HunkLine::Add(raw_line[1..].to_string())),
                _ => return Err(format!("malformed diff line: {raw_line}")),
            }
        }
    }

    if let Some(hunk) = current.take() {
        hunks.push(validate_hunk(hunk)?);
    }

    if hunks.is_empty() {
        return Err("diff contains no hunks".to_string());
    }

    Ok(hunks)
}

/// Validate a parsed hunk's declared counts against its body lines.
fn validate_hunk(hunk: Hunk) -> Result<Hunk, String> {
    let header = &hunk.header;
    let context = hunk
        .lines
        .iter()
        .filter(|line| matches!(line, HunkLine::Context(_)))
        .count();
    let deletions = hunk
        .lines
        .iter()
        .filter(|line| matches!(line, HunkLine::Delete(_)))
        .count();
    let additions = hunk
        .lines
        .iter()
        .filter(|line| matches!(line, HunkLine::Add(_)))
        .count();

    if context + deletions != header.old_count {
        return Err(format!(
            "malformed hunk at old line {}: old_count is {} but the body has {} old-side lines ({} context, {} deletion)",
            header.old_start, header.old_count, context + deletions, context, deletions
        ));
    }
    if context + additions != header.new_count {
        return Err(format!(
            "malformed hunk at old line {} / new line {}: new_count is {} but the body has {} new-side lines ({} context, {} addition)",
            header.old_start, header.new_start, header.new_count, context + additions, context, additions
        ));
    }

    Ok(hunk)
}

/// Parse `@@ -old_start,old_count +new_start,new_count @@`.
///
/// Counts default to 1 when omitted.
fn parse_hunk_header(line: &str) -> Option<HunkHeader> {
    let rest = line.strip_prefix("@@ -")?;
    let (old_part, rest) = rest.split_once(' ')?;
    let new_part = rest.strip_prefix('+')?;
    // The header may carry trailing context after the closing `@@`.
    let new_part = new_part.split_once(" @@").map(|(head, _)| head).unwrap_or(new_part);

    let (old_start, old_count) = parse_count(old_part)?;
    let (new_start, new_count) = parse_count(new_part)?;

    Some(HunkHeader {
        old_start,
        old_count,
        new_start,
        new_count,
    })
}

/// Parse `start` or `start,count`, defaulting count to 1.
fn parse_count(part: &str) -> Option<(usize, usize)> {
    match part.split_once(',') {
        Some((start, count)) => {
            let start = start.parse().ok()?;
            let count = count.parse().ok()?;
            Some((start, count))
        }
        None => Some((part.parse().ok()?, 1)),
    }
}

// ---------------------------------------------------------------------------
// Hunk application
// ---------------------------------------------------------------------------

/// Apply all hunks to `content`, verifying context lines as we go.
///
/// Returns the patched content, or a `Hunk failed at line ...` message when
/// a context or deletion line does not match the file at the expected
/// position.
fn apply_hunks(content: &str, hunks: &[Hunk]) -> Result<String, String> {
    let mut lines: Vec<String> = content.lines().map(ToString::to_string).collect();
    let trailing_newline = content.ends_with('\n');
    let mut offset: isize = 0;

    for hunk in hunks {
        // The header addresses the original file, so shift the position by
        // the net line-count change introduced by earlier hunks.
        let mut pos: isize = if hunk.header.old_start == 0 {
            0
        } else {
            hunk.header.old_start as isize - 1
        } + offset;

        for line in &hunk.lines {
            let line_no = pos + 1;
            let index: usize = match pos.try_into() {
                Ok(index) if index <= lines.len() => index,
                _ => {
                    return Err(format!(
                        "Hunk failed at line {line_no}: position {pos} is out of bounds for the file"
                    ));
                }
            };

            match line {
                HunkLine::Context(expected) => {
                    let actual = lines.get(index).map(String::as_str);
                    if actual != Some(expected.as_str()) {
                        return Err(format!(
                            "Hunk failed at line {line_no}: expected context line {:?}, found {:?}",
                            expected,
                            actual.unwrap_or("<end of file>")
                        ));
                    }
                    pos += 1;
                }
                HunkLine::Delete(expected) => {
                    let actual = lines.get(index).map(String::as_str);
                    if actual != Some(expected.as_str()) {
                        return Err(format!(
                            "Hunk failed at line {line_no}: expected deletion line {:?}, found {:?}",
                            expected,
                            actual.unwrap_or("<end of file>")
                        ));
                    }
                    lines.remove(index);
                    offset -= 1;
                }
                HunkLine::Add(insert) => {
                    lines.insert(index, insert.clone());
                    pos += 1;
                    offset += 1;
                }
            }
        }
    }

    let mut result = lines.join("\n");
    if trailing_newline {
        result.push('\n');
    }
    Ok(result)
}

// ---------------------------------------------------------------------------
// Path resolution
// ---------------------------------------------------------------------------

/// Resolve `path` relative to `workspace_dir` and confirm it stays inside
/// the workspace, rejecting path traversal attempts.
///
/// Unlike [`std::fs::canonicalize`]-only resolution, this tolerates a
/// target path (or intermediate directories) that does not exist yet: it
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
#[path = "patch_tests.rs"]
mod patch_tests;
