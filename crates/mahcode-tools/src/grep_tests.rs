//! Unit tests for the `grep` tool.
//!
//! Lives in a sibling file per the project's mandatory test-separation rule:
//! never at the bottom of `grep.rs`.

use super::*;
use serde_json::json;
use std::path::{Path, PathBuf};

use mahcode_core::{MessageId, SessionId, ToolContext, ToolError};

// ---------------------------------------------------------------------------
// Fixtures
// ---------------------------------------------------------------------------

/// Fresh workspace directory for a single test.
fn fresh_workspace(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("mahcode-grep-tests-{name}"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create test workspace");
    dir
}

fn test_ctx(workspace: &Path) -> ToolContext {
    ToolContext::new(SessionId::new(), MessageId::new(), workspace.to_path_buf())
}

fn write_file(workspace: &Path, rel: &str, contents: &str) {
    let path = workspace.join(rel);
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    std::fs::write(path, contents).expect("write test file");
}

// ---------------------------------------------------------------------------
// Trait methods
// ---------------------------------------------------------------------------

#[test]
fn grep_tool_name_description_and_schema() {
    let tool = GrepTool;
    assert_eq!(tool.name(), "grep");
    assert_eq!(
        tool.description(),
        "Search for a regular expression across files. Relative `path` values start at the active workspace; `~` expands to the current user's home. Access outside the workspace pauses for read permission. Omit `path` to search the workspace root. Returns matching lines with paths and line numbers, respecting .gitignore."
    );
    assert_eq!(
        tool.parameters_schema(),
        json!({
            "type": "object",
            "properties": {
                "pattern": {
                    "type": "string",
                    "description": "The regular expression pattern to search for."
                },
                "path": {
                    "type": "string",
                    "description": "Optional directory or file to search. Relative paths start at the workspace root; omit to search the workspace root. Absolute and `~` paths outside it pause for read permission."
                },
                "include": {
                    "type": "string",
                    "description": "File pattern filter to include (e.g. '*.rs', '*.{ts,tsx}')."
                }
            },
            "required": ["pattern"]
        })
    );
}

// ---------------------------------------------------------------------------
// Matching
// ---------------------------------------------------------------------------

#[tokio::test]
async fn grep_finds_matching_lines_with_line_numbers() {
    let workspace = fresh_workspace("basic");
    write_file(&workspace, "a.txt", "alpha\nbeta\ngamma delta\nbeta\n");

    let tool = GrepTool;
    let ctx = test_ctx(&workspace);
    let result = tool
        .execute(&ctx, "call-1", json!({ "pattern": "beta" }))
        .await
        .expect("grep should succeed");

    assert!(!result.is_error);
    assert_eq!(result.output, "a.txt:2: beta\na.txt:4: beta");
}

#[tokio::test]
async fn grep_supports_regular_expressions() {
    let workspace = fresh_workspace("regex");
    write_file(
        &workspace,
        "log.txt",
        "error: timeout\nwarn: retrying\nerror: not found\n",
    );

    let tool = GrepTool;
    let ctx = test_ctx(&workspace);
    let result = tool
        .execute(&ctx, "call-1", json!({ "pattern": r"error: \w+" }))
        .await
        .expect("grep should succeed");

    assert_eq!(
        result.output,
        "log.txt:1: error: timeout\nlog.txt:3: error: not found"
    );
}

#[tokio::test]
async fn grep_include_filter_limits_file_types() {
    let workspace = fresh_workspace("include");
    write_file(&workspace, "a.rs", "TODO: finish this\n");
    write_file(&workspace, "b.txt", "TODO: finish that\n");

    let tool = GrepTool;
    let ctx = test_ctx(&workspace);
    let result = tool
        .execute(
            &ctx,
            "call-1",
            json!({ "pattern": "TODO", "include": "*.rs" }),
        )
        .await
        .expect("grep should succeed");

    assert_eq!(result.output, "a.rs:1: TODO: finish this");
}

#[tokio::test]
async fn grep_can_search_a_single_file() {
    let workspace = fresh_workspace("single-file");
    write_file(&workspace, "notes.md", "first line\nsecond line\n");
    write_file(&workspace, "other.md", "unrelated\n");

    let tool = GrepTool;
    let ctx = test_ctx(&workspace);
    let result = tool
        .execute(
            &ctx,
            "call-1",
            json!({ "pattern": "second", "path": "notes.md" }),
        )
        .await
        .expect("grep should succeed");

    assert_eq!(result.output, "notes.md:2: second line");
}

// ---------------------------------------------------------------------------
// .gitignore
// ---------------------------------------------------------------------------

#[tokio::test]
async fn grep_respects_gitignore() {
    let workspace = fresh_workspace("gitignore");
    write_file(&workspace, "kept.txt", "secret\n");
    write_file(&workspace, "ignored.log", "secret\n");
    std::fs::write(workspace.join(".gitignore"), "*.log\n").expect("write .gitignore");

    let tool = GrepTool;
    let ctx = test_ctx(&workspace);
    let result = tool
        .execute(&ctx, "call-1", json!({ "pattern": "secret" }))
        .await
        .expect("grep should succeed");

    assert_eq!(result.output, "kept.txt:1: secret");
}

// ---------------------------------------------------------------------------
// Empty results
// ---------------------------------------------------------------------------

#[tokio::test]
async fn grep_no_matches_returns_message() {
    let workspace = fresh_workspace("no-matches");
    write_file(&workspace, "foo.txt", "hello world\n");

    let tool = GrepTool;
    let ctx = test_ctx(&workspace);
    let result = tool
        .execute(&ctx, "call-1", json!({ "pattern": "zzznotpresent" }))
        .await
        .expect("grep should succeed");

    assert!(!result.is_error);
    assert_eq!(result.output, "No matches found for pattern");
}

// ---------------------------------------------------------------------------
// Error handling
// ---------------------------------------------------------------------------

#[tokio::test]
async fn grep_invalid_regex_is_an_error() {
    let workspace = fresh_workspace("invalid-regex");
    write_file(&workspace, "foo.txt", "hello\n");

    let tool = GrepTool;
    let ctx = test_ctx(&workspace);
    let result = tool
        .execute(&ctx, "call-1", json!({ "pattern": "(unclosed" }))
        .await;

    assert!(
        matches!(result, Err(ToolError::InvalidArguments(_))),
        "invalid regex must be an error: {result:?}"
    );
}

#[tokio::test]
async fn grep_path_escape_outside_workspace_is_rejected() {
    let workspace = fresh_workspace("escape");
    write_file(&workspace, "foo.txt", "hello\n");
    let tool = GrepTool;
    let ctx = test_ctx(&workspace);

    let result = tool
        .execute(
            &ctx,
            "call-1",
            json!({ "pattern": "hello", "path": "../.." }),
        )
        .await;
    assert!(
        matches!(result, Err(ToolError::PermissionRequired { .. })),
        "escaping path must request permission: {result:?}"
    );
}

// ---------------------------------------------------------------------------
// Cancellation
// ---------------------------------------------------------------------------

#[tokio::test]
async fn grep_honours_cancellation() {
    let workspace = fresh_workspace("cancel");
    write_file(&workspace, "foo.txt", "hello\n");
    let tool = GrepTool;
    let ctx = test_ctx(&workspace);
    ctx.cancel();

    let result = tool
        .execute(&ctx, "call-1", json!({ "pattern": "hello" }))
        .await;
    assert_eq!(result, Err(ToolError::Cancelled));
}
