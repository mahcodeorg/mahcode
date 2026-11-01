//! Iterative tool round-trip coverage for Overseer child controls.
//!
//! This is a child module of `overseer_tests`, so it reuses that module's
//! deterministic provider, registry, and session fixtures.

use super::*;

/// Tool that cancels the current overseer run after completing its action.
#[derive(Clone)]
struct CancelAfterTool {
    cancel: CancellationToken,
}

impl AsyncTool for CancelAfterTool {
    fn name(&self) -> &str {
        "inspect_child"
    }

    fn description(&self) -> &str {
        "cancel after inspection"
    }

    fn parameters_schema(&self) -> serde_json::Value {
        json!({ "type": "object" })
    }

    fn execute<'a>(
        &'a self,
        _ctx: &'a ToolContext,
        call_id: &'a str,
        _params: serde_json::Value,
    ) -> BoxFuture<'a, Result<ToolResult, ToolError>> {
        let cancel = self.cancel.clone();
        let call_id = call_id.to_string();
        Box::pin(async move {
            cancel.cancel();
            Ok(ToolResult {
                call_id,
                output: "inspection complete".to_string(),
                is_error: false,
            })
        })
    }
}

/// Tool that returns an execution error for provider follow-up coverage.
#[derive(Clone)]
struct FailingTool {
    name: &'static str,
}

impl AsyncTool for FailingTool {
    fn name(&self) -> &str {
        self.name
    }

    fn description(&self) -> &str {
        "fails with a useful diagnostic"
    }

    fn parameters_schema(&self) -> serde_json::Value {
        json!({ "type": "object" })
    }

    fn execute<'a>(
        &'a self,
        _ctx: &'a ToolContext,
        _call_id: &'a str,
        _params: serde_json::Value,
    ) -> BoxFuture<'a, Result<ToolResult, ToolError>> {
        Box::pin(async { Err(ToolError::Internal("child session not found".to_string())) })
    }
}

fn write_child_recipe(root: &TempDir, tools: &[&str]) {
    let dir = root.path().join(".mahcode").join("overseer");
    std::fs::create_dir_all(&dir).unwrap();
    let tool_list = tools
        .iter()
        .map(|name| format!("  - {name}\n"))
        .collect::<String>();
    std::fs::write(
        dir.join("child.md"),
        format!("---\nname: child\ntools:\n{tool_list}---\nInspect and control the child.\n"),
    )
    .unwrap();
}

#[tokio::test]
async fn evaluate_recipe_inspects_then_controls_child_with_tool_history() {
    let root = TempDir::new().expect("temp dir");
    write_child_recipe(&root, &["inspect_child", "steer_child"]);
    let log = Arc::new(Mutex::new(Vec::new()));
    let mut tools = ToolRegistry::new();
    for (name, output) in [
        ("inspect_child", "child is waiting at a safe boundary"),
        ("steer_child", "steering message queued"),
    ] {
        tools.register(Arc::new(MockTool::new(name, output, Arc::clone(&log))));
    }

    let provider = MockProvider::new();
    for (id, name, args) in [
        (
            "inspect-1",
            "inspect_child",
            json!({ "session_id": "child-1", "limit": 20 }),
        ),
        (
            "steer-1",
            "steer_child",
            json!({ "session_id": "child-1", "message": "continue" }),
        ),
    ] {
        provider.queue_turn(ScriptedTurn {
            tool_calls: vec![ToolCall {
                id: id.to_string(),
                name: name.to_string(),
                arguments: args,
            }],
            ..Default::default()
        });
    }
    provider.queue_turn(ScriptedTurn {
        content: vec!["The child was inspected and steered.".to_string()],
        ..Default::default()
    });

    let (mut engine, provider, _) = test_engine(root.path(), provider, tools);
    engine.load_recipes().unwrap();
    let record = engine
        .evaluate_recipe(
            &test_session(SessionId::new(), 2),
            "child",
            "onstop",
            CancellationToken::new(),
        )
        .await
        .unwrap();

    assert_eq!(record.action_taken, "inspect_child, steer_child");
    assert_eq!(record.tool_calls.len(), 2);
    assert_eq!(
        *log.lock().unwrap(),
        vec!["inspect_child:inspect-1", "steer_child:steer-1"]
    );
    let requests = provider.requests.lock().unwrap();
    assert_eq!(requests.len(), 3);
    assert_eq!(requests[0].tools.len(), 2);
    for (request, (expected, expected_call_id)) in requests[1..].iter().zip([
        ("child is waiting at a safe boundary", "inspect-1"),
        ("steering message queued", "steer-1"),
    ]) {
        assert_eq!(
            request.messages[request.messages.len() - 2].role,
            Role::Assistant
        );
        let result = request.messages.last().unwrap();
        assert_eq!(result.role, Role::Tool);
        assert_eq!(result.content, expected);
        assert_eq!(result.tool_results[0].call_id, expected_call_id);
    }
}

#[tokio::test]
async fn evaluate_recipe_returns_tool_errors_for_provider_followup() {
    let root = TempDir::new().expect("temp dir");
    write_child_recipe(&root, &["inspect_child"]);
    let mut tools = ToolRegistry::new();
    tools.register(Arc::new(FailingTool {
        name: "inspect_child",
    }));
    let provider = MockProvider::new();
    provider.queue_turn(ScriptedTurn {
        tool_calls: vec![ToolCall {
            id: "inspect-fail".to_string(),
            name: "inspect_child".to_string(),
            arguments: json!({ "session_id": "missing" }),
        }],
        ..Default::default()
    });
    provider.queue_turn(ScriptedTurn {
        content: vec!["The child could not be found.".to_string()],
        ..Default::default()
    });

    let (mut engine, provider, _) = test_engine(root.path(), provider, tools);
    engine.load_recipes().unwrap();
    let record = engine
        .evaluate_recipe(
            &test_session(SessionId::new(), 1),
            "child",
            "onstop",
            CancellationToken::new(),
        )
        .await
        .unwrap();

    assert_eq!(record.action_taken, "inspect_child");
    let requests = provider.requests.lock().unwrap();
    let error_message = requests[1].messages.last().unwrap();
    assert_eq!(error_message.role, Role::Tool);
    assert!(error_message.content.contains("child session not found"));
    assert!(error_message.tool_results[0].is_error);
}

#[tokio::test]
async fn evaluate_recipe_stops_when_cancelled_between_tool_steps() {
    let root = TempDir::new().expect("temp dir");
    write_child_recipe(&root, &["inspect_child"]);
    let cancel = CancellationToken::new();
    let mut tools = ToolRegistry::new();
    tools.register(Arc::new(CancelAfterTool {
        cancel: cancel.clone(),
    }));
    let provider = MockProvider::new();
    provider.queue_turn(ScriptedTurn {
        tool_calls: vec![ToolCall {
            id: "inspect-cancel".to_string(),
            name: "inspect_child".to_string(),
            arguments: json!({}),
        }],
        ..Default::default()
    });

    let (mut engine, provider, _) = test_engine(root.path(), provider, tools);
    engine.load_recipes().unwrap();
    let error = engine
        .evaluate_recipe(
            &test_session(SessionId::new(), 1),
            "child",
            "onstop",
            cancel,
        )
        .await
        .unwrap_err();

    assert!(matches!(error, AgentError::Cancelled));
    assert_eq!(provider.requests.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn evaluate_recipe_enforces_tool_step_cap() {
    let root = TempDir::new().expect("temp dir");
    write_child_recipe(&root, &["inspect_child"]);
    let log = Arc::new(Mutex::new(Vec::new()));
    let mut tools = ToolRegistry::new();
    tools.register(Arc::new(MockTool::new(
        "inspect_child",
        "still running",
        Arc::clone(&log),
    )));
    let provider = MockProvider::new();
    for index in 0..8 {
        provider.queue_turn(ScriptedTurn {
            tool_calls: vec![ToolCall {
                id: format!("inspect-{index}"),
                name: "inspect_child".to_string(),
                arguments: json!({}),
            }],
            ..Default::default()
        });
    }

    let (mut engine, provider, _) = test_engine(root.path(), provider, tools);
    engine.load_recipes().unwrap();
    let error = engine
        .evaluate_recipe(
            &test_session(SessionId::new(), 1),
            "child",
            "onstop",
            CancellationToken::new(),
        )
        .await
        .unwrap_err();

    assert!(matches!(error, AgentError::OverseerError(_)));
    assert!(error.to_string().contains("8-step tool limit"));
    assert_eq!(provider.requests.lock().unwrap().len(), 8);
    assert_eq!(log.lock().unwrap().len(), 7);
}
