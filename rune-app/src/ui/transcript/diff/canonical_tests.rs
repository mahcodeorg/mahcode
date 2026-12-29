use serde_json::json;

use super::canonical::{
    canonical_diff_tool, estimate_lines, extract_header_hint, is_diff_tool_name,
};
use crate::model::diff::{DiffVerb, tool_diff_for};

#[test]
fn recognizes_diff_tools_and_rejects_ordinary_ones() {
    for name in [
        "edit",
        "Edit",
        "write",
        "Write",
        "patch",
        "apply_patch",
        "mcp__fs__edit",
        "edit_file",
        "replace_file_content",
        "multi_replace_file_content",
        "write_to_file",
        "NotebookEdit",
    ] {
        assert!(is_diff_tool_name(name), "{name} should be a diff tool");
    }
    for name in ["read", "shell", "bash", "grep", "glob", "mystery"] {
        assert!(!is_diff_tool_name(name), "{name} must not be a diff tool");
    }
}

#[test]
fn maps_claude_code_and_antigravity_edit_and_write_aliases() {
    let (name, args) = canonical_diff_tool(
        "Edit",
        &json!({ "file_path": "/r/a.rs", "old_string": "a\nb", "new_string": "a\nc", "replace_all": true }),
    )
    .expect("Edit");
    let diff = tool_diff_for(name, &args).expect("diff");
    assert_eq!(diff.verb, DiffVerb::Edit);
    assert!(diff.replace_all);
    assert_eq!(diff.files[0].path, "/r/a.rs");

    let (name, args) = canonical_diff_tool(
        "NotebookEdit",
        &json!({ "notebook_path": "n.ipynb", "cell_id": "c1", "new_source": "print(1)" }),
    )
    .expect("NotebookEdit");
    assert_eq!(tool_diff_for(name, &args).unwrap().files[0].path, "n.ipynb");

    let (name, args) = canonical_diff_tool(
        "edit_file",
        &json!({
            "Path": "/r/Sidebar.tsx",
            "Edits": [
                { "Target": "oldA", "Replacement": "newA\nextraA" },
                { "Target": "oldB", "Replacement": "newB" }
            ]
        }),
    )
    .expect("edit_file multi");
    let diff = tool_diff_for(name, &args).expect("multi diff");
    assert_eq!(diff.files[0].hunks.len(), 2);
    assert_eq!((diff.stats.added, diff.stats.removed), (3, 2));

    let (name, args) = canonical_diff_tool(
        "edit_file",
        &json!({
            "Path": "/r/Pane.tsx",
            "Edits": r#"[{"Target":"a","Replacement":"b\nc"}]"#
        }),
    )
    .expect("json string Edits");
    assert_eq!(tool_diff_for(name, &args).unwrap().stats.added, 2);

    let (name, args) = canonical_diff_tool(
        "replace_file_content",
        &json!({ "TargetFile": "/r/a.ts", "TargetContent": "x", "ReplacementContent": "y\nz", "AllowMultiple": true }),
    )
    .expect("replace_file_content");
    let diff = tool_diff_for(name, &args).unwrap();
    assert!(diff.replace_all);
    assert_eq!(diff.stats.added, 2);

    let (name, args) = canonical_diff_tool(
        "write_to_file",
        &json!({ "TargetFile": "/r/new.md", "CodeContent": "# hi\n" }),
    )
    .expect("write_to_file");
    assert_eq!(tool_diff_for(name, &args).unwrap().verb, DiffVerb::Write);

    let (name, args) =
        canonical_diff_tool("write_file", &json!(r#"{"Path":"a.txt","Content":"hi"}"#))
            .expect("json string write_file");
    assert_eq!(tool_diff_for(name, &args).unwrap().files[0].path, "a.txt");
}

#[test]
fn estimate_lines_counts_multiedit_entries() {
    let edits: Vec<_> = (0..600)
        .map(|i| json!({ "old_string": format!("a{i}"), "new_string": format!("b{i}") }))
        .collect();
    let est = estimate_lines(&json!({ "path": "big.rs", "edits": edits }));
    assert_eq!(est, 1200);
}

#[test]
fn extract_header_hint_returns_verb_and_path() {
    let (verb, path) = extract_header_hint("write", &json!({ "path": "src/big.rs" }));
    assert_eq!(verb, DiffVerb::Write);
    assert_eq!(path.as_deref(), Some("src/big.rs"));
}
