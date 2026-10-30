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
        "Search for a regular expression across files. Relative `path` values start at the active workspace; `~` expands to the current user's home. Access outside the workspace pauses for read permission. Omit `path` to search the workspace root. Returns at most 100 matches by default (maximum 500), clipping lines to 2000 characters and results to 50 KiB. Large lines that exceed the scan window are reported as truncated. Respects .gitignore."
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
                },
                "limit": {
                    "type": "integer",
                    "description": "Maximum matching lines to return (default 100; maximum 500)."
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

#[tokio::test]
async fn grep_caps_results_and_reports_exact_limit_truncation() {
    let workspace = fresh_workspace("limit");
    write_file(&workspace, "many.txt", "match 1\nmatch 2\nmatch 3\n");
    let tool = GrepTool;
    let ctx = test_ctx(&workspace);

    let result = tool
        .execute(
            &ctx,
            "call-limit",
            json!({ "pattern": "match", "limit": 2 }),
        )
        .await
        .expect("grep should succeed");

    assert!(
        result
            .output
            .starts_with("many.txt:1: match 1\nmany.txt:2: match 2")
    );
    assert!(result.output.contains("results truncated"));
    assert!(!result.output.contains("match 3"));
    assert!(result.output.len() <= MAX_OUTPUT_BYTES);
}

#[tokio::test]
async fn grep_clips_huge_matching_line_and_keeps_utf8_valid() {
    let workspace = fresh_workspace("huge-line");
    let line = format!("needle {}", "é".repeat(MAX_SCANNED_LINE_BYTES));
    write_file(&workspace, "huge.txt", &line);
    let tool = GrepTool;
    let ctx = test_ctx(&workspace);

    let result = tool
        .execute(&ctx, "call-huge", json!({ "pattern": "needle" }))
        .await
        .expect("grep should succeed");

    assert!(result.output.contains("huge.txt:1: needle"));
    assert!(result.output.contains("results truncated"));
    assert!(result.output.len() <= MAX_OUTPUT_BYTES);
    assert!(std::str::from_utf8(result.output.as_bytes()).is_ok());
}

#[tokio::test]
async fn grep_reports_when_oversized_line_prefix_has_no_match() {
    let workspace = fresh_workspace("oversized-no-match");
    write_file(
        &workspace,
        "huge.txt",
        &format!("{}needle\n", "x".repeat(MAX_SCANNED_LINE_BYTES)),
    );
    let tool = GrepTool;
    let ctx = test_ctx(&workspace);

    let result = tool
        .execute(&ctx, "call-huge", json!({ "pattern": "needle" }))
        .await
        .expect("grep should succeed");

    assert!(result.output.contains("results are incomplete"));
    assert!(result.output.contains("results truncated"));
}

#[tokio::test]
async fn grep_continues_after_display_clipping_to_later_useful_matches() {
    let workspace = fresh_workspace("display-clipped-then-useful");
    write_file(
        &workspace,
        "matches.txt",
        &format!("match {}\nuseful match\n", "x".repeat(2_001)),
    );
    let tool = GrepTool;
    let ctx = test_ctx(&workspace);

    let result = tool
        .execute(&ctx, "call-clipped", json!({ "pattern": "match" }))
        .await
        .expect("grep should succeed");

    assert!(result.output.contains("matches.txt:1: match"));
    assert!(result.output.contains("matches.txt:2: useful match"));
    assert!(result.output.contains("results truncated"));
    assert!(result.output.len() <= MAX_OUTPUT_BYTES);
}

#[tokio::test]
async fn grep_continues_to_later_files_after_oversized_nonmatching_line() {
    let workspace = fresh_workspace("oversized-before-useful-file");
    write_file(
        &workspace,
        "a-large.txt",
        &format!("{}\n", "x".repeat(MAX_SCANNED_LINE_BYTES + 10)),
    );
    write_file(&workspace, "b-useful.txt", "needle in later file\n");
    let tool = GrepTool;
    let ctx = test_ctx(&workspace);

    let result = tool
        .execute(&ctx, "call-later-file", json!({ "pattern": "needle" }))
        .await
        .expect("grep should succeed");

    assert!(
        result
            .output
            .contains("b-useful.txt:1: needle in later file")
    );
    assert!(result.output.contains("results truncated"));
}

#[tokio::test]
async fn grep_stops_walking_later_files_when_output_budget_is_exhausted() {
    let workspace = fresh_workspace("output-cap");
    for index in 0..40 {
        write_file(
            &workspace,
            &format!("file-{index:02}.txt"),
            &format!("match {}\n", "x".repeat(2_100)),
        );
    }
    // `.env` requests explicit permission if traversal reaches it. It sorts after
    // the matching files, so output-budget exhaustion must stop before opening it.
    write_file(
        &workspace,
        "zz-last/.env",
        "match in protected later file\n",
    );
    let tool = GrepTool;
    let ctx = test_ctx(&workspace);

    let result = tool
        .execute(&ctx, "call-output-cap", json!({ "pattern": "match" }))
        .await
        .expect("grep should stop before visiting the protected later file");

    assert!(result.output.len() <= MAX_OUTPUT_BYTES);
    assert!(result.output.contains("results truncated"));
    assert!(!result.output.contains("zz-last/.env"));
    assert!(!result.output.contains("protected later file"));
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
