use super::{MockProvider, MockTool, ScriptedTurn, TurnResult};
use crate::context::{ContextAssembler, ContextConfig};
use crate::runner::{CancellationToken, RunnerConfig, SessionRunner};
use crate::{Message, Session};
use mahcode_core::{EventBus, SystemEvent, ToolCall, tool::ToolRegistry};
use mahcode_provider::LlmProvider;
use serde_json::json;
use std::sync::{Arc, Mutex};

#[tokio::test]
async fn unknown_model_context_skips_automatic_compaction_without_error_event() {
    let workspace = tempfile::tempdir().unwrap();
    let session = Session::new("manager", "project", None);
    let assembler = ContextAssembler::new(ContextConfig {
        system_prompt: Some("core profile instruction".into()),
        instruction_files: vec![],
        workspace_root: workspace.path().to_path_buf(),
        max_context_tokens: usize::MAX,
        model: Some("custom/model".into()),
        thinking: None,
        inference_session_id: None,
    })
    .with_messages(vec![Message::user(session.id, "x".repeat(4_000))]);
    let provider = MockProvider::new("custom/model");
    provider.queue_turn(ScriptedTurn {
        content: vec!["Continued without compaction.".into()],
        ..ScriptedTurn::default()
    });
    let bus = EventBus::default();
    let mut events = bus.subscribe();
    let mut runner = SessionRunner::new(
        session,
        Arc::new(provider.clone()) as Arc<dyn LlmProvider>,
        ToolRegistry::new(),
        bus,
        assembler,
        RunnerConfig::default(),
    );

    runner
        .run_turn(None, CancellationToken::new())
        .await
        .unwrap();

    assert_eq!(provider.requests().len(), 1);
    while let Ok(event) = events.try_recv() {
        assert!(!matches!(
            event,
            SystemEvent::ErrorOccurred { message, .. }
                if message.contains("context window is unknown")
        ));
    }
}

#[tokio::test]
async fn automatic_compaction_persists_checkpoint_and_injects_continuation() {
    let workspace = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(workspace.path().join(".mc")).unwrap();
    std::fs::write(
        workspace.path().join(".mc/compact.md"),
        "---\ncontext_limit: 500\n---\nKeep the key state.",
    )
    .unwrap();

    let session = Session::new("manager", "project", None);
    let mut history = vec![Message::user(session.id, "x".repeat(4_000))];
    history.extend((0..3).map(|index| Message::user(session.id, format!("recent {index}"))));
    let assembler = ContextAssembler::new(ContextConfig {
        system_prompt: Some("core profile instruction".into()),
        instruction_files: vec![],
        workspace_root: workspace.path().to_path_buf(),
        max_context_tokens: usize::MAX,
        model: Some("test-model".into()),
        thinking: None,
        inference_session_id: None,
    })
    .with_messages(history);
    let provider = MockProvider::new("test");
    provider.queue_turn(ScriptedTurn {
        content: vec!["A short continuation checkpoint.".into()],
        ..ScriptedTurn::default()
    });
    provider.queue_turn(ScriptedTurn {
        content: vec!["Continuing from the checkpoint.".into()],
        ..ScriptedTurn::default()
    });
    let persisted = Arc::new(Mutex::new(Vec::new()));
    let sink = Arc::clone(&persisted);
    let bus = EventBus::default();
    let mut events = bus.subscribe();
    let mut runner = SessionRunner::new(
        session.clone(),
        Arc::new(provider.clone()) as Arc<dyn LlmProvider>,
        ToolRegistry::new(),
        bus.clone(),
        assembler,
        RunnerConfig::default(),
    )
    .with_checkpoint_persister(Arc::new(move |messages| {
        *sink.lock().unwrap() = messages.to_vec();
        Ok(())
    }));

    assert!(matches!(
        runner
            .run_turn(None, CancellationToken::new())
            .await
            .unwrap(),
        TurnResult::Completed { .. }
    ));

    let requests = provider.requests();
    assert_eq!(requests.len(), 2);
    assert!(requests[0].tools.is_empty());
    assert_eq!(requests[0].model, "test-model");
    assert!(
        requests[0].messages[0]
            .content
            .contains("triggered automatic")
    );
    let active_request = &requests[1];
    assert!(
        active_request
            .messages
            .iter()
            .any(|message| { message.content.starts_with("<conversation-checkpoint>") })
    );
    assert!(
        active_request
            .messages
            .iter()
            .any(|message| message.role == mahcode_core::Role::User)
    );
    assert!(active_request.messages.iter().any(|message| {
        message
            .content
            .contains("Automatic context compaction occurred")
    }));
    assert!(
        active_request
            .messages
            .iter()
            .any(|message| { message.content == "core profile instruction" })
    );
    let persisted = persisted.lock().unwrap();
    assert_eq!(persisted.len(), 3);
    assert_eq!(persisted[0].role, mahcode_core::Role::Assistant);
    assert!(
        persisted[1]
            .content
            .starts_with("<conversation-checkpoint>")
    );
    assert_eq!(persisted[1].role, mahcode_core::Role::System);
    assert!(
        persisted[2]
            .content
            .contains("Automatic context compaction occurred")
    );
    assert_eq!(persisted[2].role, mahcode_core::Role::System);
    assert!(
        runner
            .messages()
            .iter()
            .any(|message| { message.content.starts_with("<conversation-checkpoint>") })
    );
    drop(requests);
    assert!(matches!(
        events.try_recv(),
        Ok(SystemEvent::CompactionStarted { session_id }) if session_id == session.id
    ));
    let next = std::iter::from_fn(|| events.try_recv().ok())
        .find(|event| !matches!(event, SystemEvent::SessionSummaryProgress { .. }));
    assert!(matches!(
        next,
        Some(SystemEvent::CompactionCompleted { .. })
    ));
}

#[tokio::test]
async fn system_only_reloaded_checkpoint_gets_ephemeral_provider_turn() {
    let workspace = tempfile::tempdir().unwrap();
    let session = Session::new("manager", "project", None);
    let checkpoint = Message::system(
        session.id,
        "<conversation-checkpoint>recent task state</conversation-checkpoint>",
    );
    let continuation = Message::system(
        session.id,
        "Automatic context compaction occurred. Rehydrate the checkpoint and continue.",
    );
    let assembler = ContextAssembler::new(ContextConfig {
        system_prompt: Some("core profile instruction".into()),
        instruction_files: vec![],
        workspace_root: workspace.path().to_path_buf(),
        max_context_tokens: usize::MAX,
        model: Some("test-model".into()),
        thinking: None,
        inference_session_id: None,
    })
    .with_messages(vec![checkpoint, continuation]);
    let provider = MockProvider::new("test-model");
    provider.queue_turn(ScriptedTurn {
        content: vec!["Resumed the task.".into()],
        ..ScriptedTurn::default()
    });
    let mut runner = SessionRunner::new(
        session,
        Arc::new(provider.clone()) as Arc<dyn LlmProvider>,
        ToolRegistry::new(),
        EventBus::default(),
        assembler,
        RunnerConfig::default(),
    );

    runner
        .run_turn(None, CancellationToken::new())
        .await
        .unwrap();

    let request = &provider.requests()[0];
    assert!(request.messages.iter().any(|message| {
        matches!(
            message.role,
            mahcode_core::Role::User | mahcode_core::Role::Assistant
        )
    }));
    assert!(request.messages.iter().any(|message| {
        message.role == mahcode_core::Role::System
            && message
                .content
                .starts_with("Automatic context compaction occurred.")
    }));
}

#[tokio::test]
async fn reloaded_checkpoint_inserts_ephemeral_user_before_assistant_tool_history() {
    let workspace = tempfile::tempdir().unwrap();
    let session = Session::new("manager", "project", None);
    let mut assistant_tool_call = Message::assistant(session.id, "Inspecting the checkpoint.");
    assistant_tool_call.tool_calls = vec![ToolCall {
        id: "reload-inspect".into(),
        name: "inspect".into(),
        arguments: json!({}),
    }];
    let assembler = ContextAssembler::new(ContextConfig {
        system_prompt: Some("core profile instruction".into()),
        instruction_files: vec![],
        workspace_root: workspace.path().to_path_buf(),
        max_context_tokens: usize::MAX,
        model: Some("test-model".into()),
        thinking: None,
        inference_session_id: None,
    })
    .with_messages(vec![
        Message::system(
            session.id,
            "<conversation-checkpoint>reloaded state</conversation-checkpoint>",
        ),
        assistant_tool_call,
        Message::tool(session.id, "reload-inspect", "inspection result", false),
        Message::user(session.id, "A later user message after reload."),
    ]);
    let provider = MockProvider::new("test-model");
    provider.queue_turn(ScriptedTurn {
        content: vec!["Resumed after reload.".into()],
        ..ScriptedTurn::default()
    });
    let mut runner = SessionRunner::new(
        session,
        Arc::new(provider.clone()) as Arc<dyn LlmProvider>,
        ToolRegistry::new(),
        EventBus::default(),
        assembler,
        RunnerConfig::default(),
    );

    runner
        .run_turn(None, CancellationToken::new())
        .await
        .unwrap();

    let requests = provider.requests();
    let messages = &requests[0].messages;
    let checkpoint_index = messages
        .iter()
        .position(|message| message.content.starts_with("<conversation-checkpoint>"))
        .unwrap();
    let continuation_user_index = messages
        .iter()
        .position(|message| {
            message.role == mahcode_core::Role::User
                && message
                    .content
                    .contains("Continue the active task from the compacted checkpoint")
        })
        .unwrap();
    let tool_call_index = messages
        .iter()
        .position(|message| {
            message.role == mahcode_core::Role::Assistant && !message.tool_calls.is_empty()
        })
        .unwrap();
    let later_user_index = messages
        .iter()
        .position(|message| message.content == "A later user message after reload.")
        .unwrap();

    assert!(checkpoint_index < continuation_user_index);
    assert!(continuation_user_index < tool_call_index);
    assert!(tool_call_index < later_user_index);
    assert!(!runner.messages().iter().any(|message| {
        message
            .content
            .contains("Continue the active task from the compacted checkpoint")
    }));
}

#[tokio::test]
async fn automatic_continuation_marker_is_sent_once_across_tool_steps() {
    let workspace = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(workspace.path().join(".mc")).unwrap();
    std::fs::write(
        workspace.path().join(".mc/compact.md"),
        "---\ncontext_limit: 500\n---\nKeep the key state.",
    )
    .unwrap();

    let session = Session::new("manager", "project", None);
    let history = vec![Message::user(session.id, "x".repeat(4_000))];
    let assembler = ContextAssembler::new(ContextConfig {
        system_prompt: Some("core profile instruction".into()),
        instruction_files: vec![],
        workspace_root: workspace.path().to_path_buf(),
        max_context_tokens: usize::MAX,
        model: Some("test-model".into()),
        thinking: None,
        inference_session_id: None,
    })
    .with_messages(history);
    let provider = MockProvider::new("test");
    provider.queue_turn(ScriptedTurn {
        content: vec!["A short continuation checkpoint.".into()],
        ..ScriptedTurn::default()
    });
    provider.queue_turn(ScriptedTurn {
        tool_calls: vec![ToolCall {
            id: "continue-tool-1".into(),
            name: "inspect".into(),
            arguments: json!({}),
        }],
        ..ScriptedTurn::default()
    });
    provider.queue_turn(ScriptedTurn {
        tool_calls: vec![ToolCall {
            id: "continue-tool-2".into(),
            name: "inspect".into(),
            arguments: json!({}),
        }],
        ..ScriptedTurn::default()
    });
    provider.queue_turn(ScriptedTurn {
        content: vec!["Continued after inspection.".into()],
        ..ScriptedTurn::default()
    });

    let persisted = Arc::new(Mutex::new(Vec::new()));
    let persisted_sink = Arc::clone(&persisted);
    let mut runner = SessionRunner::new(
        session,
        Arc::new(provider.clone()) as Arc<dyn LlmProvider>,
        ToolRegistry::new(),
        EventBus::default(),
        assembler,
        RunnerConfig::default(),
    )
    .with_checkpoint_persister(Arc::new(move |messages| {
        *persisted_sink.lock().unwrap() = messages.to_vec();
        Ok(())
    }));
    runner.tools_mut().register(Arc::new(MockTool::new(
        "inspect",
        "inspection result",
        std::time::Duration::ZERO,
        Arc::new(Mutex::new(Vec::new())),
    )));

    runner
        .run_turn(None, CancellationToken::new())
        .await
        .unwrap();

    let requests = provider.requests();
    assert_eq!(requests.len(), 4);
    assert!(requests[1].messages.iter().any(|message| {
        message
            .content
            .contains("Automatic context compaction occurred")
    }));
    assert!(requests[2..].iter().all(|request| {
        !request.messages.iter().any(|message| {
            message
                .content
                .contains("Automatic context compaction occurred")
        })
    }));
    for request in &requests[1..] {
        let continuation_user_index = request
            .messages
            .iter()
            .position(|message| {
                message.role == mahcode_core::Role::User
                    && message
                        .content
                        .contains("Continue the active task from the compacted checkpoint")
            })
            .expect("ephemeral continuation turn remains in every request");
        if let Some(tool_call_index) = request.messages.iter().position(|message| {
            message.role == mahcode_core::Role::Assistant && !message.tool_calls.is_empty()
        }) {
            assert!(
                continuation_user_index < tool_call_index,
                "continuation user turn must precede assistant tool calls"
            );
        }
    }
    assert!(persisted.lock().unwrap().iter().any(|message| {
        message
            .content
            .contains("Automatic context compaction occurred")
    }));
    assert!(runner.messages().iter().any(|message| {
        message
            .content
            .contains("Automatic context compaction occurred")
    }));
    assert!(!persisted.lock().unwrap().iter().any(|message| {
        message
            .content
            .contains("Continue the active task from the compacted checkpoint")
    }));
    assert!(!runner.messages().iter().any(|message| {
        message
            .content
            .contains("Continue the active task from the compacted checkpoint")
    }));
}

#[tokio::test]
async fn automatic_compaction_stays_disabled_when_model_limit_is_unknown() {
    let workspace = tempfile::tempdir().unwrap();
    let session = Session::new("manager", "project", None);
    let history = vec![Message::user(session.id, "x".repeat(4_000))];
    let assembler = ContextAssembler::new(ContextConfig {
        system_prompt: Some("profile".into()),
        instruction_files: vec![],
        workspace_root: workspace.path().to_path_buf(),
        max_context_tokens: usize::MAX,
        model: Some("test-model".into()),
        thinking: None,
        inference_session_id: None,
    })
    .with_messages(history);
    let provider = MockProvider::new("test");
    provider.queue_turn(ScriptedTurn {
        content: vec!["done".into()],
        ..ScriptedTurn::default()
    });
    let mut runner = SessionRunner::new(
        session.clone(),
        Arc::new(provider.clone()) as Arc<dyn LlmProvider>,
        ToolRegistry::new(),
        EventBus::default(),
        assembler,
        RunnerConfig::default(),
    );
    runner
        .run_turn(None, CancellationToken::new())
        .await
        .unwrap();
    assert_eq!(provider.requests().len(), 1);
}

#[tokio::test]
async fn automatic_compaction_bounds_huge_tool_output_before_synthesis() {
    let workspace = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(workspace.path().join(".mc")).unwrap();
    std::fs::write(
        workspace.path().join(".mc/compact.md"),
        "---\ncontext_limit: 100\n---\nKeep the key state.",
    )
    .unwrap();
    let session = Session::new("manager", "project", None);
    let giant_output = "sensitive tool output ".repeat(20_000);
    let assembler = ContextAssembler::new(ContextConfig {
        system_prompt: Some("profile".into()),
        instruction_files: vec![],
        workspace_root: workspace.path().to_path_buf(),
        max_context_tokens: usize::MAX,
        model: Some("test-model".into()),
        thinking: None,
        inference_session_id: None,
    })
    .with_messages(vec![Message::tool(
        session.id,
        "call_1",
        &giant_output,
        false,
    )]);
    let provider = MockProvider::new("test");
    provider.queue_turn(ScriptedTurn {
        content: vec!["A concise checkpoint.".into()],
        ..ScriptedTurn::default()
    });
    provider.queue_turn(ScriptedTurn {
        content: vec!["done".into()],
        ..ScriptedTurn::default()
    });
    let mut runner = SessionRunner::new(
        session,
        Arc::new(provider.clone()) as Arc<dyn LlmProvider>,
        ToolRegistry::new(),
        EventBus::default(),
        assembler,
        RunnerConfig::default(),
    )
    .with_model_context_window(Some(10_000));

    runner
        .run_turn(None, CancellationToken::new())
        .await
        .unwrap();

    let requests = provider.requests();
    assert_eq!(requests.len(), 2);
    let synthesized = &requests[0].messages[1];
    assert!(synthesized.tool_results[0].output.len() <= 32 * 1024);
    assert!(
        synthesized.tool_results[0]
            .output
            .contains("Tool output truncated")
    );
}
