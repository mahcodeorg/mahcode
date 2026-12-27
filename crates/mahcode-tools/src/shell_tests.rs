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
    let description = tool.description();
    for needle in [
        "timeout_ms",
        "background: true",
        "process_output",
        "process_kill",
        "not killed",
    ] {
        assert!(description.contains(needle), "description lacks {needle}");
    }
    let schema = tool.parameters_schema();
    assert_eq!(schema["required"], json!(["command"]));
    let properties = schema["properties"].as_object().expect("properties");
    let mut keys: Vec<_> = properties.keys().cloned().collect();
    keys.sort();
    assert_eq!(keys, ["background", "command", "description", "timeout_ms"]);
    assert_eq!(properties["timeout_ms"]["type"], "integer");
    assert_eq!(properties["background"]["type"], "boolean");
    assert!(
        properties["timeout_ms"]["description"]
            .as_str()
            .unwrap()
            .contains("120000")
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

// Git Bash reports `/c/...` paths; `windows_tests` covers it there.
#[cfg(unix)]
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
        .execute(
            &ctx,
            "call-marker",
            json!({ "command": "printf %s \"$MAHCODE_TOOL_PROCESS\"" }),
        )
        .await
        .expect("shell should succeed");
    assert_eq!(result.output, "1");
}

// ---------------------------------------------------------------------------
// Process-group termination (descendants must not outlive the tool call)
// ---------------------------------------------------------------------------

/// Backgrounds a long `sleep` grandchild, records its pid, then waits on it.
#[cfg(unix)]
const GRANDCHILD_CMD: &str = "sleep 30 & echo $! > pid.tmp && mv pid.tmp pid; wait";

/// Polls until the workspace `pid` file holds a pid.
#[cfg(unix)]
async fn wait_for_pid_file(workspace: &Path) -> i32 {
    let path = workspace.join("pid");
    for _ in 0..200 {
        if let Ok(text) = std::fs::read_to_string(&path)
            && let Ok(pid) = text.trim().parse::<i32>()
        {
            return pid;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("grandchild pid file was never written");
}

/// Whether `pid` still exists (zombies count until reaped by their parent).
#[cfg(unix)]
fn pid_alive(pid: i32) -> bool {
    // SAFETY: signal 0 performs only an existence/permission check.
    unsafe { libc::kill(pid, 0) == 0 }
}

/// Asserts `pid` disappears within ~1 s.
#[cfg(unix)]
async fn assert_pid_gone(pid: i32) {
    for _ in 0..100 {
        if !pid_alive(pid) {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    // Clean up before failing so a regression does not leak a 30 s sleep.
    unsafe {
        libc::kill(pid, libc::SIGKILL);
    }
    panic!("grandchild {pid} survived shell termination");
}

#[cfg(unix)]
#[tokio::test]
async fn shell_dropping_future_kills_process_group() {
    let workspace = fresh_workspace("drop-kills-group");
    let ctx = test_ctx(&workspace);
    let fut = ShellTool.execute(
        &ctx,
        "call-drop",
        json!({ "command": GRANDCHILD_CMD, "timeout_ms": 60000 }),
    );
    // Emulates the runner's select! dropping the tool future on cancel.
    let outcome = tokio::time::timeout(Duration::from_millis(300), async {
        tokio::join!(fut, wait_for_pid_file(&workspace))
    })
    .await;
    assert!(outcome.is_err(), "command should still be running");

    let pid = wait_for_pid_file(&workspace).await;
    assert_pid_gone(pid).await;
}

#[cfg(unix)]
#[tokio::test]
async fn shell_cancellation_kills_grandchild() {
    let workspace = fresh_workspace("cancel-kills-grandchild");
    let ctx = test_ctx(&workspace);
    let fut = ShellTool.execute(
        &ctx,
        "call-cancel-gc",
        json!({ "command": GRANDCHILD_CMD, "timeout_ms": 60000 }),
    );
    let canceller = async {
        let pid = wait_for_pid_file(&workspace).await;
        ctx.cancel();
        pid
    };
    let (result, pid) = tokio::time::timeout(Duration::from_secs(5), async {
        tokio::join!(fut, canceller)
    })
    .await
    .expect("cancelled command must return promptly");

    assert_eq!(result.unwrap_err(), ToolError::Cancelled);
    assert_pid_gone(pid).await;
}

#[cfg(unix)]
#[tokio::test]
async fn shell_timeout_kills_grandchild() {
    let workspace = fresh_workspace("timeout-kills-grandchild");
    let ctx = test_ctx(&workspace);
    let result = tokio::time::timeout(
        Duration::from_secs(5),
        ShellTool.execute(
            &ctx,
            "call-timeout-gc",
            json!({ "command": GRANDCHILD_CMD, "timeout_ms": 300 }),
        ),
    )
    .await
    .expect("timed-out command must return promptly")
    .expect("timeout yields a tool result");

    assert!(result.is_error);
    assert_eq!(result.output, "Command timed out after 300ms");
    let pid = wait_for_pid_file(&workspace).await;
    assert_pid_gone(pid).await;
}

#[tokio::test]
async fn shell_normal_command_captures_output_with_process_group() {
    let workspace = fresh_workspace("normal-with-group");
    let ctx = test_ctx(&workspace);
    let result = ShellTool
        .execute(
            &ctx,
            "call-normal",
            json!({ "command": "echo one; sleep 0.05; echo two >&2; true" }),
        )
        .await
        .expect("shell should succeed");
    assert!(!result.is_error);
    assert_eq!(result.output, "one\ntwo\n");
}

struct RecordingShellPermission {
    decision: mahcode_core::tool::PermissionDecision,
    requests: std::sync::Mutex<Vec<mahcode_core::tool::PermissionRequest>>,
}

impl mahcode_core::tool::ToolPermissionService for RecordingShellPermission {
    fn request_permission<'a>(
        &'a self,
        request: mahcode_core::tool::PermissionRequest,
        _cancel: std::sync::Arc<std::sync::atomic::AtomicBool>,
    ) -> mahcode_core::tool::BoxFuture<'a, Result<mahcode_core::tool::PermissionDecision, mahcode_core::tool::ToolError>> {
        self.requests.lock().unwrap().push(request);
        let decision = self.decision;
        Box::pin(async move { Ok(decision) })
    }
}

#[tokio::test]
async fn shell_asks_in_accept_edits_and_not_in_full_access() {
    let workspace = fresh_workspace("perm-modes");
    let allow_svc = std::sync::Arc::new(RecordingShellPermission {
        decision: mahcode_core::tool::PermissionDecision::AllowOnce,
        requests: std::sync::Mutex::new(Vec::new()),
    });

    // full-access does not prompt.
    let full_ctx = test_ctx(&workspace)
        .with_permission_service(allow_svc.clone())
        .with_permission_mode(mahcode_core::PermissionMode::FullAccess);
    let res = ShellTool
        .execute(&full_ctx, "c1", json!({ "command": "echo hi" }))
        .await
        .expect("full-access succeeds");
    assert_eq!(res.output, "hi\n");
    assert!(allow_svc.requests.lock().unwrap().is_empty());

    // accept-edits prompts with PermissionCapability::Shell and detail.
    let accept_ctx = test_ctx(&workspace)
        .with_permission_service(allow_svc.clone())
        .with_permission_mode(mahcode_core::PermissionMode::AcceptEdits);
    let res = ShellTool
        .execute(&accept_ctx, "c2", json!({ "command": "echo hi" }))
        .await
        .expect("accept-edits succeeds when allowed");
    assert_eq!(res.output, "hi\n");
    {
        let reqs = allow_svc.requests.lock().unwrap();
        assert_eq!(reqs.len(), 1);
        assert_eq!(reqs[0].capability, mahcode_core::PermissionCapability::Shell);
        assert_eq!(reqs[0].detail.as_deref(), Some("echo hi"));
    }

    // Deny blocks execution.
    let deny_svc = std::sync::Arc::new(RecordingShellPermission {
        decision: mahcode_core::tool::PermissionDecision::Deny,
        requests: std::sync::Mutex::new(Vec::new()),
    });
    let deny_ctx = test_ctx(&workspace)
        .with_permission_service(deny_svc)
        .with_permission_mode(mahcode_core::PermissionMode::AcceptEdits);
    let err = ShellTool
        .execute(&deny_ctx, "c3", json!({ "command": "echo nope" }))
        .await
        .unwrap_err();
    assert!(matches!(err, mahcode_core::tool::ToolError::PermissionDenied { .. }));
}

#[tokio::test]
async fn shell_denies_without_permission_service_in_ask_and_accept_edits() {
    let workspace = fresh_workspace("no-service-deny");
    for mode in [
        mahcode_core::PermissionMode::Ask,
        mahcode_core::PermissionMode::AcceptEdits,
    ] {
        let ctx = test_ctx(&workspace).with_permission_mode(mode);
        let err = ShellTool
            .execute(&ctx, "c-no-svc", json!({ "command": "echo hi" }))
            .await
            .unwrap_err();
        match err {
            mahcode_core::tool::ToolError::PermissionDenied { canonical_path, .. } => {
                assert!(
                    canonical_path.contains("no approval channel available"),
                    "unexpected message: {canonical_path}"
                );
            }
            other => panic!("expected PermissionDenied, got {other:?}"),
        }
    }
}

#[cfg(unix)]
#[tokio::test]
async fn shell_cancellation_escalates_when_sigterm_is_ignored() {
    let workspace = fresh_workspace("cancel-ignored-term");
    let ctx = test_ctx(&workspace);
    // Ignored signals are inherited, so the grandchild ignores SIGTERM too.
    let command = format!("trap '' TERM; {GRANDCHILD_CMD}");
    let fut = ShellTool.execute(
        &ctx,
        "call-ignored-term",
        json!({ "command": command, "timeout_ms": 60000 }),
    );
    let canceller = async {
        let pid = wait_for_pid_file(&workspace).await;
        ctx.cancel();
        pid
    };
    let (result, pid) = tokio::time::timeout(Duration::from_secs(10), async {
        tokio::join!(fut, canceller)
    })
    .await
    .expect("cancelled command must return after the grace period");

    assert_eq!(result.unwrap_err(), ToolError::Cancelled);
    assert_pid_gone(pid).await;
}
