use serde_json::json;

use super::changes::{DiffVerb, short_path, tool_diff_for};
use super::patch::FileStatus;

#[test]
fn edit_diffs_old_vs_new_without_absolute_line_numbers() {
    let diff = tool_diff_for(
        "edit",
        &json!({ "path": "x.ts", "old_string": "a\nb\nc", "new_string": "a\nB\nc", "replace_all": true }),
    )
    .expect("expected edit diff");
    assert_eq!(diff.verb, DiffVerb::Edit);
    assert_eq!(diff.stats.added, 1);
    assert_eq!(diff.stats.removed, 1);
    assert!(diff.replace_all);
    assert!(!diff.files[0].line_numbers);
}

#[test]
fn write_marks_every_line_added_numbered_from_one() {
    let diff = tool_diff_for(
        "write",
        &json!({ "path": "new.rs", "content": "fn a() {}\nfn b() {}\n" }),
    )
    .expect("expected write diff");
    assert_eq!(diff.verb, DiffVerb::Write);
    assert_eq!(diff.stats.added, 2);
    assert_eq!(diff.stats.removed, 0);
    let file = &diff.files[0];
    assert_eq!(file.status, FileStatus::Added);
    assert!(file.line_numbers);
    let new_nos: Vec<_> = file.hunks[0].lines.iter().map(|l| l.new_no).collect();
    assert_eq!(new_nos, vec![Some(1), Some(2)]);
}

#[test]
fn patch_uses_path_arg_for_single_file_and_totals_multiple_files() {
    let single = tool_diff_for(
        "patch",
        &json!({ "path": "src/x.rs", "patch": "@@ -1,1 +1,2 @@\n a\n+b\n" }),
    )
    .expect("expected single patch");
    assert_eq!(single.files[0].path, "src/x.rs");

    let multi = tool_diff_for(
        "patch",
        &json!({
            "patch": "--- a/one\n+++ b/one\n@@ -1 +1 @@\n-a\n+b\n--- a/two\n+++ b/two\n@@ -1 +1,2 @@\n x\n+y\n"
        }),
    )
    .expect("expected multi patch");
    let paths: Vec<_> = multi.files.iter().map(|f| f.path.as_str()).collect();
    assert_eq!(paths, vec!["one", "two"]);
    assert_eq!(multi.stats.added, 2);
    assert_eq!(multi.stats.removed, 1);
}

#[test]
fn accepts_all_tool_name_aliases_and_json_string_args() {
    for name in ["edit", "str_replace", "replace"] {
        let d = tool_diff_for(name, &json!({ "old_str": "a", "new_str": "b" }))
            .expect("edit alias should work");
        assert_eq!(d.verb, DiffVerb::Edit);
    }
    for name in ["multiedit", "multi_edit"] {
        let d = tool_diff_for(
            name,
            &json!({
                "filePath": "a.rs",
                "edits": [{ "old_string": "a", "new_string": "b" }]
            }),
        )
        .expect("multiedit alias should work");
        assert_eq!(d.verb, DiffVerb::Edit);
        assert_eq!(d.files[0].path, "a.rs");
        assert_eq!(d.files[0].hunks[0].skipped_before, None);
    }
    for name in ["write", "create", "create_file", "write_file"] {
        let d = tool_diff_for(name, &json!({ "filename": "f.txt", "file_text": "hi" }))
            .expect("write alias should work");
        assert_eq!(d.verb, DiffVerb::Write);
        assert_eq!(d.files[0].path, "f.txt");
    }
    for name in ["patch", "apply_patch"] {
        let d = tool_diff_for(name, &json!({ "diff": "@@ -1 +1 @@\n-a\n+b" }))
            .expect("patch alias should work");
        assert_eq!(d.verb, DiffVerb::Patch);
    }
    let from_str = tool_diff_for(
        "edit",
        &json!(r#"{"file_path":"a.go","oldString":"x","newString":"y"}"#),
    )
    .expect("JSON string args should work");
    assert_eq!(from_str.files[0].path, "a.go");
}

#[test]
fn returns_none_for_unknown_tools_or_broken_args() {
    assert!(tool_diff_for("mystery", &json!({ "anything": 1 })).is_none());
    assert!(tool_diff_for("edit", &json!({ "path": "a" })).is_none());
    assert!(tool_diff_for("patch", &json!({ "path": "a", "patch": "" })).is_none());
    assert!(tool_diff_for("patch", &json!({ "input": "   " })).is_none());
    assert!(tool_diff_for("edit", &json!("not json")).is_none());
    assert!(tool_diff_for("edit", &json!(r#"{"path":"a","old_string":"x"#)).is_none());
    assert!(tool_diff_for("edit", &json!([1, 2, 3])).is_none());
    assert!(tool_diff_for("write", &json!({ "path": "a" })).is_none());
}

#[test]
fn short_path_keeps_last_three_segments() {
    assert_eq!(short_path("a/b.ts"), "a/b.ts");
    assert_eq!(
        short_path("/Users/me/work/proj/src/lib/x.ts"),
        "…/src/lib/x.ts"
    );
    assert_eq!(short_path("C:\\a\\b\\c\\d.ts"), "…\\b\\c\\d.ts");
    assert_eq!(short_path("/a/b/c/d.ts"), "…/b/c/d.ts");
    assert_eq!(short_path(""), "");
}

#[test]
fn patch_skips_empty_paths_when_choosing_display_path() {
    let diff = tool_diff_for(
        "patch",
        &json!({
            "patch": "rename from old.rs\nrename to new.rs\n--- a/old.rs\n+++ \n@@ -1 +1 @@\n-a\n+b\n"
        }),
    )
    .expect("expected patch diff");
    assert_eq!(diff.files[0].path, "old.rs");
}
