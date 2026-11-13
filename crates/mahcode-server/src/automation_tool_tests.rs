use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use mahcode_core::tool::{
    AsyncTool, BoxFuture, PermissionCapability, PermissionDecision, PermissionRequest, ToolContext,
    ToolError, ToolPermissionService,
};
use mahcode_core::{MessageId, Session};
use serde_json::{Value, json};

use super::AutomationsTool;
use crate::automation_test_support::{PROJECT, harness};

struct Recorder {
    decision: PermissionDecision,
    requests: Mutex<Vec<PermissionRequest>>,
}

impl ToolPermissionService for Recorder {
    fn request_permission<'a>(&'a self, request: PermissionRequest, _cancel: Arc<AtomicBool>) -> BoxFuture<'a, Result<PermissionDecision, ToolError>> {
        self.requests.lock().unwrap().push(request);
        Box::pin(async move { Ok(self.decision) })
    }
}

fn recorder(decision: PermissionDecision) -> Arc<Recorder> {
    Arc::new(Recorder { decision, requests: Mutex::default() })
}

fn ctx(state: &crate::AppState, dir: &std::path::Path, service: Option<Arc<Recorder>>, automation: Option<&str>) -> ToolContext {
    let session = Session::new("Code", PROJECT, None);
    state.db.insert_session(&session).unwrap();
    if let Some(id) = automation {
        state.db.set_session_automation(&session.id, id).unwrap();
    }
    let ctx = ToolContext::new(session.id, MessageId::new(), dir.to_path_buf());
    match service {
        Some(service) => ctx.with_permission_service(service),
        None => ctx,
    }
}

fn create_args() -> Value {
    json!({"action": "create", "name": "Daily digest", "prompt": "Digest the inbox",
        "schedule": {"type": "cron", "expr": "0 9 * * 1-5", "timezone": "UTC"}, "session_ttl_seconds": 3600})
}

#[tokio::test]
async fn create_requires_approval_and_shows_full_automation() {
    let h = harness();
    let tool = AutomationsTool::new(h.state.clone());
    let service = recorder(PermissionDecision::AllowOnce);
    let ctx = ctx(&h.state, h.dir.path(), Some(service.clone()), None);
    let result = tool.execute(&ctx, "c1", create_args()).await.unwrap();
    let created: Value = serde_json::from_str(&result.output).unwrap();
    assert_eq!(created["project_id"], PROJECT, "defaults to the current project");
    let requests = service.requests.lock().unwrap();
    assert_eq!(requests.len(), 1);
    let request = &requests[0];
    assert_eq!(request.capability, PermissionCapability::Automation);
    let detail = request.detail.as_deref().unwrap();
    for needle in ["Daily digest", "auto (", "At 09:00, Monday to Friday (UTC)", "Digest the inbox", "1 hour"] {
        assert!(detail.contains(needle), "{needle} missing in {detail}");
    }
}

#[tokio::test]
async fn denied_mutation_changes_nothing() {
    let h = harness();
    let tool = AutomationsTool::new(h.state.clone());
    let ctx = ctx(&h.state, h.dir.path(), Some(recorder(PermissionDecision::Deny)), None);
    let error = tool.execute(&ctx, "c1", create_args()).await.unwrap_err();
    assert!(error.to_string().contains("denied"));
    assert!(h.state.db.list_automations(None).unwrap().is_empty());
}

#[tokio::test]
async fn reads_are_free_and_mutations_without_service_fail() {
    let h = harness();
    let tool = AutomationsTool::new(h.state.clone());
    let ctx = ctx(&h.state, h.dir.path(), None, None);
    let list = tool.execute(&ctx, "c1", json!({"action": "list"})).await.unwrap();
    assert!(list.output.contains("automations"));
    let preview = tool.execute(&ctx, "c2", json!({"action": "preview", "schedule": {"type": "interval", "every_seconds": 600}})).await.unwrap();
    assert!(preview.output.contains("Every 10 minutes"));
    let error = tool.execute(&ctx, "c3", create_args()).await.unwrap_err();
    assert!(error.to_string().contains("approval"));
    assert!(h.state.db.list_automations(None).unwrap().is_empty());
}

#[tokio::test]
async fn automation_sessions_cannot_mutate_even_with_approval() {
    let h = harness();
    let tool = AutomationsTool::new(h.state.clone());
    let service = recorder(PermissionDecision::AllowOnce);
    let ctx = ctx(&h.state, h.dir.path(), Some(service.clone()), Some("some-automation"));
    let error = tool.execute(&ctx, "c1", create_args()).await.unwrap_err();
    assert!(error.to_string().contains("started by an automation"));
    assert!(service.requests.lock().unwrap().is_empty());
}

#[tokio::test]
async fn update_delete_and_run_each_ask() {
    let h = harness();
    let tool = AutomationsTool::new(h.state.clone());
    let service = recorder(PermissionDecision::AllowOnce);
    let ctx = ctx(&h.state, h.dir.path(), Some(service.clone()), None);
    let created: Value = serde_json::from_str(&tool.execute(&ctx, "c1", create_args()).await.unwrap().output).unwrap();
    let id = created["id"].as_str().unwrap();
    tool.execute(&ctx, "c2", json!({"action": "update", "id": id, "enabled": false})).await.unwrap();
    tool.execute(&ctx, "c3", json!({"action": "run", "id": id})).await.unwrap();
    tool.execute(&ctx, "c4", json!({"action": "delete", "id": id})).await.unwrap();
    let requests = service.requests.lock().unwrap();
    assert_eq!(requests.len(), 4);
    assert!(requests[1].detail.as_deref().unwrap().contains("Changing: enabled"));
    assert!(h.state.db.get_automation(id).unwrap().is_none());
}
