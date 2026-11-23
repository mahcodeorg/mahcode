//! OpenCode-equivalent `grep` tool.
//!
//! Searches files in the workspace for a regular expression, respecting
//! `.gitignore`, and returns matching lines with file paths and line
//! numbers.

use std::io::{BufRead, BufReader, Read};
use std::path::Path;

use glob::Pattern;
use ignore::WalkBuilder;
use regex::Regex;
use serde::Deserialize;
use serde_json::json;

use mahcode_core::ToolResult;
use mahcode_core::tool::{AsyncTool, BoxFuture, PermissionCapability, ToolContext, ToolError};

use crate::path::resolve_path_with_permission;

// ---------------------------------------------------------------------------
// GrepArgs
// ---------------------------------------------------------------------------

/// Arguments accepted by the [`GrepTool`].
#[derive(Debug, Deserialize)]
pub struct GrepArgs {
    /// The regular expression pattern to search for.
    pub pattern: String,
    /// Directory or file to search. Relative paths start at workspace root;
    /// paths outside it require read permission.
    pub path: Option<String>,
    /// File pattern filter to include (e.g. `'*.rs'`, `'*.{ts,tsx}'`).
    pub include: Option<String>,
    /// Maximum number of matching lines to return.
    pub limit: Option<usize>,
}

/// Default and maximum number of matching lines returned by one search.
const DEFAULT_MATCH_LIMIT: usize = 100;
const MAX_MATCH_LIMIT: usize = 500;
/// Bound the amount of each matching source line retained for searching/output.
const MAX_SCANNED_LINE_BYTES: usize = 64 * 1024;
const MAX_DISPLAY_LINE_CHARS: usize = 2_000;
const MAX_OUTPUT_BYTES: usize = 50 * 1024;
const TRUNCATION_NOTICE: &str = "... (results truncated; narrow the path or pattern to see more)";
/// How many walked files pass between cancellation flag polls.
const CANCEL_POLL_INTERVAL: usize = 64;
const LINE_CANCEL_POLL_INTERVAL: usize = 128;
/// Number of bytes inspected to detect binary files.
const BINARY_PEEK_BYTES: usize = 512;

#[derive(Debug, Default, Clone, Copy)]
struct SearchOutcome {
    truncated: bool,
    stop_search: bool,
}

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
        "Search for a regular expression across files. Relative `path` values start at the active workspace; `~` expands to the current user's home. Access outside the workspace pauses for read permission. Omit `path` to search the workspace root. Returns at most 100 matches by default (maximum 500), clipping lines to 2000 characters and results to 50 KiB. Large lines that exceed the scan window are reported as truncated. Respects .gitignore."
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
                    "description": "Optional directory or file to search. Relative paths start at the workspace root; omit to search the workspace root. Absolute and `~` paths outside it pause for read permission."
                },
                "include": {
                    "type": "string",
                    "description": "File pattern filter to include (e.g. '*.rs', '*.{ts,tsx}')."
                },
                "limit": {
                    "type": "integer",
                    "description": "Maximum matching lines to return (default 100; maximum 500)."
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
                Some(pattern) => Some(Pattern::new(pattern).map_err(|e| {
                    ToolError::InvalidArguments(format!("invalid include pattern: {e}"))
                })?),
                None => None,
            };

            let workspace_root = ctx.workspace_dir.canonicalize().map_err(|error| {
                ToolError::ExecutionFailed(format!(
                    "workspace directory is not accessible: {error}"
                ))
            })?;
            let target = match &args.path {
                Some(requested) => {
                    resolve_path_with_permission(
                        ctx,
                        call_id,
                        self.name(),
                        original_arguments.clone(),
                        requested,
                        PermissionCapability::Read,
                    )
                    .await?
                }
                None => workspace_root.clone(),
            };

            let mut matches = Vec::new();
            let match_limit = args
                .limit
                .unwrap_or(DEFAULT_MATCH_LIMIT)
                .clamp(1, MAX_MATCH_LIMIT);
            let mut truncated = false;

            if target.is_file() {
                let outcome = search_file(
                    &target,
                    &workspace_root,
                    &regex,
                    &mut matches,
                    match_limit,
                    ctx,
                )?;
                truncated = outcome.truncated;
            } else {
                let mut walked = 0usize;
                for entry in WalkBuilder::new(&target)
                    .require_git(false)
                    .git_ignore(true)
                    .sort_by_file_name(|left, right| left.cmp(right))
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
                    let outcome = if entry.path().file_name().is_some_and(|name| name == ".env") {
                        let candidate = resolve_path_with_permission(
                            ctx,
                            call_id,
                            self.name(),
                            original_arguments.clone(),
                            &entry.path().to_string_lossy(),
                            PermissionCapability::Read,
                        )
                        .await?;
                        search_file(
                            &candidate,
                            &workspace_root,
                            &regex,
                            &mut matches,
                            match_limit,
                            ctx,
                        )?
                    } else {
                        search_file(
                            entry.path(),
                            &workspace_root,
                            &regex,
                            &mut matches,
                            match_limit,
                            ctx,
                        )?
                    };
                    truncated |= outcome.truncated;
                    if outcome.stop_search {
                        break;
                    }
                }
            }

            let output = if matches.is_empty() && truncated {
                format!(
                    "Search results are incomplete because some lines exceeded the bounded scan window.\n{TRUNCATION_NOTICE}"
                )
            } else if matches.is_empty() {
                "No matches found for pattern".to_string()
            } else if truncated {
                format!("{}\n{TRUNCATION_NOTICE}", matches.join("\n"))
            } else {
                matches.join("\n")
            };

            Ok(ToolResult {
                call_id: call_id.to_string(),
                output,
                is_error: false,
                images: Vec::new(),
            })
        })
    }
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

/// Search `path` line by line for `regex`, appending bounded
/// `<relative-path>:<line-number>: <text>` results. Returns whether more
/// matching data was found than could be returned.
///
/// Binary files and files that turn out to be unreadable or non-UTF-8 midway
/// through are skipped gracefully.
fn search_file(
    path: &Path,
    workspace: &Path,
    regex: &Regex,
    matches: &mut Vec<String>,
    match_limit: usize,
    ctx: &ToolContext,
) -> Result<SearchOutcome, ToolError> {
    if is_binary_file(path) {
        return Ok(SearchOutcome::default());
    }

    let Ok(file) = std::fs::File::open(path) else {
        return Ok(SearchOutcome::default());
    };
    let mut reader = BufReader::new(file);
    let rel = path.strip_prefix(workspace).unwrap_or(path);

    let mut line_number = 0usize;
    let mut outcome = SearchOutcome::default();
    loop {
        if line_number % LINE_CANCEL_POLL_INTERVAL == 0 && ctx.is_cancelled() {
            return Err(ToolError::Cancelled);
        }
        let (line, line_truncated, eof) =
            match read_bounded_line(&mut reader, MAX_SCANNED_LINE_BYTES, ctx) {
                Ok(result) => result,
                Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {
                    return Err(ToolError::Cancelled);
                }
                Err(_) => break,
            };
        if eof && line.is_empty() {
            break;
        }
        line_number = line_number.saturating_add(1);
        let searchable = line
            .strip_suffix('\n')
            .unwrap_or(&line)
            .strip_suffix('\r')
            .unwrap_or_else(|| line.strip_suffix('\n').unwrap_or(&line));
        if regex.is_match(searchable) {
            if matches.len() >= match_limit {
                outcome.truncated = true;
                outcome.stop_search = true;
                return Ok(outcome);
            }
            let display_truncated = searchable.chars().count() > MAX_DISPLAY_LINE_CHARS;
            let display = truncate_chars(searchable, MAX_DISPLAY_LINE_CHARS);
            let entry = format!("{}:{}: {}", rel.display(), line_number, display);
            let used =
                matches.iter().map(String::len).sum::<usize>() + matches.len().saturating_sub(1);
            let separator = usize::from(!matches.is_empty());
            let reserve = TRUNCATION_NOTICE.len() + 1;
            let room = MAX_OUTPUT_BYTES.saturating_sub(used + separator + reserve);
            if entry.len() > room {
                if room == 0 {
                    outcome.truncated = true;
                    outcome.stop_search = true;
                    return Ok(outcome);
                }
                let clipped = truncate_utf8_bytes(&entry, room.saturating_sub(3));
                if !clipped.is_empty() {
                    matches.push(format!("{clipped}…"));
                }
                outcome.truncated = true;
                outcome.stop_search = true;
                return Ok(outcome);
            }
            matches.push(entry);
            if display_truncated {
                outcome.truncated = true;
            }
        }
        if line_truncated {
            outcome.truncated = true;
        }
        if eof {
            break;
        }
    }
    Ok(outcome)
}

/// Retain at most `max_bytes` from one input line while draining its remainder.
/// This prevents a minified file from allocating a multi-megabyte line buffer.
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
        if retain < consumed {
            truncated = true;
        }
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

fn truncate_utf8_bytes(value: &str, max_bytes: usize) -> &str {
    if value.len() <= max_bytes {
        return value;
    }
    let mut end = max_bytes;
    while !value.is_char_boundary(end) {
        end -= 1;
    }
    &value[..end]
}

#[cfg(test)]
#[path = "grep_tests.rs"]
mod grep_tests;
