use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use mahcode_core::tool::{
    AsyncTool, BoxFuture, PermissionCapability, PermissionDecision, PermissionRequest, ToolContext,
    ToolError, ToolPermissionService,
};
use mahcode_core::{MessageId, PermissionMode, Session, SessionId};
use serde_json::{Value, json};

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

fn session(state: &crate::AppState, parent: Option<SessionId>, automation: Option<&str>) -> SessionId {
    let session = Session::new("Code", PROJECT, parent);
    state.db.insert_session(&session).unwrap();
    if let Some(id) = automation {
        state.db.set_session_automation(&session.id, id).unwrap();
    }
    session.id
}

fn ctx(dir: &std::path::Path, id: SessionId, mode: PermissionMode, service: Option<Arc<Recorder>>) -> ToolContext {
    let ctx = ToolContext::new(id, MessageId::new(), dir.to_path_buf()).with_permission_mode(mode);
    match service {
        Some(service) => ctx.with_permission_service(service),
        None => ctx,
    }
}

fn tool(state: &crate::AppState, name: &str) -> Arc<dyn AsyncTool> {
    let name = format!("{}{name}", crate::native_mcp::PREFIX);
    crate::native_mcp::tools(state).into_iter().find(|t| t.name() == name).expect("built-in tool")
}

async fn call(state: &crate::AppState, ctx: &ToolContext, name: &str, args: Value) -> Result<Value, String> {
    let result = tool(state, name).execute(ctx, "c1", args).await.map_err(|e| e.to_string())?;
    if result.is_error {
        return Err(result.output);
    }
    Ok(serde_json::from_str(&result.output).unwrap())
}

fn create_args() -> Value {
    json!({"name": "Daily digest", "prompt": "Digest the inbox",
        "schedule": {"type": "cron", "expr": "0 9 * * 1-5", "timezone": "UTC"}, "session_ttl_seconds": 3600})
}

fn count(state: &crate::AppState) -> usize {
    state.db.list_automations(None).unwrap().len()
}

#[tokio::test]
async fn ask_mode_shows_the_full_automation_and_honours_a_denial() {
    let h = harness();
    let id = session(&h.state, None, None);
    let denying = recorder(PermissionDecision::Deny);
    let denied = ctx(h.dir.path(), id, PermissionMode::Ask, Some(denying));
    let error = call(&h.state, &denied, "create_automation", create_args()).await.unwrap_err();
    assert!(error.contains("denied"), "{error}");
    assert_eq!(count(&h.state), 0);

    let service = recorder(PermissionDecision::AllowOnce);
    let allowed = ctx(h.dir.path(), id, PermissionMode::Ask, Some(service.clone()));
    let created = call(&h.state, &allowed, "create_automation", create_args()).await.unwrap();
    assert_eq!(created["project_id"], PROJECT, "defaults to the current project");
    let requests = service.requests.lock().unwrap();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].capability, PermissionCapability::Automation);
    assert_eq!(requests[0].tool_name, "mcp__local-mahcode__create_automation");
    let detail = requests[0].detail.as_deref().unwrap();
    for needle in ["Daily digest", "auto (", "At 09:00, Monday to Friday (UTC)", "Digest the inbox", "1 hour"] {
        assert!(detail.contains(needle), "{needle} missing in {detail}");
    }
}

#[tokio::test]
async fn ask_mode_without_a_prompt_service_fails_closed() {
    let h = harness();
    let id = session(&h.state, None, None);
    let ctx = ctx(h.dir.path(), id, PermissionMode::Ask, None);
    assert!(call(&h.state, &ctx, "create_automation", create_args()).await.is_err());
    assert_eq!(count(&h.state), 0);
}

#[tokio::test]
async fn other_modes_change_without_a_prompt_and_reads_never_prompt() {
    let h = harness();
    let id = session(&h.state, None, None);
    let service = recorder(PermissionDecision::Deny);
    for mode in [PermissionMode::FullAccess, PermissionMode::AcceptEdits] {
        let ctx = ctx(h.dir.path(), id, mode, Some(service.clone()));
        call(&h.state, &ctx, "create_automation", create_args()).await.unwrap();
    }
    let asking = ctx(h.dir.path(), id, PermissionMode::Ask, Some(service.clone()));
    call(&h.state, &asking, "list_automations", json!({})).await.unwrap();
    assert!(service.requests.lock().unwrap().is_empty());
    assert_eq!(count(&h.state), 2);
}

#[tokio::test]
async fn automation_and_subagent_sessions_cannot_change_automations() {
    let h = harness();
    let produced = session(&h.state, None, Some("auto-1"));
    let parent = session(&h.state, None, None);
    let child = session(&h.state, Some(parent), None);
    for (id, needle) in [(produced, "started by an automation"), (child, "subagent")] {
        let ctx = ctx(h.dir.path(), id, PermissionMode::FullAccess, None);
        for name in super::MUTATIONS {
            let mut args = create_args();
            args["id"] = json!("whatever");
            let error = call(&h.state, &ctx, name, args).await.unwrap_err();
            assert!(error.contains(needle), "{name}: {error}");
        }
        call(&h.state, &ctx, "list_automations", json!({})).await.unwrap();
    }
    assert_eq!(count(&h.state), 0);
}
