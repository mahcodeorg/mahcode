//! Maps external-engine tool calls (Claude Code, Antigravity) onto mahcode's
//! native tool vocabulary so the TUI renders them with the native cards:
//! diff blocks for edits, write panels for created files, bash rows, etc.
//!
//! Mirrors `frontend/src/components/session/tools/canonical.ts` (tag v1.12.0). Unknown names
//! pass through unchanged and canonical input maps to itself (idempotent).
//! Multi-edits are flattened into one `edit`: the TUI diff card takes a single
//! old/new pair.

use serde_json::{Map, Value, json};

fn get<'a>(args: &'a Value, keys: &[&str]) -> Option<&'a Value> {
    keys.iter().find_map(|k| args.get(*k).filter(|v| !v.is_null()))
}

fn text(args: &Value, keys: &[&str]) -> Value {
    get(args, keys).cloned().unwrap_or_else(|| Value::String(String::new()))
}

fn opt(args: &Value, keys: &[&str]) -> Value {
    get(args, keys).cloned().unwrap_or(Value::Null)
}

/// Keeps every original key and adds `path` from the first matching alias key.
fn with_path(args: &Value, keys: &[&str]) -> Value {
    let mut out = args.as_object().cloned().unwrap_or_else(Map::new);
    if let Some(path) = get(args, keys) {
        out.insert("path".into(), path.clone());
    }
    Value::Object(out)
}

/// `StartLine`/`EndLine` (1-based, inclusive) → `offset`/`limit`.
fn read_args(args: &Value, path_key: &str) -> Value {
    let mut out = Map::new();
    out.insert("path".into(), opt(args, &[path_key]));
    let start = args.get("StartLine").and_then(Value::as_i64);
    let end = args.get("EndLine").and_then(Value::as_i64);
    if let Some(start) = start {
        out.insert("offset".into(), json!(start));
    }
    if let Some(end) = end {
        out.insert("limit".into(), json!(end - start.unwrap_or(1) + 1));
    }
    Value::Object(out)
}

/// The TUI edit card diffs one `old_string`/`new_string` pair, so several
/// edits are stacked into one pair (each edit's lines stay adjacent).
fn flatten_edits(path: Value, edits: &[Value], old_keys: &[&str], new_keys: &[&str]) -> Value {
    let join = |keys: &[&str]| {
        edits
            .iter()
            .filter_map(|e| get(e, keys).and_then(Value::as_str))
            .collect::<Vec<_>>()
            .join("\n")
    };
    json!({ "path": path, "old_string": join(old_keys), "new_string": join(new_keys) })
}

fn edits_of<'a>(args: &'a Value, key: &str) -> &'a [Value] {
    args.get(key).and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[])
}

/// Engine tool call → `(mahcode tool name, mahcode-shaped arguments)`.
pub fn canonical_tool(name: String, args: Value) -> (String, Value) {
    // JSON-string arguments are normalized into objects first.
    let args = match args {
        Value::String(raw) => serde_json::from_str(&raw).unwrap_or(Value::String(raw)),
        other => other,
    };
    let (canonical, mapped) = match name.as_str() {
        // Claude Code: PascalCase names, snake_case `file_path` arguments.
        "Edit" => ("edit", with_path(&args, &["file_path"])),
        "MultiEdit" => (
            "edit",
            flatten_edits(opt(&args, &["file_path"]), edits_of(&args, "edits"), &["old_string"], &["new_string"]),
        ),
        "Write" => ("write", with_path(&args, &["file_path"])),
        "NotebookEdit" => (
            "edit",
            json!({
                "path": opt(&args, &["notebook_path"]),
                "old_string": "",
                "new_string": text(&args, &["new_source"]),
            }),
        ),
        "Bash" => ("bash", args),
        "Read" => ("read", with_path(&args, &["file_path"])),
        "Grep" => ("grep", args),
        "Glob" => ("glob", args),
        "LS" => ("list", args),
        "TodoWrite" => ("todo", args),
        "Skill" => ("skill", args),
        // Antigravity: snake_case names, PascalCase arguments.
        "edit_file" => {
            let mapped = if let Some(edits) = args.get("Edits").and_then(Value::as_array) {
                flatten_edits(
                    opt(&args, &["Path"]),
                    edits,
                    &["Target", "TargetContent"],
                    &["Replacement", "ReplacementContent"],
                )
            } else {
                json!({
                    "path": opt(&args, &["Path"]),
                    "old_string": text(&args, &["Target"]),
                    "new_string": text(&args, &["Replacement"]),
                })
            };
            ("edit", mapped)
        }
        "replace_file_content" => (
            "edit",
            json!({
                "path": opt(&args, &["TargetFile"]),
                "old_string": text(&args, &["TargetContent"]),
                "new_string": text(&args, &["ReplacementContent"]),
                "replace_all": args.get("AllowMultiple").and_then(Value::as_bool).unwrap_or(false),
            }),
        ),
        "multi_replace_file_content" => (
            "edit",
            flatten_edits(
                opt(&args, &["TargetFile"]),
                edits_of(&args, "ReplacementChunks"),
                &["TargetContent", "Target"],
                &["ReplacementContent", "Replacement"],
            ),
        ),
        "write_to_file" => (
            "write",
            json!({ "path": opt(&args, &["TargetFile"]), "content": text(&args, &["CodeContent"]) }),
        ),
        "write_file" => (
            "write",
            json!({ "path": opt(&args, &["Path"]), "content": text(&args, &["Content"]) }),
        ),
        "run_command" => (
            "bash",
            json!({ "command": text(&args, &["CommandLine"]), "cwd": opt(&args, &["Cwd"]) }),
        ),
        "view_file" => ("read", read_args(&args, "AbsolutePath")),
        "read_file" if args.get("Path").is_some() => ("read", read_args(&args, "Path")),
        "grep_search" => (
            "grep",
            json!({ "pattern": opt(&args, &["Query"]), "path": opt(&args, &["SearchPath"]) }),
        ),
        "find_by_name" => (
            "glob",
            json!({ "pattern": opt(&args, &["Pattern"]), "path": opt(&args, &["SearchDirectory"]) }),
        ),
        "list_dir" => ("list", json!({ "path": opt(&args, &["DirectoryPath"]) })),
        _ => return (name, args),
    };
    (canonical.to_string(), mapped)
}

#[cfg(test)]
#[path = "tool_canonical_tests.rs"]
mod tool_canonical_tests;
