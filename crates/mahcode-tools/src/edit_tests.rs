//! Unit tests for the `edit` tool.
//!
//! Lives in a sibling file per the project's mandatory test-separation rule:
//! never at the bottom of `edit.rs`.

use super::*;

use serde_json::json;
use std::fs;
use std::path::{Path, PathBuf};

use mahcode_core::{MessageId, SessionId, ToolContext, ToolError};

// ---------------------------------------------------------------------------
// Fixtures
// ---------------------------------------------------------------------------

/// Fresh workspace directory for a single test. Removed and recreated so
/// stale files from previous runs cannot affect the assertions.
fn fresh_workspace(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("mahcode-edit-tests-{name}"));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("create test workspace");
    dir
}

fn test_ctx(workspace: &Path) -> ToolContext {
    ToolContext::new(SessionId::new(), MessageId::new(), workspace.to_path_buf())
}

fn write_file(workspace: &Path, rel: &str, content: &str) -> PathBuf {
    let path = workspace.join(rel);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).expect("create parent directories");
    }
    fs::write(&path, content).expect("write test fixture");
    path
}

fn read_file(workspace: &Path, rel: &str) -> String {
    fs::read_to_string(workspace.join(rel)).expect("read test fixture file")
}

// ---------------------------------------------------------------------------
// Trait methods
// ---------------------------------------------------------------------------

#[test]
fn edit_tool_name_description_and_schema() {
    let tool = EditTool;
    assert_eq!(tool.name(), "edit");
    assert_eq!(
        tool.description(),
        "Perform exact string replacements in a file. Relative paths start at the active workspace; `~` expands to the current user's home. Access outside the workspace pauses for write permission. The target old_string must match exactly; multiple matches fail unless replace_all is true."
    );
    assert_eq!(
        tool.parameters_schema(),
        json!({
            "type": "object",
            "properties": {
                "path": {
                    "type": "string",
                    "description": "Path to the file. Relative paths start at the workspace root; absolute and `~` paths outside it pause for write permission."
                },
                "old_string": {
                    "type": "string",
                    "description": "The exact character sequence to replace, including exact whitespace and indentation."
                },
                "new_string": {
                    "type": "string",
                    "description": "The replacement text."
                },
                "replace_all": {
                    "type": "boolean",
                    "description": "When true, replaces all occurrences. When false, replaces only if exactly one occurrence exists. Defaults to false."
                }
            },
            "required": ["path", "old_string", "new_string"]
        })
    );
}

// ---------------------------------------------------------------------------
// Single match
// ---------------------------------------------------------------------------

#[tokio::test]
async fn edit_replaces_single_exact_match() {
    let workspace = fresh_workspace("single-match");
    write_file(&workspace, "notes.txt", "alpha\nbeta\ngamma\n");

    let tool = EditTool;
    let ctx = test_ctx(&workspace);
    let result = tool
        .execute(
            &ctx,
            "call-1",
            json!({ "path": "notes.txt", "old_string": "beta", "new_string": "BETA" }),
        )
        .await
        .expect("edit should succeed");

    assert_eq!(result.call_id, "call-1");
    assert!(!result.is_error);
    assert_eq!(
        result.output,
        "Successfully replaced 1 occurrence(s) in notes.txt"
    );
    assert_eq!(read_file(&workspace, "notes.txt"), "alpha\nBETA\ngamma\n");
}

#[tokio::test]
async fn edit_replaces_nested_path() {
    let workspace = fresh_workspace("nested-path");
    write_file(
        &workspace,
        "sub/deep.txt",
        "fn main() {\n    let x = 1;\n}\n",
    );

    let tool = EditTool;
    let ctx = test_ctx(&workspace);
    let result = tool
        .execute(
            &ctx,
            "call-1",
            json!({
                "path": "sub/deep.txt",
                "old_string": "let x = 1;",
                "new_string": "let x = 42;",
            }),
        )
        .await
        .expect("edit should succeed");

    assert!(!result.is_error);
    assert_eq!(
        read_file(&workspace, "sub/deep.txt"),
        "fn main() {\n    let x = 42;\n}\n"
    );
}

// ---------------------------------------------------------------------------
// Multiline replacement preserving exact whitespace and indentation
// ---------------------------------------------------------------------------

#[tokio::test]
async fn edit_replaces_multiline_block_preserving_indentation() {
    let workspace = fresh_workspace("multiline");
    write_file(
        &workspace,
        "code.rs",
        "fn main() {\n    let x = 1;\n    let y = 2;\n}\n",
    );

    let tool = EditTool;
    let ctx = test_ctx(&workspace);
    let result = tool
        .execute(
            &ctx,
            "call-1",
            json!({
                "path": "code.rs",
                "old_string": "    let x = 1;\n    let y = 2;\n",
                "new_string": "    let x = 10;\n    let y = 20;\n",
            }),
        )
        .await
        .expect("edit should succeed");

    assert!(!result.is_error);
    assert_eq!(
        read_file(&workspace, "code.rs"),
        "fn main() {\n    let x = 10;\n    let y = 20;\n}\n"
    );
}

#[tokio::test]
async fn edit_is_sensitive_to_exact_whitespace_and_indentation() {
    let workspace = fresh_workspace("indentation");
    write_file(
        &workspace,
        "code.rs",
        "fn main() {\n    let x = 1;\n    let y = 2;\n}\n",
    );

    let tool = EditTool;
    let ctx = test_ctx(&workspace);
    // Dropping the leading indentation on each line means the sequence does
    // not occur verbatim in the file.
    let result = tool
        .execute(
            &ctx,
            "call-1",
            json!({
                "path": "code.rs",
                "old_string": "let x = 1;\nlet y = 2;\n",
                "new_string": "let x = 10;\nlet y = 20;\n",
            }),
        )
        .await
        .expect("edit should return an error result rather than fail");

    assert!(result.is_error);
    assert_eq!(
        result.output,
        "Could not find old_string in code.rs. It must match exactly, including whitespace and indentation."
    );
    assert_eq!(
        read_file(&workspace, "code.rs"),
        "fn main() {\n    let x = 1;\n    let y = 2;\n}\n"
    );
}

// ---------------------------------------------------------------------------
// Zero occurrences
// ---------------------------------------------------------------------------

#[tokio::test]
async fn edit_zero_occurrences_returns_actionable_error_result() {
    let workspace = fresh_workspace("zero-occurrences");
    write_file(&workspace, "notes.txt", "alpha\nbeta\n");

    let tool = EditTool;
    let ctx = test_ctx(&workspace);
    let result = tool
        .execute(
            &ctx,
            "call-1",
            json!({ "path": "notes.txt", "old_string": "gamma", "new_string": "GAMMA" }),
        )
        .await
        .expect("edit of missing string should return an error result, not fail");

    assert!(result.is_error);
    assert_eq!(result.call_id, "call-1");
    assert_eq!(
        result.output,
        "Could not find old_string in notes.txt. It must match exactly, including whitespace and indentation."
    );
    assert_eq!(read_file(&workspace, "notes.txt"), "alpha\nbeta\n");
}

// ---------------------------------------------------------------------------
// Multiple occurrences
// ---------------------------------------------------------------------------

#[tokio::test]
async fn edit_multiple_occurrences_without_replace_all_is_rejected() {
    let workspace = fresh_workspace("multiple");
    write_file(&workspace, "notes.txt", "foo\nbar\nfoo\nbaz\nfoo\n");

    let tool = EditTool;
    let ctx = test_ctx(&workspace);
    let result = tool
        .execute(
            &ctx,
            "call-1",
            json!({ "path": "notes.txt", "old_string": "foo", "new_string": "FOO" }),
        )
        .await
        .expect("ambiguous edit should return an error result, not fail");

    assert!(result.is_error);
    assert_eq!(
        result.output,
        "Target string appears 3 times in notes.txt. Set replace_all: true or provide more surrounding context to uniquely identify the match."
    );
    // The file must be left untouched by a rejected ambiguous edit.
    assert_eq!(
        read_file(&workspace, "notes.txt"),
        "foo\nbar\nfoo\nbaz\nfoo\n"
    );
}

#[tokio::test]
async fn edit_multiple_occurrences_with_replace_all_replaces_all() {
    let workspace = fresh_workspace("replace-all");
    write_file(&workspace, "notes.txt", "foo\nbar\nfoo\nbaz\nfoo\n");

    let tool = EditTool;
    let ctx = test_ctx(&workspace);
    let result = tool
        .execute(
            &ctx,
            "call-1",
            json!({
                "path": "notes.txt",
                "old_string": "foo",
                "new_string": "FOO",
                "replace_all": true,
            }),
        )
        .await
        .expect("edit with replace_all should succeed");

    assert!(!result.is_error);
    assert_eq!(
        result.output,
        "Successfully replaced 3 occurrence(s) in notes.txt"
    );
    assert_eq!(
        read_file(&workspace, "notes.txt"),
        "FOO\nbar\nFOO\nbaz\nFOO\n"
    );
}

// ---------------------------------------------------------------------------
// Error cases
// ---------------------------------------------------------------------------

#[tokio::test]
async fn edit_missing_file_returns_error_result() {
    let workspace = fresh_workspace("missing-file");
    let tool = EditTool;
    let ctx = test_ctx(&workspace);
    let result = tool
        .execute(
            &ctx,
            "call-1",
            json!({ "path": "nope.txt", "old_string": "x", "new_string": "y" }),
        )
        .await
        .expect("edit of missing file should return an error result, not fail");

    assert!(result.is_error);
    assert_eq!(result.call_id, "call-1");
    assert!(result.output.contains("not found"));
}

#[tokio::test]
async fn edit_empty_old_string_is_rejected() {
    let workspace = fresh_workspace("empty-old-string");
    write_file(&workspace, "notes.txt", "alpha\nbeta\n");

    let tool = EditTool;
    let ctx = test_ctx(&workspace);
    let result = tool
        .execute(
            &ctx,
            "call-1",
            json!({ "path": "notes.txt", "old_string": "", "new_string": "x" }),
        )
        .await
        .expect("edit with empty old_string should return an error result, not fail");

    assert!(result.is_error);
    assert_eq!(read_file(&workspace, "notes.txt"), "alpha\nbeta\n");
}

#[tokio::test]
async fn edit_path_outside_workspace_is_rejected() {
    let workspace = fresh_workspace("traversal");
    let tool = EditTool;
    let ctx = test_ctx(&workspace);

    // Absolute path outside the workspace.
    let err = tool
        .execute(
            &ctx,
            "call-1",
            json!({ "path": "/etc/passwd", "old_string": "x", "new_string": "y" }),
        )
        .await
        .unwrap_err();
    assert!(matches!(err, ToolError::PermissionRequired { .. }));

    // Relative path escaping the workspace.
    let err = tool
        .execute(
            &ctx,
            "call-2",
            json!({ "path": "../outside.txt", "old_string": "x", "new_string": "y" }),
        )
        .await
        .unwrap_err();
    assert!(matches!(err, ToolError::PermissionRequired { .. }));

    // Nothing was written outside the workspace.
    let escaped = workspace.join("..").join("outside.txt");
    assert!(!escaped.exists());
}

// ---------------------------------------------------------------------------
// Cancellation
// ---------------------------------------------------------------------------

#[tokio::test]
async fn edit_respects_cancellation() {
    let workspace = fresh_workspace("cancellation");
    write_file(&workspace, "notes.txt", "alpha\nbeta\n");

    let tool = EditTool;
    let ctx = test_ctx(&workspace);
    ctx.cancel();

    let err = tool
        .execute(
            &ctx,
            "call-1",
            json!({ "path": "notes.txt", "old_string": "alpha", "new_string": "ALPHA" }),
        )
        .await
        .unwrap_err();
    assert_eq!(err, ToolError::Cancelled);

    // No changes were applied after cancellation.
    assert_eq!(read_file(&workspace, "notes.txt"), "alpha\nbeta\n");
}
