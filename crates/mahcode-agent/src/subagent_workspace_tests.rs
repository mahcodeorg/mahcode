use super::*;
use crate::subagent_workspace::{
    ChildWorkspace, ChildWorkspaceProvisioner, ChildWorkspaceRequest, ChildWorkspaceTarget,
};

type Probe = Arc<Mutex<Vec<(mahcode_core::PermissionMode, PathBuf)>>>;

struct ProbeTool(Probe);

impl AsyncTool for ProbeTool {
    fn name(&self) -> &str {
        "shell"
    }
    fn description(&self) -> &str {
        "records permission mode and workspace dir"
    }
    fn parameters_schema(&self) -> serde_json::Value {
        json!({ "type": "object", "properties": {} })
    }
    fn execute<'a>(
        &'a self,
        ctx: &'a ToolContext,
        call_id: &'a str,
        _params: serde_json::Value,
    ) -> BoxFuture<'a, Result<ToolResult, ToolError>> {
        self.0
            .lock()
            .unwrap()
            .push((ctx.permission_mode, ctx.workspace_dir.clone()));
        Box::pin(async move {
            Ok(ToolResult {
                call_id: call_id.to_string(),
                output: "ok".into(),
                is_error: false,
                images: Vec::new(),
            })
        })
    }
}

#[derive(Default)]
struct MockProvisioner {
    requests: Mutex<Vec<ChildWorkspaceRequest>>,
    placed: Mutex<Vec<(SessionId, String)>>,
    root: PathBuf,
}

impl ChildWorkspaceProvisioner for MockProvisioner {
    fn provision(
        &self,
        request: ChildWorkspaceRequest,
    ) -> BoxFuture<'_, Result<ChildWorkspace, String>> {
        self.requests.lock().unwrap().push(request);
        let path = self.root.clone();
        Box::pin(async move {
            Ok(ChildWorkspace {
                workspace_id: "ws-new".into(),
                path,
            })
        })
    }
    fn place_child(&self, child: SessionId, ws: &ChildWorkspace) -> Result<(), String> {
        self.placed.lock().unwrap().push((child, ws.workspace_id.clone()));
        Ok(())
    }
}

fn queue_probe_turns(provider: &MockProvider) {
    provider.queue_turn(ScriptedTurn {
        tool_calls: vec![ToolCall {
            id: "tc".into(),
            name: "shell".into(),
            arguments: json!({}),
        }],
        ..Default::default()
    });
    provider.queue_turn(ScriptedTurn {
        content: vec!["done".into()],
        ..Default::default()
    });
}

fn probe_tool(
    dir: &TempDir,
    seen: &Probe,
    prov: &Arc<MockProvisioner>,
    mode: mahcode_core::PermissionMode,
) -> (SubagentTool, Arc<MockProvider>) {
    let provider = Arc::new(MockProvider::new());
    queue_probe_turns(&provider);
    let mut tools = ToolRegistry::new();
    tools.register(Arc::new(ProbeTool(Arc::clone(seen))));
    let tool = SubagentTool::new(
        build_registry(),
        provider.clone(),
        tools,
        EventBus::default(),
        dir.path().to_path_buf(),
    )
    .with_default_model("wirellm/main")
    .with_permission_mode(mode)
    .with_workspace_provisioner(prov.clone());
    (tool, provider)
}

#[tokio::test]
async fn background_child_in_new_workspace_runs_there_without_widening_permissions() {
    let dir = TempDir::new().unwrap();
    let ws_dir = TempDir::new().unwrap();
    let seen: Probe = Arc::default();
    let prov = Arc::new(MockProvisioner {
        root: ws_dir.path().to_path_buf(),
        ..Default::default()
    });
    let (tool, _provider) =
        probe_tool(&dir, &seen, &prov, mahcode_core::PermissionMode::FullAccess);

    // Host mode is full-access but the parent session runs in `ask`.
    let ctx = test_ctx().with_permission_mode(mahcode_core::PermissionMode::Ask);
    let parent = ctx.session_id;
    let out = tool
        .execute(
            &ctx,
            "c1",
            json!({
                "name": "probe", "prompt": "run", "system_prompt": "Run.",
                "display_name": "Index Builder", "mode": "background", "workspace": "new"
            }),
        )
        .await
        .unwrap();
    let child: SessionId = serde_json::from_str::<serde_json::Value>(&out.output).unwrap()
        ["child_session_id"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();

    for _ in 0..100 {
        if !seen.lock().unwrap().is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let seen = seen.lock().unwrap();
    assert_eq!(seen.len(), 1);
    assert_eq!(seen[0].0, mahcode_core::PermissionMode::Ask, "mode must not widen");
    assert_eq!(seen[0].1, ws_dir.path(), "child must run in the new workspace");

    let requests = prov.requests.lock().unwrap();
    assert_eq!(requests[0].parent_session_id, parent);
    assert_eq!(requests[0].display_name, "Index Builder");
    assert_eq!(requests[0].target, ChildWorkspaceTarget::New);
    assert_eq!(*prov.placed.lock().unwrap(), vec![(child, "ws-new".to_string())]);
}

#[tokio::test]
async fn workspace_option_is_rejected_for_foreground_children() {
    let dir = TempDir::new().unwrap();
    let seen: Probe = Arc::default();
    let prov = Arc::new(MockProvisioner::default());
    let (tool, _provider) =
        probe_tool(&dir, &seen, &prov, mahcode_core::PermissionMode::FullAccess);
    let err = tool
        .execute(
            &test_ctx(),
            "c2",
            json!({
                "name": "probe", "prompt": "run", "system_prompt": "Run.",
                "mode": "foreground", "workspace": { "id": "ws-1" }
            }),
        )
        .await
        .unwrap_err();
    assert!(matches!(err, ToolError::InvalidArguments(_)));
    assert!(prov.requests.lock().unwrap().is_empty());
}

#[tokio::test]
async fn current_workspace_keeps_parent_directory() {
    let dir = TempDir::new().unwrap();
    let seen: Probe = Arc::default();
    let prov = Arc::new(MockProvisioner::default());
    let (tool, _provider) =
        probe_tool(&dir, &seen, &prov, mahcode_core::PermissionMode::FullAccess);
    tool.execute(
        &test_ctx(),
        "c3",
        json!({
            "name": "probe", "prompt": "run", "system_prompt": "Run.",
            "mode": "background", "workspace": "current"
        }),
    )
    .await
    .unwrap();
    for _ in 0..100 {
        if !seen.lock().unwrap().is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(seen.lock().unwrap()[0].1, dir.path());
    assert!(prov.requests.lock().unwrap().is_empty());
}
