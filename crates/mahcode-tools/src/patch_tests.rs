//! Unit tests for the `patch` tool.
//!
//! Lives in a sibling file per the project's mandatory test-separation rule:
//! never at the bottom of `patch.rs`.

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
    let dir = std::env::temp_dir().join(format!("mahcode-patch-tests-{name}"));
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
fn patch_tool_name_description_and_schema() {
    let tool = PatchTool;
    assert_eq!(tool.name(), "patch");
    assert_eq!(
        tool.description(),
        "Apply a unified diff patch to a file. Relative paths start at the active workspace; `~` expands to the current user's home. Access outside the workspace pauses for write permission. Supports standard unified diff hunks."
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
                "patch": {
                    "type": "string",
                    "description": "The unified diff content to apply."
                }
            },
            "required": ["path", "patch"]
        })
    );
}

// ---------------------------------------------------------------------------
// Single hunk
// ---------------------------------------------------------------------------

#[tokio::test]
async fn patch_applies_single_hunk_with_context_addition_and_deletion() {
    let workspace = fresh_workspace("single-hunk");
    write_file(&workspace, "notes.txt", "alpha\nbeta\ngamma\ndelta\n");

    let tool = PatchTool;
    let ctx = test_ctx(&workspace);
    let result = tool
        .execute(
            &ctx,
            "call-1",
            json!({
                "path": "notes.txt",
                "patch": "@@ -1,3 +1,3 @@\n alpha\n-beta\n+BETA\n gamma\n",
            }),
        )
        .await
        .expect("patch should succeed");

    assert_eq!(result.call_id, "call-1");
    assert!(!result.is_error);
    assert_eq!(result.output, "Successfully applied patch to notes.txt");
    assert_eq!(
        read_file(&workspace, "notes.txt"),
        "alpha\nBETA\ngamma\ndelta\n"
    );
}

// ---------------------------------------------------------------------------
// Multi hunk
// ---------------------------------------------------------------------------

#[tokio::test]
async fn patch_applies_multi_hunk() {
    let workspace = fresh_workspace("multi-hunk");
    write_file(
        &workspace,
        "code.rs",
        "fn main() {\n    let a = 1;\n    let b = 2;\n    let c = 3;\n}\n",
    );

    let tool = PatchTool;
    let ctx = test_ctx(&workspace);
    // The first hunk replaces a line (net line-count change 0). The second
    // hunk addresses the original file, so its position must be shifted by
    // the net change introduced by earlier hunks.
    let result = tool
        .execute(
            &ctx,
            "call-1",
            json!({
                "path": "code.rs",
                "patch": "@@ -1,3 +1,3 @@\n fn main() {\n-    let a = 1;\n+    let a = 10;\n     let b = 2;\n@@ -3,3 +3,3 @@\n     let b = 2;\n-    let c = 3;\n+    let c = 30;\n }\n",
            }),
        )
        .await
        .expect("patch should succeed");

    assert!(!result.is_error);
    assert_eq!(
        read_file(&workspace, "code.rs"),
        "fn main() {\n    let a = 10;\n    let b = 2;\n    let c = 30;\n}\n"
    );
}

#[tokio::test]
async fn patch_applies_deletion_that_shifts_later_hunks() {
    let workspace = fresh_workspace("shifted-hunks");
    write_file(&workspace, "list.txt", "a\nb\nc\nd\ne\n");

    let tool = PatchTool;
    let ctx = test_ctx(&workspace);
    let result = tool
        .execute(
            &ctx,
            "call-1",
            json!({
                "path": "list.txt",
                "patch": "@@ -1,3 +1,2 @@\n a\n-b\n c\n@@ -4,2 +4,1 @@\n d\n-e\n",
            }),
        )
        .await
        .expect("patch should succeed");

    assert!(!result.is_error);
    assert_eq!(read_file(&workspace, "list.txt"), "a\nc\nd\n");
}

// ---------------------------------------------------------------------------
// New file creation
// ---------------------------------------------------------------------------

#[tokio::test]
async fn patch_creates_new_file_via_dev_null() {
    let workspace = fresh_workspace("new-file");
    let path = workspace.join("new.txt");
    assert!(!path.exists());

    let tool = PatchTool;
    let ctx = test_ctx(&workspace);
    let result = tool
        .execute(
            &ctx,
            "call-1",
            json!({
                "path": "new.txt",
                "patch": "--- /dev/null\n+++ b/new.txt\n@@ -0,0 +1,3 @@\n+alpha\n+beta\n+gamma\n",
            }),
        )
        .await
        .expect("patch should succeed");

    assert!(!result.is_error);
    assert_eq!(result.output, "Successfully applied patch to new.txt");
    assert_eq!(read_file(&workspace, "new.txt"), "alpha\nbeta\ngamma");
}

// ---------------------------------------------------------------------------
// Hunk context mismatch
// ---------------------------------------------------------------------------

#[tokio::test]
async fn patch_hunk_context_mismatch_returns_actionable_error() {
    let workspace = fresh_workspace("mismatch");
    write_file(&workspace, "notes.txt", "alpha\nbeta\ngamma\n");

    let tool = PatchTool;
    let ctx = test_ctx(&workspace);
    let result = tool
        .execute(
            &ctx,
            "call-1",
            json!({
                "path": "notes.txt",
                "patch": "@@ -1,3 +1,3 @@\n alpha\n-BETA\n+beta\n gamma\n",
            }),
        )
        .await
        .expect("patch should return a result");

    assert!(result.is_error);
    assert!(result.output.contains("Hunk failed at line"));
    // Nothing was written: the file is left untouched.
    assert_eq!(read_file(&workspace, "notes.txt"), "alpha\nbeta\ngamma\n");
}

#[tokio::test]
async fn patch_nonexistent_file_without_creation_hunk_fails() {
    let workspace = fresh_workspace("nonexistent");
    let path = workspace.join("does-not-exist.txt");
    assert!(!path.exists());

    let tool = PatchTool;
    let ctx = test_ctx(&workspace);
    let result = tool
        .execute(
            &ctx,
            "call-1",
            json!({
                "path": "does-not-exist.txt",
                "patch": "@@ -1,1 +1,1 @@\n-old\n+new\n",
            }),
        )
        .await
        .expect("patch should return a result");

    assert!(result.is_error);
    assert!(result.output.contains("Hunk failed at line"));
    assert!(!path.exists());
}

// ---------------------------------------------------------------------------
// Malformed diff
// ---------------------------------------------------------------------------

#[tokio::test]
async fn patch_diff_with_no_hunks_returns_error() {
    let workspace = fresh_workspace("no-hunks");
    write_file(&workspace, "notes.txt", "alpha\n");

    let tool = PatchTool;
    let ctx = test_ctx(&workspace);
    let result = tool
        .execute(
            &ctx,
            "call-1",
            json!({ "path": "notes.txt", "patch": "this is not a unified diff\n" }),
        )
        .await
        .expect("patch should return a result");

    assert!(result.is_error);
    assert!(result.output.contains("no hunks"));
    assert_eq!(read_file(&workspace, "notes.txt"), "alpha\n");
}

#[tokio::test]
async fn patch_malformed_hunk_header_returns_error() {
    let workspace = fresh_workspace("bad-header");
    write_file(&workspace, "notes.txt", "alpha\n");

    let tool = PatchTool;
    let ctx = test_ctx(&workspace);
    let result = tool
        .execute(
            &ctx,
            "call-1",
            json!({ "path": "notes.txt", "patch": "@@ -1 @@\n alpha\n" }),
        )
        .await
        .expect("patch should return a result");

    assert!(result.is_error);
    assert!(result.output.contains("malformed hunk header"));
    assert_eq!(read_file(&workspace, "notes.txt"), "alpha\n");
}

#[tokio::test]
async fn patch_malformed_body_line_returns_error() {
    let workspace = fresh_workspace("bad-body");
    write_file(&workspace, "notes.txt", "alpha\n");

    let tool = PatchTool;
    let ctx = test_ctx(&workspace);
    let result = tool
        .execute(
            &ctx,
            "call-1",
            json!({
                "path": "notes.txt",
                "patch": "@@ -1,1 +1,1 @@\n alpha\n!bogus line\n",
            }),
        )
        .await
        .expect("patch should return a result");

    assert!(result.is_error);
    assert!(result.output.contains("malformed diff line"));
    assert_eq!(read_file(&workspace, "notes.txt"), "alpha\n");
}

// ---------------------------------------------------------------------------
// Path traversal
// ---------------------------------------------------------------------------

#[tokio::test]
async fn patch_rejects_path_escaping_workspace() {
    let workspace = fresh_workspace("traversal");
    let escaped = workspace.join("..").join("..").join("outside.txt");
    assert!(!escaped.exists());

    let tool = PatchTool;
    let ctx = test_ctx(&workspace);
    let result = tool
        .execute(
            &ctx,
            "call-1",
            json!({
                "path": "../../outside.txt",
                "patch": "@@ -0,0 +1,1 @@\n+x\n",
            }),
        )
        .await
        .expect_err("out-of-workspace patch should request permission");

    assert!(matches!(result, ToolError::PermissionRequired { .. }));
    assert!(!escaped.exists());
}

// ---------------------------------------------------------------------------
// Cancellation
// ---------------------------------------------------------------------------

#[tokio::test]
async fn patch_respects_cancellation() {
    let workspace = fresh_workspace("cancellation");
    write_file(&workspace, "notes.txt", "alpha\nbeta\n");

    let tool = PatchTool;
    let ctx = test_ctx(&workspace);
    ctx.cancel();

    let err = tool
        .execute(
            &ctx,
            "call-1",
            json!({
                "path": "notes.txt",
                "patch": "@@ -1,2 +1,2 @@\n alpha\n-beta\n+BETA\n",
            }),
        )
        .await
        .unwrap_err();
    assert_eq!(err, ToolError::Cancelled);

    // No changes were applied after cancellation.
    assert_eq!(read_file(&workspace, "notes.txt"), "alpha\nbeta\n");
}
