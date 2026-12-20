//! Tests for live steering preemption during generation and tool execution.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use mahcode_core::{MessageId, Role, ToolCall};
use tempfile::TempDir;

use super::{MockProvider, MockTool, ScriptedTurn};
use crate::context::{ContextAssembler, ContextConfig};
use crate::runner::{CancellationToken, RunnerConfig, SessionRunner, SteerInput, TurnResult};

#[tokio::test]
async fn steer_skips_tool_execution_when_steer_arrived_during_generation() {
    let dir = TempDir::new().unwrap();
    let config = RunnerConfig {
        max_steps: 5,
        parallel_tool_execution: false,
        max_provider_retries: 0,
        permission_mode: mahcode_core::PermissionMode::FullAccess,
    };
    let (mut runner, provider) = {
        let session = mahcode_core::Session::new("test-agent", "test-project", None);
        let provider = MockProvider::new("mock");
        let event_bus = mahcode_core::event::EventBus::default();
        let context_config = ContextConfig {
            system_prompt: Some("You are a helpful coding agent.".to_string()),
            instruction_files: vec![],
            workspace_root: dir.path().to_path_buf(),
            max_context_tokens: usize::MAX,
            model: Some("test-model".to_string()),
            thinking: None,
            inference_session_id: None,
        };
        let mut tools = mahcode_core::tool::ToolRegistry::new();
        let tool_log = Arc::new(Mutex::new(Vec::new()));
        let mock_tool = MockTool::new("read", "file contents", Duration::from_millis(50), tool_log.clone());
        tools.register(Arc::new(mock_tool));
        let context_assembler = ContextAssembler::new(context_config);
        let runner = SessionRunner::new(
            session,
            Arc::new(provider.clone()),
            tools,
            event_bus,
            context_assembler,
            config,
        );
        (runner, provider)
    };

    // Step 1: Assistant generates a tool call.
    provider.queue_turn(ScriptedTurn {
        content: vec!["calling tool".into()],
        tool_calls: vec![ToolCall {
            id: "call-1".into(),
            name: "read".into(),
            arguments: serde_json::json!({ "path": "README.md" }),
        }],
        ..Default::default()
    });
    // Step 2: Assistant responds to the steer.
    provider.queue_turn(ScriptedTurn {
        content: vec!["acknowledged steer, skipping read".into()],
        ..Default::default()
    });

    let (steer_tx, steer_rx) = tokio::sync::mpsc::unbounded_channel();
    let steer_id = MessageId::new();

    // Send steer into channel with a small delay so it arrives during step 1 generation.
    let steer_task = tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(5)).await;
        let (ack_tx, ack_rx) = tokio::sync::oneshot::channel();
        let (persistence_tx, persistence_rx) = tokio::sync::oneshot::channel();
        steer_tx
            .send(SteerInput {
                id: steer_id,
                content: "stop, do not read files".into(),
                skill_context: String::new(),
                persistence_request: persistence_tx,
                acknowledgment: ack_tx,
                interrupt: false,
            })
            .unwrap();
        let persist = persistence_rx.await.unwrap();
        persist.send(true).unwrap();
        assert!(ack_rx.await.unwrap());
    });

    let result = runner
        .run_turn_with_inputs(vec!["start task".into()], CancellationToken::new(), steer_rx)
        .await
        .unwrap();

    steer_task.await.unwrap();

    assert!(matches!(result, TurnResult::Completed { steps: 2, .. }));
    let messages = runner.messages();

    // Verify the tool was skipped due to steering.
    let tool_msg = messages
        .iter()
        .find(|m| m.role == Role::Tool)
        .expect("tool message must be recorded for protocol consistency");
    assert!(tool_msg.tool_results[0].is_error);
    assert!(
        tool_msg.content.contains("tool execution skipped due to user steering")
            || tool_msg.content.contains("interrupted by user steering")
    );

    // Verify the steer was recorded in history.
    assert!(messages.iter().any(|m| m.id == steer_id && m.content == "stop, do not read files"));
}

#[tokio::test]
async fn steer_interrupts_in_flight_tool_execution() {
    let dir = TempDir::new().unwrap();
    let config = RunnerConfig {
        max_steps: 5,
        parallel_tool_execution: false,
        max_provider_retries: 0,
        permission_mode: mahcode_core::PermissionMode::FullAccess,
    };
    let tool_log = Arc::new(Mutex::new(Vec::new()));
    let (mut runner, provider) = {
        let session = mahcode_core::Session::new("test-agent", "test-project", None);
        let provider = MockProvider::new("mock");
        let event_bus = mahcode_core::event::EventBus::default();
        let context_config = ContextConfig {
            system_prompt: Some("You are a helpful coding agent.".to_string()),
            instruction_files: vec![],
            workspace_root: dir.path().to_path_buf(),
            max_context_tokens: usize::MAX,
            model: Some("test-model".to_string()),
            thinking: None,
            inference_session_id: None,
        };
        let mut tools = mahcode_core::tool::ToolRegistry::new();
        // Slow tool takes 200ms
        let mock_tool = MockTool::new("slow_op", "finished", Duration::from_millis(200), tool_log.clone());
        tools.register(Arc::new(mock_tool));
        let context_assembler = ContextAssembler::new(context_config);
        let runner = SessionRunner::new(
            session,
            Arc::new(provider.clone()),
            tools,
            event_bus,
            context_assembler,
            config,
        );
        (runner, provider)
    };

    // Step 1: Assistant calls the slow tool.
    provider.queue_turn(ScriptedTurn {
        content: vec!["starting slow tool".into()],
        tool_calls: vec![ToolCall {
            id: "call-slow".into(),
            name: "slow_op".into(),
            arguments: serde_json::json!({}),
        }],
        ..Default::default()
    });
    // Step 2: Assistant responds after steer.
    provider.queue_turn(ScriptedTurn {
        content: vec!["handled steer after interruption".into()],
        ..Default::default()
    });

    let (steer_tx, steer_rx) = tokio::sync::mpsc::unbounded_channel();
    let steer_id = MessageId::new();

    let steer_task = tokio::spawn(async move {
        // Wait for tool to start
        tokio::time::sleep(Duration::from_millis(20)).await;
        let (ack_tx, ack_rx) = tokio::sync::oneshot::channel();
        let (persistence_tx, persistence_rx) = tokio::sync::oneshot::channel();
        steer_tx
            .send(SteerInput {
                id: steer_id,
                content: "abort and steer".into(),
                skill_context: String::new(),
                persistence_request: persistence_tx,
                acknowledgment: ack_tx,
                interrupt: false,
            })
            .unwrap();
        let persist = persistence_rx.await.unwrap();
        persist.send(true).unwrap();
        assert!(ack_rx.await.unwrap());
    });

    let result = runner
        .run_turn_with_inputs(vec!["do slow thing".into()], CancellationToken::new(), steer_rx)
        .await
        .unwrap();

    steer_task.await.unwrap();

    assert!(matches!(result, TurnResult::Completed { steps: 2, .. }));
    let messages = runner.messages();

    let tool_msg = messages
        .iter()
        .find(|m| m.role == Role::Tool)
        .expect("tool message must be recorded");
    assert!(tool_msg.tool_results[0].is_error);
    assert!(tool_msg.content.contains("interrupted by user steering"));
    assert!(messages.iter().any(|m| m.id == steer_id && m.content == "abort and steer"));
}

#[tokio::test]
async fn steer_queues_and_does_not_interrupt_subagent_tool_execution() {
    let dir = TempDir::new().unwrap();
    let config = RunnerConfig {
        max_steps: 5,
        parallel_tool_execution: false,
        max_provider_retries: 0,
        permission_mode: mahcode_core::PermissionMode::FullAccess,
    };
    let tool_log = Arc::new(Mutex::new(Vec::new()));
    let (mut runner, provider) = {
        let session = mahcode_core::Session::new("test-agent", "test-project", None);
        let provider = MockProvider::new("mock");
        let event_bus = mahcode_core::event::EventBus::default();
        let context_config = ContextConfig {
            system_prompt: Some("You are a helpful coding agent.".to_string()),
            instruction_files: vec![],
            workspace_root: dir.path().to_path_buf(),
            max_context_tokens: usize::MAX,
            model: Some("test-model".to_string()),
            thinking: None,
            inference_session_id: None,
        };
        let mut tools = mahcode_core::tool::ToolRegistry::new();
        // Subagent tool takes 100ms
        let mock_subagent = MockTool::new("subagent", "subagent finished successfully", Duration::from_millis(100), tool_log.clone());
        tools.register(Arc::new(mock_subagent));
        let context_assembler = ContextAssembler::new(context_config);
        let runner = SessionRunner::new(
            session,
            Arc::new(provider.clone()),
            tools,
            event_bus,
            context_assembler,
            config,
        );
        (runner, provider)
    };

    // Step 1: Assistant calls the subagent tool.
    provider.queue_turn(ScriptedTurn {
        content: vec!["delegating to subagent".into()],
        tool_calls: vec![ToolCall {
            id: "call-sub".into(),
            name: "subagent".into(),
            arguments: serde_json::json!({ "task": "work on db" }),
        }],
        ..Default::default()
    });
    // Step 2: Assistant responds after subagent completes and receives queued steer.
    provider.queue_turn(ScriptedTurn {
        content: vec!["subagent finished, now addressing queued steer".into()],
        ..Default::default()
    });

    let (steer_tx, steer_rx) = tokio::sync::mpsc::unbounded_channel();
    let steer_id = MessageId::new();

    let steer_task = tokio::spawn(async move {
        // Wait for subagent tool to be running
        tokio::time::sleep(Duration::from_millis(20)).await;
        let (ack_tx, ack_rx) = tokio::sync::oneshot::channel();
        let (persistence_tx, persistence_rx) = tokio::sync::oneshot::channel();
        steer_tx
            .send(SteerInput {
                id: steer_id,
                content: "queued note for after subagent".into(),
                skill_context: String::new(),
                persistence_request: persistence_tx,
                acknowledgment: ack_tx,
                interrupt: false,
            })
            .unwrap();
        let persist = persistence_rx.await.unwrap();
        persist.send(true).unwrap();
        assert!(ack_rx.await.unwrap());
    });

    let result = runner
        .run_turn_with_inputs(vec!["start subagent".into()], CancellationToken::new(), steer_rx)
        .await
        .unwrap();

    steer_task.await.unwrap();

    assert!(matches!(result, TurnResult::Completed { steps: 2, .. }));
    let messages = runner.messages();

    // Verify the subagent tool was NOT interrupted and completed successfully.
    let tool_msg = messages
        .iter()
        .find(|m| m.role == Role::Tool)
        .expect("tool message must be recorded");
    assert!(!tool_msg.tool_results[0].is_error, "subagent tool must not be errored");
    assert_eq!(tool_msg.tool_results[0].output, "subagent finished successfully");

    // Verify the steer was queued and delivered into history for step 2.
    assert!(messages.iter().any(|m| m.id == steer_id && m.content == "queued note for after subagent"));
}
