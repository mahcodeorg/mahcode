//! Unit tests for the `read` tool.
//!
//! Lives in a sibling file per the project's mandatory test-separation rule:
//! never at the bottom of `read.rs`.

use super::*;

use serde_json::json;
use std::fs;
use std::path::{Path, PathBuf};

use mahcode_core::{MessageId, SessionId, ToolContext, ToolError};

// ---------------------------------------------------------------------------
// Fixtures
// ---------------------------------------------------------------------------

/// Fresh workspace directory for a single test. Removed and recreated so
/// stale files from previous runs cannot affect directory-listing assertions.
fn fresh_workspace(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("mahcode-read-tests-{name}"));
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

// ---------------------------------------------------------------------------
// Trait methods
// ---------------------------------------------------------------------------

#[test]
fn read_tool_name_description_and_schema() {
    let tool = ReadTool;
    assert_eq!(tool.name(), "read");
    assert_eq!(
        tool.description(),
        "Read a file or list a directory inside the active workspace. `path` must be workspace-relative (for example `src/main.rs` or `.mc/skills`); absolute paths, `~` home paths, and paths escaping the workspace are not allowed. Do not try to read `~/.codex/...` directly: only files inside the active workspace are available. Use the `skill` tool's list/load actions to discover and read installed skills. File reads return numbered lines and support offset/limit; directory reads list entries."
    );
    assert_eq!(
        tool.parameters_schema(),
        json!({
            "type": "object",
            "properties": {
                "path": {
                    "type": "string",
                    "description": "File or directory path relative to the active workspace root. Examples: `src/main.rs`, `.mc/skills`. Absolute paths (such as `/Users/...`), `~` home paths (such as `~/.codex/...`), and paths using `..` to escape the workspace are not allowed. Use the `skill` tool to discover or load installed skills."
                },
                "offset": {
                    "type": "integer",
                    "description": "The 1-based line number to start reading from (inclusive). Defaults to 1."
                },
                "limit": {
                    "type": "integer",
                    "description": "Maximum number of lines to read. Defaults to 2000."
                }
            },
            "required": ["path"]
        })
    );
}

// ---------------------------------------------------------------------------
// File reading
// ---------------------------------------------------------------------------

#[tokio::test]
async fn read_existing_file_returns_numbered_lines() {
    let workspace = fresh_workspace("existing-file");
    write_file(&workspace, "notes.txt", "line one\nline two\nline three\n");

    let tool = ReadTool;
    let ctx = test_ctx(&workspace);
    let result = tool
        .execute(&ctx, "call-1", json!({ "path": "notes.txt" }))
        .await
        .expect("read should succeed");

    assert_eq!(result.call_id, "call-1");
    assert!(!result.is_error);
    assert_eq!(result.output, "1: line one\n2: line two\n3: line three\n");
}

#[tokio::test]
async fn read_offset_and_limit_paginate_lines() {
    let workspace = fresh_workspace("pagination");
    let content = (1..=10)
        .map(|n| format!("line {n}"))
        .collect::<Vec<_>>()
        .join("\n")
        + "\n";
    write_file(&workspace, "data.txt", &content);

    let tool = ReadTool;
    let ctx = test_ctx(&workspace);
    let result = tool
        .execute(
            &ctx,
            "call-2",
            json!({ "path": "data.txt", "offset": 3, "limit": 4 }),
        )
        .await
        .expect("read should succeed");

    assert_eq!(
        result.output,
        "3: line 3\n4: line 4\n5: line 5\n6: line 6\n"
    );
}

#[tokio::test]
async fn read_defaults_start_at_line_one() {
    let workspace = fresh_workspace("defaults");
    write_file(&workspace, "notes.txt", "first\nsecond\nthird\n");

    let tool = ReadTool;
    let ctx = test_ctx(&workspace);
    let result = tool
        .execute(&ctx, "call-3", json!({ "path": "notes.txt", "limit": 2 }))
        .await
        .expect("read should succeed");

    assert_eq!(result.output, "1: first\n2: second\n");
}

#[tokio::test]
async fn read_offset_beyond_end_returns_empty_output() {
    let workspace = fresh_workspace("beyond-end");
    write_file(&workspace, "notes.txt", "one\ntwo\n");

    let tool = ReadTool;
    let ctx = test_ctx(&workspace);
    let result = tool
        .execute(
            &ctx,
            "call-4",
            json!({ "path": "notes.txt", "offset": 100 }),
        )
        .await
        .expect("read should succeed");

    assert_eq!(result.output, "");
    assert!(!result.is_error);
}

#[tokio::test]
async fn read_relative_path_is_resolved_inside_workspace() {
    let workspace = fresh_workspace("relative");
    write_file(&workspace, "sub/nested.txt", "deep\n");

    let tool = ReadTool;
    let ctx = test_ctx(&workspace);
    let result = tool
        .execute(&ctx, "call-5", json!({ "path": "sub/nested.txt" }))
        .await
        .expect("read should succeed");

    assert_eq!(result.output, "1: deep\n");
}

// ---------------------------------------------------------------------------
// Directory listing
// ---------------------------------------------------------------------------

#[tokio::test]
async fn read_directory_returns_sorted_listing_with_dir_indicators() {
    let workspace = fresh_workspace("directory");
    write_file(&workspace, "zeta.txt", "");
    write_file(&workspace, "alpha.txt", "");
    fs::create_dir_all(workspace.join("sub")).expect("create subdir");

    let tool = ReadTool;
    let ctx = test_ctx(&workspace);
    let result = tool
        .execute(&ctx, "call-6", json!({ "path": "." }))
        .await
        .expect("read should succeed");

    assert!(!result.is_error);
    assert_eq!(result.output, "alpha.txt\nsub[dir]\nzeta.txt\n");
}

// ---------------------------------------------------------------------------
// Error cases
// ---------------------------------------------------------------------------

#[tokio::test]
async fn read_nonexistent_file_returns_error_result() {
    let workspace = fresh_workspace("missing-file");
    let tool = ReadTool;
    let ctx = test_ctx(&workspace);
    let result = tool
        .execute(&ctx, "call-7", json!({ "path": "nope.txt" }))
        .await
        .expect("read of missing file should return an error result, not fail");

    assert!(result.is_error);
    assert_eq!(result.call_id, "call-7");
    assert!(result.output.contains("not found"));
}

#[tokio::test]
async fn read_path_outside_workspace_is_rejected() {
    let workspace = fresh_workspace("traversal");
    let tool = ReadTool;
    let ctx = test_ctx(&workspace);

    // Absolute path outside the workspace.
    let err = tool
        .execute(&ctx, "call-8", json!({ "path": "/etc/passwd" }))
        .await
        .unwrap_err();
    assert!(matches!(err, ToolError::InvalidArguments(_)));

    // Relative path escaping the workspace.
    let err = tool
        .execute(&ctx, "call-9", json!({ "path": "../outside.txt" }))
        .await
        .unwrap_err();
    assert!(matches!(err, ToolError::InvalidArguments(_)));
}

#[tokio::test]
async fn read_missing_path_is_invalid_arguments() {
    let workspace = fresh_workspace("missing-param");
    let tool = ReadTool;
    let ctx = test_ctx(&workspace);

    let err = tool
        .execute(&ctx, "call-10", json!({ "offset": 1 }))
        .await
        .unwrap_err();
    assert!(matches!(err, ToolError::InvalidArguments(_)));
}

// ---------------------------------------------------------------------------
// Cancellation
// ---------------------------------------------------------------------------

#[tokio::test]
async fn read_respects_cancellation() {
    let workspace = fresh_workspace("cancellation");
    write_file(&workspace, "notes.txt", "line one\n");

    let tool = ReadTool;
    let ctx = test_ctx(&workspace);
    ctx.cancel();

    let err = tool
        .execute(&ctx, "call-11", json!({ "path": "notes.txt" }))
        .await
        .unwrap_err();
    assert_eq!(err, ToolError::Cancelled);
}
