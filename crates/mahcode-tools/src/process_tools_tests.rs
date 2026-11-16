//! Tests for `process_list`, `process_output` and `process_kill`.

use std::path::PathBuf;
use std::sync::Arc;

use serde_json::json;

use mahcode_core::tool::AsyncTool;
use mahcode_core::{
    BackgroundProcess, MessageId, ProcessHost, ProcessStatus, SessionId, ToolContext, ToolError,
};

use super::*;
use crate::test_host::FakeHost;

fn ctx(host: &Arc<FakeHost>, session: SessionId) -> ToolContext {
    ToolContext::new(session, MessageId::new(), PathBuf::from("/tmp"))
        .with_process_host(Arc::clone(host) as Arc<dyn ProcessHost>)
}

fn register(
    host: &FakeHost,
    session: SessionId,
    command: &str,
    pid: Option<u32>,
) -> BackgroundProcess {
    let mut process = BackgroundProcess::native(session, command);
    process.pid = pid;
    host.register(process).unwrap()
}

#[test]
fn names_match_registration_list() {
    let names: Vec<String> = process_tools()
        .iter()
        .map(|t| t.name().to_string())
        .collect();
    assert_eq!(names, PROCESS_TOOL_NAMES);
}

#[tokio::test]
async fn tools_without_host_fail_clearly() {
    let ctx = ToolContext::new(SessionId::new(), MessageId::new(), PathBuf::from("/tmp"));
    for tool in process_tools() {
        let error = tool
            .execute(&ctx, "c", json!({ "id": "bp_x" }))
            .await
            .unwrap_err();
        assert!(matches!(error, ToolError::ExecutionFailed(m) if m.contains("daemon")));
    }
}

#[tokio::test]
async fn list_shows_only_own_session() {
    let host = FakeHost::shared();
    let mine = SessionId::new();
    let other = SessionId::new();
    let own = register(&host, mine, "npm run dev", None);
    register(&host, other, "secret", None);

    let out = ProcessListTool
        .execute(&ctx(&host, mine), "c", json!({}))
        .await
        .unwrap();
    assert!(out.output.contains(&own.id));
    assert!(out.output.contains("npm run dev"));
    assert!(out.output.contains("running for"));
    assert!(!out.output.contains("secret"));

    let empty = ProcessListTool
        .execute(&ctx(&host, SessionId::new()), "c", json!({}))
        .await
        .unwrap();
    assert_eq!(empty.output, "No background processes in this session.");
}

#[tokio::test]
async fn output_tails_log_and_enforces_ownership() {
    let host = FakeHost::shared();
    let mine = SessionId::new();
    let process = register(&host, mine, "build", None);
    host.append_output(&process.id, b"line one\nline two\n");
    host.finish(&process.id, ProcessStatus::Exited, Some(1));

    let out = ProcessOutputTool
        .execute(
            &ctx(&host, mine),
            "c",
            json!({ "id": process.id, "tail_bytes": 9 }),
        )
        .await
        .unwrap();
    assert!(out.output.contains("exited with code 1"), "{}", out.output);
    assert!(out.output.ends_with("line two\n"));
    assert!(!out.output.contains("line one"));

    let foreign = ProcessOutputTool
        .execute(
            &ctx(&host, SessionId::new()),
            "c",
            json!({ "id": process.id }),
        )
        .await
        .unwrap_err();
    assert!(
        matches!(foreign, ToolError::InvalidArguments(m) if m.contains("unknown background process"))
    );
    let unknown = ProcessOutputTool
        .execute(&ctx(&host, mine), "c", json!({ "id": "bp_nope" }))
        .await
        .unwrap_err();
    assert!(matches!(unknown, ToolError::InvalidArguments(_)));
}

#[tokio::test]
async fn kill_stops_own_process_only() {
    let host = FakeHost::shared();
    let mine = SessionId::new();
    let mut command = tokio::process::Command::new("sleep");
    command.arg("30").process_group(0);
    let mut child = command.spawn().unwrap();
    let process = register(&host, mine, "sleep 30", child.id());

    let foreign = ProcessKillTool
        .execute(
            &ctx(&host, SessionId::new()),
            "c",
            json!({ "id": process.id }),
        )
        .await
        .unwrap_err();
    assert!(matches!(foreign, ToolError::InvalidArguments(_)));
    assert!(host.get(&process.id).unwrap().is_running());

    let out = ProcessKillTool
        .execute(&ctx(&host, mine), "c", json!({ "id": process.id }))
        .await
        .unwrap();
    assert_eq!(
        out.output,
        format!("Killed background process {} (sleep 30).", process.id)
    );
    assert_eq!(host.get(&process.id).unwrap().status, ProcessStatus::Killed);
    let status = tokio::time::timeout(std::time::Duration::from_secs(2), child.wait())
        .await
        .expect("child dies")
        .unwrap();
    assert!(!status.success());

    let again = ProcessKillTool
        .execute(&ctx(&host, mine), "c", json!({ "id": process.id }))
        .await
        .unwrap_err();
    assert!(matches!(again, ToolError::ExecutionFailed(m) if m.contains("not running")));
}
