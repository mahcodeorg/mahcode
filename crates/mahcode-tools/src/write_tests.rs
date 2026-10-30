//! Unit tests for the `write` tool.
//!
//! Lives in a sibling file per the project's mandatory test-separation rule:
//! never at the bottom of `write.rs`.

use super::*;

use serde_json::json;
use std::fs;
use std::path::{Path, PathBuf};

use mahcode_core::{MessageId, SessionId, ToolContext, ToolError};

// ---------------------------------------------------------------------------
// Fixtures
// ---------------------------------------------------------------------------

/// Fresh workspace directory for a single test.
fn fresh_workspace(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("mahcode-write-tests-{name}"));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("create test workspace");
    dir
}

fn test_ctx(workspace: &Path) -> ToolContext {
    ToolContext::new(SessionId::new(), MessageId::new(), workspace.to_path_buf())
}

fn read_file(workspace: &Path, rel: &str) -> String {
    fs::read_to_string(workspace.join(rel)).expect("read test fixture file")
}

// ---------------------------------------------------------------------------
// Trait methods
// ---------------------------------------------------------------------------

#[test]
fn write_tool_name_description_and_schema() {
    let tool = WriteTool;
    assert_eq!(tool.name(), "write");
    assert_eq!(
        tool.description(),
        "Write content to a file. Relative paths start at the active workspace; `~` expands to the current user's home. Access outside the workspace pauses for write permission. Automatically creates parent directories and overwrites existing files."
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
                "content": {
                    "type": "string",
                    "description": "The full content to write to the file."
                }
            },
            "required": ["path", "content"]
        })
    );
}

// ---------------------------------------------------------------------------
// File writing
// ---------------------------------------------------------------------------

#[tokio::test]
async fn write_new_file_in_workspace_root() {
    let workspace = fresh_workspace("root-file");
    let tool = WriteTool;
    let ctx = test_ctx(&workspace);

    let result = tool
        .execute(
            &ctx,
            "call-1",
            json!({ "path": "notes.txt", "content": "hello world\n" }),
        )
        .await
        .expect("write should succeed");

    assert_eq!(result.call_id, "call-1");
    assert!(!result.is_error);
    assert_eq!(result.output, "Successfully wrote 12 bytes to notes.txt");
    assert_eq!(read_file(&workspace, "notes.txt"), "hello world\n");
}

#[tokio::test]
async fn write_creates_deeply_nested_parent_directories() {
    let workspace = fresh_workspace("nested-dirs");
    let tool = WriteTool;
    let ctx = test_ctx(&workspace);

    let result = tool
        .execute(
            &ctx,
            "call-2",
            json!({ "path": "a/b/c/deep.txt", "content": "deep\n" }),
        )
        .await
        .expect("write should auto-create parent directories");

    assert!(!result.is_error);
    assert_eq!(read_file(&workspace, "a/b/c/deep.txt"), "deep\n");
}

#[tokio::test]
async fn write_overwrites_existing_file_completely() {
    let workspace = fresh_workspace("overwrite");
    fs::write(workspace.join("notes.txt"), "old content\n").expect("write fixture");

    let tool = WriteTool;
    let ctx = test_ctx(&workspace);

    let result = tool
        .execute(
            &ctx,
            "call-3",
            json!({ "path": "notes.txt", "content": "new content\n" }),
        )
        .await
        .expect("write should succeed");

    assert!(!result.is_error);
    assert_eq!(read_file(&workspace, "notes.txt"), "new content\n");
    // The result reflects the latest content, not the previous file size.
    assert_eq!(result.output, "Successfully wrote 12 bytes to notes.txt");
}

#[tokio::test]
async fn write_absolute_path_outside_workspace_is_rejected() {
    let workspace = fresh_workspace("traversal-absolute");
    let tool = WriteTool;
    let ctx = test_ctx(&workspace);

    let err = tool
        .execute(
            &ctx,
            "call-4",
            json!({ "path": "/etc/passwd", "content": "x\n" }),
        )
        .await
        .unwrap_err();
    assert!(matches!(err, ToolError::PermissionRequired { .. }));
}

#[tokio::test]
async fn write_relative_path_escaping_workspace_is_rejected() {
    let workspace = fresh_workspace("traversal-relative");
    let tool = WriteTool;
    let ctx = test_ctx(&workspace);

    let err = tool
        .execute(
            &ctx,
            "call-5",
            json!({ "path": "../outside.txt", "content": "x\n" }),
        )
        .await
        .unwrap_err();
    assert!(matches!(err, ToolError::PermissionRequired { .. }));

    let escaped = std::env::temp_dir()
        .join("mahcode-write-tests-traversal-relative")
        .join("..")
        .join("outside.txt");
    assert!(!escaped.exists());
}

#[tokio::test]
async fn write_missing_path_is_invalid_arguments() {
    let workspace = fresh_workspace("missing-path");
    let tool = WriteTool;
    let ctx = test_ctx(&workspace);

    let err = tool
        .execute(&ctx, "call-6", json!({ "content": "x\n" }))
        .await
        .unwrap_err();
    assert!(matches!(err, ToolError::InvalidArguments(_)));
}

#[tokio::test]
async fn write_missing_content_is_invalid_arguments() {
    let workspace = fresh_workspace("missing-content");
    let tool = WriteTool;
    let ctx = test_ctx(&workspace);

    let err = tool
        .execute(&ctx, "call-7", json!({ "path": "notes.txt" }))
        .await
        .unwrap_err();
    assert!(matches!(err, ToolError::InvalidArguments(_)));
}

#[tokio::test]
async fn write_respects_cancellation() {
    let workspace = fresh_workspace("cancellation");
    let tool = WriteTool;
    let ctx = test_ctx(&workspace);
    ctx.cancel();

    let err = tool
        .execute(
            &ctx,
            "call-8",
            json!({ "path": "notes.txt", "content": "x\n" }),
        )
        .await
        .unwrap_err();
    assert_eq!(err, ToolError::Cancelled);

    // No file was created after cancellation.
    assert!(!workspace.join("notes.txt").exists());
}
