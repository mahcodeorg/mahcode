//! Unit tests for the `shell` tool.
//!
//! Lives in a sibling file per the project's mandatory test-separation rule:
//! never at the bottom of `shell.rs`.

use super::*;

use serde_json::json;
use std::path::{Path, PathBuf};
use std::time::Duration;

use mahcode_core::{MessageId, SessionId, ToolContext, ToolError};

// ---------------------------------------------------------------------------
// Fixtures
// ---------------------------------------------------------------------------

/// Fresh workspace directory for a single test.
fn fresh_workspace(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("mahcode-shell-tests-{name}"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create test workspace");
    dir
}

fn test_ctx(workspace: &Path) -> ToolContext {
    ToolContext::new(SessionId::new(), MessageId::new(), workspace.to_path_buf())
}

// ---------------------------------------------------------------------------
// Trait methods
// ---------------------------------------------------------------------------

#[test]
fn shell_tool_name_description_and_schema() {
    let tool = ShellTool;
    assert_eq!(tool.name(), "shell");
    assert_eq!(
        tool.description(),
        "Executes a command in the shell within the workspace directory. Captures stdout and stderr, supports configurable timeouts, and guards against unbounded output."
    );
    assert_eq!(
        tool.parameters_schema(),
        json!({
            "type": "object",
            "properties": {
                "command": {
                    "type": "string",
                    "description": "The shell command to execute."
                },
                "timeout_ms": {
                    "type": "integer",
                    "description": "Timeout in milliseconds before terminating the command. Defaults to 30000 (30 seconds)."
                }
            },
            "required": ["command"]
        })
    );
}

// ---------------------------------------------------------------------------
// Command execution
// ---------------------------------------------------------------------------

#[tokio::test]
async fn shell_executes_simple_command() {
    let workspace = fresh_workspace("simple-command");
    let tool = ShellTool;
    let ctx = test_ctx(&workspace);
    let result = tool
        .execute(&ctx, "call-1", json!({ "command": "echo 'hello world'" }))
        .await
        .expect("shell should succeed");

    assert_eq!(result.call_id, "call-1");
    assert!(!result.is_error);
    assert_eq!(result.output, "hello world\n");
}

#[tokio::test]
async fn shell_runs_in_workspace_directory() {
    let workspace = fresh_workspace("workspace-directory");
    let tool = ShellTool;
    let ctx = test_ctx(&workspace);
    let result = tool
        .execute(&ctx, "call-2", json!({ "command": "pwd" }))
        .await
        .expect("shell should succeed");

    assert!(!result.is_error);
    // `pwd` (via `getcwd`) resolves symlinks, so compare against the
    // canonicalized workspace path.
    let expected = std::fs::canonicalize(&workspace).expect("canonicalize test workspace");
    assert_eq!(PathBuf::from(result.output.trim()), expected);
}

#[tokio::test]
async fn shell_non_zero_exit_code_is_error() {
    let workspace = fresh_workspace("non-zero-exit");
    let tool = ShellTool;
    let ctx = test_ctx(&workspace);
    let result = tool
        .execute(&ctx, "call-3", json!({ "command": "exit 42" }))
        .await
        .expect("shell should return an error result for non-zero exits");

    assert!(result.is_error);
    assert_eq!(result.call_id, "call-3");
    assert!(result.output.contains("42"));
}

#[tokio::test]
async fn shell_captures_stderr() {
    let workspace = fresh_workspace("stderr-capture");
    let tool = ShellTool;
    let ctx = test_ctx(&workspace);
    let result = tool
        .execute(
            &ctx,
            "call-4",
            json!({ "command": "ls /nonexistent_path_xyz" }),
        )
        .await
        .expect("shell should return a result for failing commands");

    assert!(result.is_error);
    assert!(result.output.contains("No such file"));
}

// ---------------------------------------------------------------------------
// Timeouts
// ---------------------------------------------------------------------------

#[tokio::test]
async fn shell_timeout_terminates_command() {
    let workspace = fresh_workspace("timeout");
    let tool = ShellTool;
    let ctx = test_ctx(&workspace);
    let result = tool
        .execute(
            &ctx,
            "call-5",
            json!({ "command": "sleep 10", "timeout_ms": 100 }),
        )
        .await
        .expect("shell should return a result when the command times out");

    assert!(result.is_error);
    assert_eq!(result.output, "Command timed out after 100ms");
}

// ---------------------------------------------------------------------------
// Cancellation
// ---------------------------------------------------------------------------

#[tokio::test]
async fn shell_cancellation_terminates_command() {
    let workspace = fresh_workspace("cancellation");
    let tool = ShellTool;
    let ctx = test_ctx(&workspace);

    let fut = tool.execute(
        &ctx,
        "call-6",
        json!({ "command": "sleep 10", "timeout_ms": 60000 }),
    );

    // Let the command start, then request cancellation while it runs.
    tokio::time::sleep(Duration::from_millis(100)).await;
    ctx.cancel();

    let err = fut.await.unwrap_err();
    assert_eq!(err, ToolError::Cancelled);
}

// ---------------------------------------------------------------------------
// Output truncation
// ---------------------------------------------------------------------------

#[tokio::test]
async fn shell_output_is_truncated_when_too_large() {
    let workspace = fresh_workspace("truncation");
    let tool = ShellTool;
    let ctx = test_ctx(&workspace);
    let result = tool
        .execute(
            &ctx,
            "call-7",
            json!({ "command": "head -c 150000 /dev/zero | tr '\\0' 'x'" }),
        )
        .await
        .expect("shell should succeed");

    assert!(!result.is_error);
    // 100,000 retained bytes plus the "\n... [output truncated]" suffix.
    assert_eq!(result.output.len(), 100_023);
    assert!(result.output.ends_with("\n... [output truncated]"));
}

#[tokio::test]
async fn shell_marks_tool_subprocesses() {
    let workspace = fresh_workspace("tool-process-marker");
    let ctx = test_ctx(&workspace);
    let result = ShellTool
        .execute(&ctx, "call-marker", json!({ "command": "printf %s \"$MAHCODE_TOOL_PROCESS\"" }))
        .await
        .expect("shell should succeed");
    assert_eq!(result.output, "1");
}
