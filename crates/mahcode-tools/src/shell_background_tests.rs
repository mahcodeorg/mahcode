//! Tests for shell promotion, `background: true` and leftover tracking.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use serde_json::json;

use mahcode_core::tool::AsyncTool;
use mahcode_core::{MessageId, ProcessHost, ProcessStatus, SessionId, ToolContext, ToolError};

use crate::ShellTool;
use crate::test_host::FakeHost;

fn workspace(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("mahcode-shell-bg-tests-{name}"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create test workspace");
    dir
}

fn ctx_with(host: &Arc<FakeHost>, name: &str) -> ToolContext {
    ToolContext::new(SessionId::new(), MessageId::new(), workspace(name))
        .with_process_host(Arc::clone(host) as Arc<dyn ProcessHost>)
}

fn only_process(host: &FakeHost) -> mahcode_core::BackgroundProcess {
    let all = host.all();
    assert_eq!(all.len(), 1, "expected one process, got {all:?}");
    all.into_iter().next().unwrap()
}

#[tokio::test]
async fn foreground_timeout_promotes_and_keeps_pumping_output() {
    let host = FakeHost::shared();
    let ctx = ctx_with(&host, "promote");
    let command = "echo first; sleep 0.5; echo second; exit 4";
    let result = ShellTool
        .execute(
            &ctx,
            "call-promote",
            json!({ "command": command, "timeout_ms": 200 }),
        )
        .await
        .expect("promotion yields a result");

    assert!(!result.is_error, "{}", result.output);
    let process = only_process(&host);
    assert!(
        result
            .output
            .starts_with("Command still running after 0s — moved to background process ")
    );
    assert!(result.output.contains(&process.id));
    assert!(result.output.contains("first"));
    assert!(result.output.contains("process_output"));
    assert!(result.output.contains("may stop if the daemon restarts"));
    assert!(result.output.contains("background: true"));
    assert!(process.is_running());
    assert_eq!(process.command, command);
    assert_eq!(process.tool_call_id.as_deref(), Some("call-promote"));
    assert_eq!(process.session_id, ctx.session_id);
    assert!(process.pid.is_some());

    // Turn cancellation after promotion must not affect the process.
    ctx.cancel();
    let finished = host
        .wait_finished(&process.id, Duration::from_secs(5))
        .await
        .expect("promoted process finishes");
    assert_eq!(finished.status, ProcessStatus::Exited);
    assert_eq!(finished.exit_code, Some(4));
    assert_eq!(host.log(&process.id), "first\nsecond\n");
    assert!(
        !host.was_reported(&process.id),
        "promoted exits must wake the session"
    );
}

#[tokio::test]
async fn background_returns_quickly_and_records_exit_code() {
    let host = FakeHost::shared();
    let ctx = ctx_with(&host, "background-running");
    let started = std::time::Instant::now();
    let result = ShellTool
        .execute(
            &ctx,
            "call-bg",
            json!({ "command": "echo hello; sleep 1.5; exit 3", "background": true, "description": "demo" }),
        )
        .await
        .expect("background start yields a result");
    assert!(started.elapsed() < Duration::from_millis(1400));

    let process = only_process(&host);
    assert!(!result.is_error);
    assert!(result.output.starts_with(&format!(
        "Started background process {} (demo), pid ",
        process.id
    )));
    assert!(result.output.contains("It is still running."));
    assert!(result.output.contains("hello"));
    // Output goes straight to the log file, followed by the host watcher.
    assert!(host.watched.lock().unwrap().contains(&process.id));
    assert_eq!(host.log(&process.id), "hello\n");
    assert_eq!(process.log_path, host.log_path_for(&process.id));

    let finished = host
        .wait_finished(&process.id, Duration::from_secs(5))
        .await
        .expect("background process finishes");
    assert_eq!(finished.status, ProcessStatus::Exited);
    assert_eq!(finished.exit_code, Some(3));
    assert!(!host.was_reported(&process.id));
}

#[tokio::test]
async fn background_quick_exit_is_reported_inline_without_wake() {
    let host = FakeHost::shared();
    let ctx = ctx_with(&host, "background-quick");
    let result = ShellTool
        .execute(
            &ctx,
            "call-quick",
            json!({ "command": "echo done; exit 2", "background": true }),
        )
        .await
        .expect("background start yields a result");

    let process = only_process(&host);
    assert!(result.is_error);
    assert!(
        result.output.contains("already exited with code 2"),
        "{}",
        result.output
    );
    assert!(result.output.contains("done"));
    assert!(host.was_reported(&process.id));
    let finished = host
        .wait_finished(&process.id, Duration::from_secs(2))
        .await
        .expect("finish recorded");
    assert_eq!(finished.exit_code, Some(2));
}

#[tokio::test]
async fn background_without_host_is_rejected() {
    let ctx = ToolContext::new(SessionId::new(), MessageId::new(), workspace("bg-no-host"));
    let error = ShellTool
        .execute(
            &ctx,
            "call",
            json!({ "command": "true", "background": true }),
        )
        .await
        .unwrap_err();
    assert!(matches!(error, ToolError::InvalidArguments(message) if message.contains("daemon")));
}

#[tokio::test]
async fn timeout_without_host_still_kills() {
    let ctx = ToolContext::new(
        SessionId::new(),
        MessageId::new(),
        workspace("no-host-timeout"),
    );
    let started = std::time::Instant::now();
    let result = ShellTool
        .execute(
            &ctx,
            "call",
            json!({ "command": "sleep 10", "timeout_ms": 200 }),
        )
        .await
        .expect("timeout result");
    assert!(result.is_error);
    assert_eq!(result.output, "Command timed out after 200ms");
    assert!(started.elapsed() < Duration::from_secs(3));
}

#[tokio::test]
async fn leftover_holding_pipes_is_registered_and_killable() {
    let host = FakeHost::shared();
    let ctx = ctx_with(&host, "leftover-pipes");
    let result = ShellTool
        .execute(
            &ctx,
            "call-left",
            json!({ "command": "sleep 5 & echo hi", "timeout_ms": 3000 }),
        )
        .await
        .expect("leftover result");

    assert!(!result.is_error);
    let process = only_process(&host);
    assert!(result.output.starts_with("hi\n"), "{}", result.output);
    assert!(
        result
            .output
            .contains(&format!("tracked as background process {}", process.id))
    );
    assert_eq!(process.command, "sleep 5 & echo hi (leftover)");
    assert!(process.is_running());
    assert!(process.killable);

    let pgid = i32::try_from(process.pid.expect("pgid")).unwrap();
    assert!(crate::shell_background::group_alive(pgid));
    host.kill(&process.id).expect("kill leftover");
    for _ in 0..100 {
        if !crate::shell_background::group_alive(pgid) {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("leftover group survived kill");
}

#[tokio::test]
async fn detached_leftover_is_watched_until_the_group_exits() {
    let host = FakeHost::shared();
    let ctx = ctx_with(&host, "leftover-detached");
    let result = ShellTool
        .execute(
            &ctx,
            "call-left2",
            json!({ "command": "sleep 0.3 >/dev/null 2>&1 & echo hi" }),
        )
        .await
        .expect("leftover result");
    let process = only_process(&host);
    assert!(result.output.contains(&process.id));
    let finished = host
        .wait_finished(&process.id, Duration::from_secs(4))
        .await
        .expect("watcher records the exit");
    assert_eq!(finished.status, ProcessStatus::Exited);
    assert_eq!(finished.exit_code, None);
}

#[tokio::test]
async fn plain_command_with_host_registers_nothing() {
    let host = FakeHost::shared();
    let ctx = ctx_with(&host, "plain");
    let result = ShellTool
        .execute(&ctx, "call", json!({ "command": "echo ok" }))
        .await
        .expect("result");
    assert_eq!(result.output, "ok\n");
    assert!(host.all().is_empty());
}
