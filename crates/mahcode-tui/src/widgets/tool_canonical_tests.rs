use super::*;
use serde_json::json;

fn canon(name: &str, args: Value) -> (String, Value) {
    canonical_tool(name.to_string(), args)
}

#[test]
fn native_and_unknown_tools_pass_through() {
    let args = json!({ "path": "a.rs", "old_string": "x", "new_string": "y" });
    assert_eq!(canon("edit", args.clone()), ("edit".to_string(), args));
    assert_eq!(canon("mystery", json!({ "a": 1 })), ("mystery".to_string(), json!({ "a": 1 })));
}

#[test]
fn canonicalization_is_idempotent() {
    let (name, args) = canon("edit_file", json!({ "Path": "a.rs", "Target": "x", "Replacement": "y" }));
    assert_eq!(canonical_tool(name.clone(), args.clone()), (name, args));
}

#[test]
fn claude_edit_write_read_get_path() {
    let (name, args) = canon("Edit", json!({ "file_path": "/r/a.rs", "old_string": "a", "new_string": "b" }));
    assert_eq!(name, "edit");
    assert_eq!(args["path"], "/r/a.rs");
    assert_eq!(args["old_string"], "a");
    let (name, args) = canon("Write", json!({ "file_path": "/r/n.rs", "content": "x" }));
    assert_eq!((name.as_str(), &args["path"], &args["content"]), ("write", &json!("/r/n.rs"), &json!("x")));
    assert_eq!(canon("Read", json!({ "file_path": "a" })).1["path"], "a");
    assert_eq!(canon("Bash", json!({ "command": "ls" })).0, "bash");
}

#[test]
fn claude_multiedit_flattens_into_one_edit() {
    let (name, args) = canon(
        "MultiEdit",
        json!({ "file_path": "a", "edits": [
            { "old_string": "a", "new_string": "b" },
            { "old_string": "c", "new_string": "d" }
        ]}),
    );
    assert_eq!(name, "edit");
    assert_eq!(args, json!({ "path": "a", "old_string": "a\nc", "new_string": "b\nd" }));
}

#[test]
fn antigravity_edits_map_to_edit() {
    let (name, args) = canon("edit_file", json!({ "Path": "/r/S.md", "Target": "old", "Replacement": "new" }));
    assert_eq!(name, "edit");
    assert_eq!(args, json!({ "path": "/r/S.md", "old_string": "old", "new_string": "new" }));
    let (name, args) = canon(
        "edit_file",
        json!({ "Path": "/r/a.ts", "Edits": [
            { "Target": "old1", "Replacement": "new1" },
            { "Target": "old2", "Replacement": "new2" }
        ]}),
    );
    assert_eq!(name, "edit");
    assert_eq!(args, json!({ "path": "/r/a.ts", "old_string": "old1\nold2", "new_string": "new1\nnew2" }));
    let (name, args) = canon(
        "replace_file_content",
        json!({ "TargetFile": "/r/a.ts", "TargetContent": "x", "ReplacementContent": "y", "AllowMultiple": true }),
    );
    assert_eq!(name, "edit");
    assert_eq!(args["replace_all"], true);
    assert_eq!(args["new_string"], "y");
    let (name, args) = canon(
        "multi_replace_file_content",
        json!({ "TargetFile": "f", "ReplacementChunks": [{ "TargetContent": "a", "ReplacementContent": "b" }] }),
    );
    assert_eq!((name.as_str(), &args["old_string"]), ("edit", &json!("a")));
}

#[test]
fn antigravity_writes_commands_and_reads() {
    let (name, args) = canon("write_to_file", json!({ "TargetFile": "/r/n.md", "CodeContent": "# hi" }));
    assert_eq!((name.as_str(), &args["path"], &args["content"]), ("write", &json!("/r/n.md"), &json!("# hi")));
    assert_eq!(canon("write_file", json!({ "Path": "p", "Content": "c" })).1["content"], "c");
    let (name, args) = canon("run_command", json!({ "CommandLine": "cargo test", "WaitMsBeforeAsync": 5000 }));
    assert_eq!((name.as_str(), &args["command"]), ("bash", &json!("cargo test")));
    let (name, args) = canon("view_file", json!({ "AbsolutePath": "/a.rs", "StartLine": 10, "EndLine": 19 }));
    assert_eq!(name, "read");
    assert_eq!(args, json!({ "path": "/a.rs", "offset": 10, "limit": 10 }));
    assert_eq!(canon("list_dir", json!({ "DirectoryPath": "/r" })).1["path"], "/r");
}

#[test]
fn json_string_arguments_are_parsed() {
    let (name, args) = canon("write_file", Value::String(r#"{"Path":"a","Content":"b"}"#.into()));
    assert_eq!((name.as_str(), &args["path"]), ("write", &json!("a")));
}

fn rendered_text(name: &str, args: Value) -> String {
    use crate::widgets::{ToolCardState, ToolCardWidget};
    let (tool_name, arguments) = canon(name, args);
    let state = ToolCardState { tool_name, arguments, completed: true, ..Default::default() };
    let theme = crate::theme::TuiTheme::dark();
    let renderer = crate::markdown::MarkdownRenderer::new();
    let widget = ToolCardWidget { state: &state, theme: &theme, renderer: &renderer };
    widget
        .render_lines(80)
        .iter()
        .map(|line| line.spans.iter().map(|s| s.content.as_ref()).collect::<String>())
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn antigravity_edit_renders_as_tui_diff_block() {
    let text = rendered_text(
        "edit_file",
        json!({ "Path": "/r/STATE.md", "Target": "old line", "Replacement": "new line" }),
    );
    assert!(text.contains("STATE.md"), "{text}");
    assert!(text.contains("old line") && text.contains("new line"), "{text}");
}

#[test]
fn claude_write_renders_as_tui_write_panel() {
    let text = rendered_text("Write", json!({ "file_path": "/r/new.rs", "content": "fn main() {}" }));
    assert!(text.contains("Write /r/new.rs"), "{text}");
    assert!(text.contains("fn main() {}"), "{text}");
}
