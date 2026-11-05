//! Unit tests for the `glob` tool.
//!
//! Lives in a sibling file per the project's mandatory test-separation rule:
//! never at the bottom of `glob.rs`.

use super::*;
use serde_json::json;
use std::path::{Path, PathBuf};

use mahcode_core::{MessageId, SessionId, ToolContext, ToolError};

// ---------------------------------------------------------------------------
// Fixtures
// ---------------------------------------------------------------------------

/// Fresh workspace directory for a single test.
fn fresh_workspace(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("mahcode-glob-tests-{name}"));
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
fn glob_tool_name_description_and_schema() {
    let tool = GlobTool;
    assert_eq!(tool.name(), "glob");
    assert_eq!(
        tool.description(),
        "Find files matching a glob pattern. Relative `path` values start at the active workspace; `~` expands to the current user's home. Access outside the workspace pauses for read permission. Omit `path` to search the workspace root. Use the `skill` tool's list/load actions for installed skills. Returns matching paths alphabetically and respects .gitignore except for the .mc configuration directory."
    );
    assert_eq!(
        tool.parameters_schema(),
        json!({
            "type": "object",
            "properties": {
                "pattern": {
                    "type": "string",
                    "description": "The glob pattern to search for (e.g. '**/*.rs', 'src/**/*.ts')."
                },
                "path": {
                    "type": "string",
                    "description": "Optional directory to search. Relative paths start at the workspace root (examples: `src`, `.mc/skills`); omit to search the workspace root. Absolute and `~` paths outside the workspace pause for read permission. Use the `skill` tool to find or load installed skills."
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
async fn glob_matches_files_by_extension() {
    let workspace = fresh_workspace("extension");
    write_file(&workspace, "foo.rs", "fn main() {}\n");
    write_file(&workspace, "bar.ts", "console.log('hi');\n");
    write_file(&workspace, "baz.rs", "fn helper() {}\n");

    let tool = GlobTool;
    let ctx = test_ctx(&workspace);
    let result = tool
        .execute(&ctx, "call-1", json!({ "pattern": "**/*.rs" }))
        .await
        .expect("glob should succeed");

    assert!(!result.is_error);
    assert_eq!(result.output, "baz.rs\nfoo.rs");
}

#[tokio::test]
async fn glob_recursive_double_star_matches_nested_files() {
    let workspace = fresh_workspace("recursive");
    write_file(&workspace, "a.rs", "a\n");
    write_file(&workspace, "src/b.rs", "b\n");
    write_file(&workspace, "src/deep/c.rs", "c\n");
    write_file(&workspace, "src/deep/d.ts", "d\n");

    let tool = GlobTool;
    let ctx = test_ctx(&workspace);
    let result = tool
        .execute(&ctx, "call-1", json!({ "pattern": "**/*.rs" }))
        .await
        .expect("glob should succeed");

    assert_eq!(result.output, "a.rs\nsrc/b.rs\nsrc/deep/c.rs");
}

#[tokio::test]
async fn glob_path_restricts_search_root() {
    let workspace = fresh_workspace("path-param");
    write_file(&workspace, "top.rs", "top\n");
    write_file(&workspace, "sub/a.rs", "a\n");
    write_file(&workspace, "sub/b.rs", "b\n");
    write_file(&workspace, "other/c.rs", "c\n");

    let tool = GlobTool;
    let ctx = test_ctx(&workspace);
    let result = tool
        .execute(
            &ctx,
            "call-1",
            json!({ "pattern": "**/*.rs", "path": "sub" }),
        )
        .await
        .expect("glob should succeed");

    assert_eq!(result.output, "sub/a.rs\nsub/b.rs");
}

// ---------------------------------------------------------------------------
// .gitignore
// ---------------------------------------------------------------------------

#[tokio::test]
async fn glob_respects_gitignore() {
    let workspace = fresh_workspace("gitignore");
    write_file(&workspace, "kept.txt", "kept\n");
    write_file(&workspace, "ignored.log", "junk\n");
    std::fs::write(workspace.join(".gitignore"), "*.log\n").expect("write .gitignore");

    let tool = GlobTool;
    let ctx = test_ctx(&workspace);
    let result = tool
        .execute(&ctx, "call-1", json!({ "pattern": "**/*" }))
        .await
        .expect("glob should succeed");

    let lines: Vec<&str> = result.output.lines().collect();
    assert!(
        lines.contains(&"kept.txt"),
        "kept.txt should be listed: {lines:?}"
    );
    assert!(
        !lines.iter().any(|line| line.ends_with("ignored.log")),
        "ignored.log must be excluded by .gitignore: {lines:?}"
    );
}

#[tokio::test]
async fn glob_includes_mc_configuration_but_keeps_other_hidden_and_ignored_files_out() {
    let workspace = fresh_workspace("mc-hidden-ignored");
    write_file(&workspace, ".mc/compact.md", "compaction config\n");
    write_file(&workspace, ".mc/skills/review.md", "skill config\n");
    write_file(&workspace, ".secret/token", "private\n");
    write_file(&workspace, "ignored.log", "junk\n");
    write_file(&workspace, "kept.rs", "fn main() {}\n");
    std::fs::write(workspace.join(".gitignore"), "/.mc/\n*.log\n").expect("write .gitignore");

    let tool = GlobTool;
    let ctx = test_ctx(&workspace);
    let exact = tool
        .execute(&ctx, "call-exact", json!({ "pattern": ".mc/compact.md" }))
        .await
        .expect("glob should find .mc files");
    assert_eq!(exact.output, ".mc/compact.md");

    let broad = tool
        .execute(&ctx, "call-broad", json!({ "pattern": "**/*" }))
        .await
        .expect("broad glob should succeed");
    let lines: Vec<&str> = broad.output.lines().collect();
    assert!(lines.contains(&".mc/compact.md"), "matches: {lines:?}");
    assert!(
        lines.contains(&".mc/skills/review.md"),
        "matches: {lines:?}"
    );
    assert!(lines.contains(&"kept.rs"), "matches: {lines:?}");
    assert!(!lines.contains(&".secret/token"), "matches: {lines:?}");
    assert!(!lines.contains(&"ignored.log"), "matches: {lines:?}");

    let scoped = tool
        .execute(
            &ctx,
            "call-scoped",
            json!({ "pattern": "**/*", "path": ".mc/skills" }),
        )
        .await
        .expect("scoped glob should succeed");
    assert_eq!(scoped.output, ".mc/skills/review.md");
}

// ---------------------------------------------------------------------------
// Empty results
// ---------------------------------------------------------------------------

#[tokio::test]
async fn glob_no_matches_returns_message() {
    let workspace = fresh_workspace("no-matches");
    write_file(&workspace, "foo.rs", "fn main() {}\n");

    let tool = GlobTool;
    let ctx = test_ctx(&workspace);
    let result = tool
        .execute(&ctx, "call-1", json!({ "pattern": "**/*.ts" }))
        .await
        .expect("glob should succeed");

    assert!(!result.is_error);
    assert_eq!(result.output, "No files matched pattern");
}

// ---------------------------------------------------------------------------
// Path safety
// ---------------------------------------------------------------------------

#[tokio::test]
async fn glob_path_escape_outside_workspace_is_rejected() {
    let workspace = fresh_workspace("escape");
    write_file(&workspace, "foo.rs", "fn main() {}\n");
    let tool = GlobTool;
    let ctx = test_ctx(&workspace);

    let result = tool
        .execute(&ctx, "call-1", json!({ "pattern": "*", "path": "../.." }))
        .await;
    assert!(
        matches!(result, Err(ToolError::PermissionRequired { .. })),
        "escaping path must request permission: {result:?}"
    );

    let result = tool
        .execute(&ctx, "call-2", json!({ "pattern": "*", "path": "/etc" }))
        .await;
    assert!(
        matches!(result, Err(ToolError::PermissionRequired { .. })),
        "absolute path must request permission: {result:?}"
    );
}

// ---------------------------------------------------------------------------
// Cancellation
// ---------------------------------------------------------------------------

#[tokio::test]
async fn glob_honours_cancellation() {
    let workspace = fresh_workspace("cancel");
    write_file(&workspace, "foo.rs", "fn main() {}\n");
    let tool = GlobTool;
    let ctx = test_ctx(&workspace);
    ctx.cancel();

    let result = tool
        .execute(&ctx, "call-1", json!({ "pattern": "**/*.rs" }))
        .await;
    assert_eq!(result, Err(ToolError::Cancelled));
}
