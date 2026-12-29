//! Turns file-mutating tool arguments (edit / write / patch and common aliases)
//! into renderable diffs.

use serde_json::{Map, Value};

use super::lines::{DiffStats, Hunk, diff_lines, diff_stats, to_hunks, trailing_skipped};
use super::patch::{FileStatus, parse_patch};

pub const EDIT_CONTEXT_LINES: usize = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiffVerb {
    Edit,
    Write,
    Patch,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileDiffModel {
    pub path: String,
    pub status: FileStatus,
    pub hunks: Vec<Hunk>,
    /// False when absolute line numbers are unknown (edit snippets, numberless patches).
    pub line_numbers: bool,
    /// Unchanged lines hidden after the last hunk, when known.
    pub skipped_after: usize,
    pub stats: DiffStats,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolDiff {
    pub verb: DiffVerb,
    pub files: Vec<FileDiffModel>,
    pub stats: DiffStats,
    pub replace_all: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiffKindId {
    Edit,
    MultiEdit,
    Write,
    Patch,
}

/// Tool name -> diff renderer kind. Unknown names fall back to the generic card.
pub const DIFF_TOOLS: &[(&str, DiffKindId)] = &[
    ("edit", DiffKindId::Edit),
    ("str_replace", DiffKindId::Edit),
    ("replace", DiffKindId::Edit),
    ("multiedit", DiffKindId::MultiEdit),
    ("multi_edit", DiffKindId::MultiEdit),
    ("write", DiffKindId::Write),
    ("create", DiffKindId::Write),
    ("create_file", DiffKindId::Write),
    ("write_file", DiffKindId::Write),
    ("patch", DiffKindId::Patch),
    ("apply_patch", DiffKindId::Patch),
];

fn lookup_kind(name: &str) -> Option<DiffKindId> {
    DIFF_TOOLS
        .iter()
        .find_map(|(tool, kind)| (*tool == name).then_some(*kind))
}

fn verb_for(kind: DiffKindId) -> DiffVerb {
    match kind {
        DiffKindId::Edit | DiffKindId::MultiEdit => DiffVerb::Edit,
        DiffKindId::Write => DiffVerb::Write,
        DiffKindId::Patch => DiffVerb::Patch,
    }
}

/// Accepts a JSON object or a string holding one; anything else returns `None`.
pub fn parse_args(args: &Value) -> Option<Map<String, Value>> {
    match args {
        Value::Object(map) => Some(map.clone()),
        Value::String(s) => match serde_json::from_str::<Value>(s).ok()? {
            Value::Object(map) => Some(map),
            _ => None,
        },
        _ => None,
    }
}

fn str_field<'a>(record: &'a Map<String, Value>, keys: &[&str]) -> Option<&'a str> {
    for key in keys {
        if let Some(Value::String(value)) = record.get(*key) {
            return Some(value.as_str());
        }
    }
    None
}

pub fn arg_path(record: &Map<String, Value>) -> &str {
    str_field(record, &["path", "file_path", "filePath", "filename"]).unwrap_or("")
}

fn edit_hunks(old_text: &str, new_text: &str) -> (Vec<Hunk>, usize) {
    let lines = diff_lines(old_text, new_text);
    let hunks = to_hunks(&lines, EDIT_CONTEXT_LINES);
    let skipped_after = trailing_skipped(&lines, &hunks);
    (hunks, skipped_after)
}

fn build_model(
    path: String,
    status: FileStatus,
    hunks: Vec<Hunk>,
    line_numbers: bool,
    skipped_after: usize,
) -> FileDiffModel {
    let stats = diff_stats(hunks.iter().flat_map(|h| h.lines.iter()));
    FileDiffModel {
        path,
        status,
        hunks,
        line_numbers,
        skipped_after,
        stats,
    }
}

fn total_stats(files: &[FileDiffModel]) -> DiffStats {
    let mut stats = DiffStats::default();
    for f in files {
        stats.added += f.stats.added;
        stats.removed += f.stats.removed;
    }
    stats
}

fn edit_diff(record: &Map<String, Value>) -> Option<Vec<FileDiffModel>> {
    let old_text = str_field(record, &["old_string", "oldString", "old_str"]);
    let new_text = str_field(record, &["new_string", "newString", "new_str"]);
    if old_text.is_none() && new_text.is_none() {
        return None;
    }
    let (hunks, skipped_after) = edit_hunks(old_text.unwrap_or(""), new_text.unwrap_or(""));
    Some(vec![build_model(
        arg_path(record).to_owned(),
        FileStatus::Modified,
        hunks,
        false,
        skipped_after,
    )])
}

fn multi_edit_diff(record: &Map<String, Value>) -> Option<Vec<FileDiffModel>> {
    let Some(Value::Array(edits)) = record.get("edits") else {
        return edit_diff(record);
    };
    let mut hunks = Vec::new();
    for edit in edits {
        let Some(e) = parse_args(edit) else {
            continue;
        };
        let old_text = str_field(&e, &["old_string", "oldString"]).unwrap_or("");
        let new_text = str_field(&e, &["new_string", "newString"]).unwrap_or("");
        let (part_hunks, _) = edit_hunks(old_text, new_text);
        // Separate edits sit at unknown distances from each other.
        for (i, mut h) in part_hunks.into_iter().enumerate() {
            if i == 0 {
                h.skipped_before = None;
            }
            hunks.push(h);
        }
    }
    Some(vec![build_model(
        arg_path(record).to_owned(),
        FileStatus::Modified,
        hunks,
        false,
        0,
    )])
}

fn write_diff(record: &Map<String, Value>) -> Option<Vec<FileDiffModel>> {
    let content = str_field(record, &["content", "text", "value", "file_text"])?;
    let lines = diff_lines("", content);
    let hunks = if lines.is_empty() {
        Vec::new()
    } else {
        vec![Hunk {
            old_start: 0,
            old_lines: 0,
            new_start: 1,
            new_lines: lines.len(),
            lines,
            skipped_before: Some(0),
        }]
    };
    Some(vec![build_model(
        arg_path(record).to_owned(),
        FileStatus::Added,
        hunks,
        true,
        0,
    )])
}

fn patch_diff(record: &Map<String, Value>) -> Option<Vec<FileDiffModel>> {
    let text = str_field(record, &["patch", "diff", "input"])?;
    if text.trim().is_empty() {
        return None;
    }
    let parsed = parse_patch(text);
    if parsed.is_empty() {
        return None;
    }
    let fallback = arg_path(record);
    let single = parsed.len() == 1;
    let files = parsed
        .into_iter()
        .map(|file| {
            let path = if single && !fallback.is_empty() {
                fallback.to_owned()
            } else {
                file.new_path
                    .filter(|p| !p.is_empty())
                    .or_else(|| file.old_path.filter(|p| !p.is_empty()))
                    .unwrap_or_else(|| fallback.to_owned())
            };
            build_model(path, file.status, file.hunks, file.line_numbers, 0)
        })
        .collect();
    Some(files)
}

/// Builds the diff for a file-mutating tool call, or `None` when it is not one (or args are unusable).
pub fn tool_diff_for(name: &str, args: &Value) -> Option<ToolDiff> {
    let kind = lookup_kind(name)?;
    let record = parse_args(args)?;
    let files = match kind {
        DiffKindId::Edit => edit_diff(&record),
        DiffKindId::MultiEdit => multi_edit_diff(&record),
        DiffKindId::Write => write_diff(&record),
        DiffKindId::Patch => patch_diff(&record),
    }?;
    let stats = total_stats(&files);
    let replace_all = record.get("replace_all") == Some(&Value::Bool(true));
    Some(ToolDiff {
        verb: verb_for(kind),
        files,
        stats,
        replace_all,
    })
}

/// Matches `frontend/src/lib/paths.ts`: `C:\...`, `C:/...`, or `\\server\share...`.
fn is_windows_absolute(path: &str) -> bool {
    let b = path.as_bytes();
    if b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && (b[2] == b'\\' || b[2] == b'/')
    {
        return true;
    }
    b.len() >= 3 && b[0] == b'\\' && b[1] == b'\\' && b[2] != b'\\' && b[2] != b'/'
}

fn is_windows_path(path: &str) -> bool {
    is_windows_absolute(path) || (path.contains('\\') && !path.contains('/'))
}

fn path_separator(path: &str) -> char {
    if is_windows_path(path) && path.contains('\\') {
        '\\'
    } else {
        '/'
    }
}

fn path_segments(path: &str) -> Vec<&str> {
    let win = is_windows_path(path);
    path.split(|c| if win { c == '\\' || c == '/' } else { c == '/' })
        .filter(|s| !s.is_empty())
        .collect()
}

/// Compact display path: keeps the last three segments of long paths, with an ellipsis in front.
pub fn short_path(path: &str) -> String {
    let parts = path_segments(path);
    if parts.len() <= 3 {
        return path.to_owned();
    }
    let sep = path_separator(path);
    let mut sep_buf = [0u8; 4];
    let sep_str = sep.encode_utf8(&mut sep_buf);
    format!("…{sep_str}{}", parts[parts.len() - 3..].join(sep_str))
}
