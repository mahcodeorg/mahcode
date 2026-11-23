//! Unit tests for runner cancellation and max_steps budget.

use super::*;

#[tokio::test]
async fn tool_execution_aborts_immediately_on_cancellation() {
    let dir = TempDir::new().unwrap();
    let (mut runner, provider, _bus) = test_runner(dir.path());

    provider.queue_turn(ScriptedTurn {
        tool_calls: vec![ToolCall {
            id: "slow-call".into(),
            name: "slow_tool".into(),
            arguments: json!({}),
        }],
        ..Default::default()
    });

    runner.tools_mut().register(Arc::new(MockTool::new(
        "slow_tool",
        "finished",
        Duration::from_millis(500),
        Arc::new(Mutex::new(Vec::new())),
    )));

    let token = CancellationToken::new();
    let token_clone = token.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(30)).await;
        token_clone.cancel();
    });

    let result = runner.run_turn(Some("run slow tool"), token).await;
    assert!(
        matches!(result, Err(AgentError::Cancelled)),
        "expected Cancelled error, got {result:?}"
    );
}

#[tokio::test]
async fn sequential_tool_loop_aborts_between_calls_on_cancellation() {
    let dir = TempDir::new().unwrap();
    let (mut runner, provider, _bus) = test_runner_with_config(
        dir.path(),
        RunnerConfig {
            parallel_tool_execution: false,
            ..Default::default()
        },
    );

    let executed_log = Arc::new(Mutex::new(Vec::new()));
    provider.queue_turn(ScriptedTurn {
        tool_calls: vec![
            ToolCall {
                id: "tool-1".into(),
                name: "tool_1".into(),
                arguments: json!({}),
            },
            ToolCall {
                id: "tool-2".into(),
                name: "tool_2".into(),
                arguments: json!({}),
            },
        ],
        ..Default::default()
    });

    let token = CancellationToken::new();
    let token_for_tool = token.clone();

    // Custom tool that cancels the token during the first tool call
    struct CancellingTool {
        token: CancellationToken,
        log: Arc<Mutex<Vec<String>>>,
    }
    impl AsyncTool for CancellingTool {
        fn name(&self) -> &str {
            "tool_1"
        }
        fn description(&self) -> &str {
            "cancels token"
        }
        fn parameters_schema(&self) -> serde_json::Value {
            json!({})
        }
        fn execute<'a>(
            &'a self,
            _ctx: &'a ToolContext,
            call_id: &'a str,
            _params: serde_json::Value,
        ) -> BoxFuture<'a, Result<ToolResult, ToolError>> {
            let id = call_id.to_string();
            let token = self.token.clone();
            let log = Arc::clone(&self.log);
            Box::pin(async move {
                log.lock().unwrap().push("tool_1_done".into());
                token.cancel();
                Ok(ToolResult {
                    call_id: id,
                    output: "ok".into(),
                    is_error: false,
                    images: Vec::new(),
                })
            })
        }
    }

    runner.tools_mut().register(Arc::new(CancellingTool {
        token: token_for_tool,
        log: Arc::clone(&executed_log),
    }));
    runner.tools_mut().register(Arc::new(MockTool::new(
        "tool_2",
        "should not execute",
        Duration::ZERO,
        Arc::new(Mutex::new(Vec::new())),
    )));

    let result = runner.run_turn(Some("run sequential"), token).await;
    assert!(
        matches!(result, Err(AgentError::Cancelled)),
        "expected Cancelled error, got {result:?}"
    );
}

#[tokio::test]
async fn max_steps_stops_infinite_tool_loop() {
    let dir = TempDir::new().unwrap();
    let (mut runner, provider, _bus) = test_runner_with_config(
        dir.path(),
        RunnerConfig {
            max_steps: 3,
            ..Default::default()
        },
    );

    for i in 0..10 {
        provider.queue_turn(ScriptedTurn {
            tool_calls: vec![ToolCall {
                id: format!("call-{i}"),
                name: "dummy_tool".into(),
                arguments: json!({}),
            }],
            ..Default::default()
        });
    }

    runner.tools_mut().register(Arc::new(MockTool::new(
        "dummy_tool",
        "output",
        Duration::ZERO,
        Arc::new(Mutex::new(Vec::new())),
    )));

    let result = runner.run_turn(Some("start loop"), CancellationToken::new()).await;
    match result {
        Ok(TurnResult::Completed { steps, .. }) => {
            assert_eq!(steps, 3, "should complete after exactly max_steps");
        }
        other => panic!("expected Completed turn at max_steps, got {other:?}"),
    }
}

#[tokio::test]
async fn zero_max_steps_stops_immediately() {
    let dir = TempDir::new().unwrap();
    let (mut runner, _provider, _bus) = test_runner_with_config(
        dir.path(),
        RunnerConfig {
            max_steps: 0,
            ..Default::default()
        },
    );

    let result = runner.run_turn(Some("start"), CancellationToken::new()).await;
    match result {
        Ok(TurnResult::Completed { steps, .. }) => {
            assert_eq!(steps, 0, "should stop with 0 steps when max_steps=0");
        }
        other => panic!("expected Completed with 0 steps, got {other:?}"),
    }
}
