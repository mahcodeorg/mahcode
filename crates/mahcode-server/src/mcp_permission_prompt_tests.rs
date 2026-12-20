use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use mahcode_core::SessionId;
use mahcode_core::tool::{
    BoxFuture, PermissionCapability, PermissionDecision, PermissionRequest, ToolError,
    ToolPermissionService,
};
use serde_json::json;

use crate::mcp_permission_prompt::handle_permission_prompt_with_service;

struct FakePermissionService {
    outcome: FakeOutcome,
    seen: Mutex<Vec<PermissionRequest>>,
}

enum FakeOutcome {
    Decision(PermissionDecision),
    Hang,
}

impl FakePermissionService {
    fn new(outcome: FakeOutcome) -> Self {
        Self {
            outcome,
            seen: Mutex::new(Vec::new()),
        }
    }
}

impl ToolPermissionService for FakePermissionService {
    fn request_permission<'a>(
        &'a self,
        request: PermissionRequest,
        _cancel: Arc<AtomicBool>,
    ) -> BoxFuture<'a, Result<PermissionDecision, ToolError>> {
        self.seen.lock().unwrap().push(request);
        Box::pin(async move {
            match self.outcome {
                FakeOutcome::Decision(d) => Ok(d),
                FakeOutcome::Hang => {
                    futures_util::future::pending::<()>().await;
                    unreachable!()
                }
            }
        })
    }
}

#[tokio::test]
async fn permission_prompt_allow_returns_updated_input_and_records_shell_detail() {
    let service = FakePermissionService::new(FakeOutcome::Decision(PermissionDecision::AllowOnce));
    let sid = SessionId::new();
    let input = json!({ "command": "cargo test" });
    let args = json!({
        "tool_name": "Bash",
        "input": input,
        "tool_use_id": "tu-1",
    })
    .as_object()
    .unwrap()
    .clone();

    let res = handle_permission_prompt_with_service(
        &service,
        sid,
        sid,
        PathBuf::from("/workspace"),
        &args,
        Duration::from_secs(5),
    )
    .await
    .expect("ok");

    assert_eq!(res["behavior"], "allow");
    assert_eq!(res["updatedInput"], json!({ "command": "cargo test" }));

    let seen = service.seen.lock().unwrap();
    assert_eq!(seen.len(), 1);
    assert_eq!(seen[0].capability, PermissionCapability::Shell);
    assert_eq!(seen[0].detail.as_deref(), Some("cargo test"));
    assert_eq!(seen[0].call_id, "tu-1");
}

#[tokio::test]
async fn permission_prompt_deny_returns_deny_message() {
    let service = FakePermissionService::new(FakeOutcome::Decision(PermissionDecision::Deny));
    let sid = SessionId::new();
    let args = json!({
        "tool_name": "Write",
        "input": { "file_path": "/workspace/a.txt", "content": "x" },
    })
    .as_object()
    .unwrap()
    .clone();

    let res = handle_permission_prompt_with_service(
        &service,
        sid,
        sid,
        PathBuf::from("/workspace"),
        &args,
        Duration::from_secs(5),
    )
    .await
    .expect("ok");

    assert_eq!(res["behavior"], "deny");
    assert!(res["message"].as_str().is_some_and(|m| !m.is_empty()));
    let seen = service.seen.lock().unwrap();
    assert_eq!(seen[0].capability, PermissionCapability::Write);
}

#[tokio::test]
async fn permission_prompt_timeout_denies_with_clear_message() {
    let service = FakePermissionService::new(FakeOutcome::Hang);
    let sid = SessionId::new();
    let args = json!({
        "tool_name": "Bash",
        "input": { "command": "rm -rf /" },
    })
    .as_object()
    .unwrap()
    .clone();

    let res = handle_permission_prompt_with_service(
        &service,
        sid,
        sid,
        PathBuf::from("/workspace"),
        &args,
        Duration::from_millis(20),
    )
    .await
    .expect("ok");

    assert_eq!(res["behavior"], "deny");
    assert!(
        res["message"]
            .as_str()
            .is_some_and(|m| m.contains("timed out"))
    );
}
