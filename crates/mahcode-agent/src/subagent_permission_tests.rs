use super::*;

struct ShellModeProbeTool {
    seen: Arc<std::sync::Mutex<Vec<mahcode_core::PermissionMode>>>,
}

impl AsyncTool for ShellModeProbeTool {
    fn name(&self) -> &str {
        "shell"
    }

    fn description(&self) -> &str {
        "records effective permission_mode"
    }

    fn parameters_schema(&self) -> serde_json::Value {
        json!({ "type": "object", "properties": { "command": { "type": "string" } } })
    }

    fn execute<'a>(
        &'a self,
        ctx: &'a ToolContext,
        call_id: &'a str,
        _params: serde_json::Value,
    ) -> mahcode_core::tool::BoxFuture<'a, Result<mahcode_core::ToolResult, ToolError>> {
        self.seen.lock().unwrap().push(ctx.permission_mode);
        Box::pin(async move {
            Ok(mahcode_core::ToolResult {
                call_id: call_id.to_string(),
                output: "ok".to_string(),
                is_error: false,
                images: Vec::new(),
            })
        })
    }
}

#[tokio::test]
async fn child_inherits_parent_permission_mode_and_cannot_escalate() {
    let dir = TempDir::new().unwrap();
    let registry = build_registry();
    let provider = Arc::new(MockProvider::new());
    let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
    let make_tools = || {
        let mut t = ToolRegistry::new();
        t.register(Arc::new(ShellModeProbeTool {
            seen: Arc::clone(&seen),
        }));
        t
    };

    // Parent in accept-edits -> child shell sees accept-edits.
    provider.queue_turn(ScriptedTurn {
        tool_calls: vec![ToolCall {
            id: "tc-1".into(),
            name: "shell".into(),
            arguments: json!({ "command": "echo hi" }),
        }],
        ..Default::default()
    });
    provider.queue_turn(ScriptedTurn {
        content: vec!["done".into()],
        ..Default::default()
    });

    let tool = SubagentTool::new(
        registry.clone(),
        provider.clone(),
        make_tools(),
        EventBus::default(),
        dir.path().to_path_buf(),
    )
    .with_default_model("wirellm/main")
    .with_permission_mode(mahcode_core::PermissionMode::AcceptEdits);

    let parent_ctx = test_ctx().with_permission_mode(mahcode_core::PermissionMode::AcceptEdits);
    tool.execute(
        &parent_ctx,
        "c-accept",
        json!({ "name": "probe", "prompt": "run", "system_prompt": "Run." }),
    )
    .await
    .unwrap();

    // Parent in full-access -> child shell sees full-access.
    provider.queue_turn(ScriptedTurn {
        tool_calls: vec![ToolCall {
            id: "tc-2".into(),
            name: "shell".into(),
            arguments: json!({ "command": "echo hi" }),
        }],
        ..Default::default()
    });
    provider.queue_turn(ScriptedTurn {
        content: vec!["done".into()],
        ..Default::default()
    });
    let full_tool = SubagentTool::new(
        registry,
        provider,
        make_tools(),
        EventBus::default(),
        dir.path().to_path_buf(),
    )
    .with_default_model("wirellm/main")
    .with_permission_mode(mahcode_core::PermissionMode::FullAccess);
    let full_ctx = test_ctx().with_permission_mode(mahcode_core::PermissionMode::FullAccess);
    full_tool
        .execute(
            &full_ctx,
            "c-full",
            json!({ "name": "probe", "prompt": "run", "system_prompt": "Run." }),
        )
        .await
        .unwrap();

    assert_eq!(
        *seen.lock().unwrap(),
        vec![
            mahcode_core::PermissionMode::AcceptEdits,
            mahcode_core::PermissionMode::FullAccess,
        ]
    );
}
