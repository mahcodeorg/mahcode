//! Tool-name canonicalization, fast diff-tool check, line estimation, and header hints.

use serde_json::{Value, json};

use crate::model::diff::DiffVerb;

/// Fast name-only check so ordinary tools (`read`, `shell`, `grep`, ...) never hash arguments
/// or touch the prepared-diff cache.
pub fn is_diff_tool_name(raw_name: &str) -> bool {
    let base = raw_name
        .rsplit_once("__")
        .map_or(raw_name, |(_, rest)| rest);
    matches!(
        base,
        "edit"
            | "str_replace"
            | "replace"
            | "multiedit"
            | "multi_edit"
            | "write"
            | "create"
            | "create_file"
            | "write_file"
            | "patch"
            | "apply_patch"
            | "Edit"
            | "MultiEdit"
            | "Write"
            | "NotebookEdit"
            | "edit_file"
            | "replace_file_content"
            | "multi_replace_file_content"
            | "write_to_file"
    )
}

/// Maps external-engine names and `mcp__<server>__<tool>` prefixes onto native diff tool names.
pub fn canonical_diff_tool(raw_name: &str, args: &Value) -> Option<(&'static str, Value)> {
    let base = raw_name
        .rsplit_once("__")
        .map_or(raw_name, |(_, rest)| rest);
    match base {
        "Edit" => Some(("edit", args.clone())),
        "MultiEdit" => Some(("multiedit", args.clone())),
        "Write" => Some(("write", args.clone())),
        "NotebookEdit" => {
            let obj = parse_obj(args)?;
            Some((
                "edit",
                json!({
                    "path": obj.get("notebook_path").cloned().unwrap_or(Value::Null),
                    "old_string": "",
                    "new_string": obj.get("new_source").cloned().unwrap_or(Value::String(String::new())),
                }),
            ))
        }
        "edit_file" => {
            let obj = parse_obj(args)?;
            if let Some(edits) = obj.get("Edits") {
                return Some((
                    "multiedit",
                    json!({
                        "path": obj.get("Path").cloned().unwrap_or(Value::Null),
                        "edits": normalize_chunks(edits),
                    }),
                ));
            }
            Some((
                "edit",
                json!({
                    "path": obj.get("Path").cloned().unwrap_or(Value::Null),
                    "old_string": obj.get("Target").cloned().unwrap_or(Value::String(String::new())),
                    "new_string": obj.get("Replacement").cloned().unwrap_or(Value::String(String::new())),
                }),
            ))
        }
        "replace_file_content" => {
            let obj = parse_obj(args)?;
            Some((
                "edit",
                json!({
                    "path": obj.get("TargetFile").cloned().unwrap_or(Value::Null),
                    "old_string": obj.get("TargetContent").cloned().unwrap_or(Value::String(String::new())),
                    "new_string": obj.get("ReplacementContent").cloned().unwrap_or(Value::String(String::new())),
                    "replace_all": obj.get("AllowMultiple") == Some(&Value::Bool(true)),
                }),
            ))
        }
        "multi_replace_file_content" => {
            let obj = parse_obj(args)?;
            let edits = obj
                .get("ReplacementChunks")
                .map(normalize_chunks)
                .unwrap_or_default();
            Some((
                "multiedit",
                json!({
                    "path": obj.get("TargetFile").cloned().unwrap_or(Value::Null),
                    "edits": edits,
                }),
            ))
        }
        "write_to_file" => {
            let obj = parse_obj(args)?;
            Some((
                "write",
                json!({
                    "path": obj.get("TargetFile").cloned().unwrap_or(Value::Null),
                    "content": obj.get("CodeContent").cloned().unwrap_or(Value::String(String::new())),
                }),
            ))
        }
        "write_file" => {
            if let Some(obj) = parse_obj(args)
                && obj.contains_key("Path")
            {
                return Some((
                    "write",
                    json!({
                        "path": obj.get("Path").cloned().unwrap_or(Value::Null),
                        "content": obj.get("Content").cloned().unwrap_or(Value::String(String::new())),
                    }),
                ));
            }
            Some(("write", args.clone()))
        }
        "edit" | "str_replace" | "replace" => Some(("edit", args.clone())),
        "multiedit" | "multi_edit" => Some(("multiedit", args.clone())),
        "write" | "create" | "create_file" => Some(("write", args.clone())),
        "patch" | "apply_patch" => Some(("patch", args.clone())),
        _ => None,
    }
}

/// Immediately known verb and path for showing a placeholder while a large diff prepares.
pub fn extract_header_hint(canon_name: &str, args: &Value) -> (DiffVerb, Option<String>) {
    let verb = match canon_name {
        "write" | "create" | "create_file" | "write_file" => DiffVerb::Write,
        "patch" | "apply_patch" => DiffVerb::Patch,
        _ => DiffVerb::Edit,
    };
    let path = parse_obj(args).and_then(|obj| {
        ["path", "file_path", "filePath", "filename"]
            .into_iter()
            .find_map(|k| obj.get(k).and_then(Value::as_str).map(str::to_owned))
    });
    (verb, path)
}

fn parse_obj(args: &Value) -> Option<serde_json::Map<String, Value>> {
    match args {
        Value::Object(map) => Some(map.clone()),
        Value::String(s) => match serde_json::from_str::<Value>(s).ok()? {
            Value::Object(map) => Some(map),
            _ => None,
        },
        _ => None,
    }
}

fn normalize_chunks(value: &Value) -> Value {
    let list = match value {
        Value::Array(arr) => arr.clone(),
        Value::String(s) => serde_json::from_str::<Vec<Value>>(s).unwrap_or_default(),
        _ => return Value::Array(Vec::new()),
    };
    let mapped: Vec<Value> = list
        .into_iter()
        .filter_map(|item| {
            let obj = parse_obj(&item)?;
            let old = obj
                .get("TargetContent")
                .or_else(|| obj.get("Target"))
                .cloned()
                .unwrap_or(Value::String(String::new()));
            let new = obj
                .get("ReplacementContent")
                .or_else(|| obj.get("Replacement"))
                .cloned()
                .unwrap_or(Value::String(String::new()));
            Some(json!({ "old_string": old, "new_string": new }))
        })
        .collect();
    Value::Array(mapped)
}

fn count_str_lines(s: &str) -> usize {
    if s.is_empty() {
        0
    } else {
        s.bytes().filter(|&b| b == b'\n').count() + 1
    }
}

/// Counts approximate lines across edit, multiedit (`edits`), write, and patch fields.
pub fn estimate_lines(args: &Value) -> usize {
    let Some(map) = parse_obj(args) else {
        return 0;
    };
    let mut total = 0usize;
    for key in [
        "content",
        "text",
        "value",
        "file_text",
        "patch",
        "diff",
        "input",
        "old_string",
        "new_string",
        "oldString",
        "newString",
        "old_str",
        "new_str",
    ] {
        if let Some(Value::String(s)) = map.get(key) {
            total += count_str_lines(s);
        }
    }
    if let Some(Value::Array(edits)) = map.get("edits") {
        for edit in edits {
            if let Some(e) = parse_obj(edit) {
                for k in ["old_string", "new_string", "oldString", "newString"] {
                    if let Some(Value::String(s)) = e.get(k) {
                        total += count_str_lines(s);
                    }
                }
            }
        }
    }
    total
}
