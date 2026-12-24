//! Unit tests for the context assembler.
//!
//! Lives in a sibling file per the project's mandatory test-separation rule:
//! never at the bottom of `context.rs`.

use super::*;

use crate::context::{
    ContextAssembler, ContextConfig, MAX_TOOL_HISTORY_BYTES, MAX_TOOL_RESULT_BYTES,
    TOOL_OUTPUT_OMISSION_MARKER, TOOL_OUTPUT_TRUNCATION_MARKER,
};
use std::path::PathBuf;

use mahcode_provider::CompletionRequest;
use serde_json::json;
use tempfile::TempDir;

// ---------------------------------------------------------------------------
// Fixtures
// ---------------------------------------------------------------------------

fn test_session() -> Session {
    Session::new("test-agent", "test-project", None)
}

fn base_config(workspace_root: PathBuf) -> ContextConfig {
    ContextConfig {
        system_prompt: None,
        instruction_files: vec![],
        workspace_root,
        max_context_tokens: usize::MAX,
        model: Some("test-agent".to_string()),
        thinking: None,
        inference_session_id: None,
    }
}

fn assistant_with_thinking(session_id: SessionId) -> Message {
    Message::assistant(session_id, "The answer is 42.")
        .with_thinking("40 + 2 = 42".to_string())
        .with_token_usage(TokenUsage {
            cost_nanos: 0,
            list_cost_nanos: 0,
            input_tokens: 12,
            output_tokens: 3,
            reasoning_tokens: 6,
            cache_read_tokens: 0,
            cache_write_tokens: 0,
            ..Default::default()
        })
}

// ---------------------------------------------------------------------------
// Empty instructions
// ---------------------------------------------------------------------------

#[test]
fn test_assemble_with_empty_instructions() {
    let session = test_session();
    let assembler = ContextAssembler::new(base_config(PathBuf::from(".")));
    let request = assembler.assemble(&session, &[]).unwrap();

    assert_eq!(request.model, "test-agent");
    assert!(
        request.messages.is_empty(),
        "no system prompt or messages -> no messages"
    );
    assert!(request.tools.is_empty());
}

#[test]
fn test_assemble_with_system_prompt_only() {
    let session = test_session();
    let config = ContextConfig {
        system_prompt: Some("You are a helpful coding agent.".to_string()),
        ..base_config(PathBuf::from("."))
    };
    let assembler = ContextAssembler::new(config);
    let request = assembler.assemble(&session, &[]).unwrap();

    assert_eq!(request.messages.len(), 1);
    assert_eq!(request.messages[0].role, Role::System);
    assert!(request.messages[0].content.contains("helpful coding agent"));
}

// ---------------------------------------------------------------------------
// Loading instruction files from disk
// ---------------------------------------------------------------------------

#[test]
fn test_loads_instruction_files_from_disk() {
    let dir = TempDir::new().unwrap();
    std::fs::write(
        dir.path().join("AGENTS.md"),
        "Always run `cargo test` before committing.\n",
    )
    .unwrap();

    let session = test_session();
    let config = ContextConfig {
        system_prompt: Some("Base prompt.".to_string()),
        instruction_files: vec![PathBuf::from("AGENTS.md")],
        workspace_root: dir.path().to_path_buf(),
        max_context_tokens: usize::MAX,
        model: Some("test-model".to_string()),
        thinking: None,
        inference_session_id: None,
    };
    let assembler = ContextAssembler::new(config);
    let request = assembler.assemble(&session, &[]).unwrap();

    assert_eq!(request.messages.len(), 1);
    let content = &request.messages[0].content;
    assert!(content.contains("Base prompt."));
    assert!(content.contains("Always run `cargo test` before committing."));
    assert!(content.contains("--- AGENTS.md ---"));
}

#[test]
fn test_missing_instruction_file_is_skipped() {
    let dir = TempDir::new().unwrap();
    let session = test_session();
    let config = ContextConfig {
        system_prompt: Some("Base prompt.".to_string()),
        instruction_files: vec![PathBuf::from("does-not-exist.md")],
        workspace_root: dir.path().to_path_buf(),
        max_context_tokens: usize::MAX,
        model: Some("test-model".to_string()),
        thinking: None,
        inference_session_id: None,
    };
    let assembler = ContextAssembler::new(config);
    let request = assembler.assemble(&session, &[]).unwrap();

    // Missing optional files do not fail assembly.
    assert_eq!(request.messages.len(), 1);
    assert_eq!(request.messages[0].role, Role::System);
    assert_eq!(request.messages[0].content, "Base prompt.");
}

#[test]
fn test_multiple_instruction_files_are_concatenated_in_order() {
    let dir = TempDir::new().unwrap();
    std::fs::write(dir.path().join("AGENTS.md"), "first section\n").unwrap();
    std::fs::write(dir.path().join("RULES.md"), "second section\n").unwrap();

    let session = test_session();
    let config = ContextConfig {
        system_prompt: None,
        instruction_files: vec![PathBuf::from("AGENTS.md"), PathBuf::from("RULES.md")],
        workspace_root: dir.path().to_path_buf(),
        max_context_tokens: usize::MAX,
        model: Some("test-model".to_string()),
        thinking: None,
        inference_session_id: None,
    };
    let assembler = ContextAssembler::new(config);
    let request = assembler.assemble(&session, &[]).unwrap();

    let content = &request.messages[0].content;
    let first = content.find("first section").unwrap();
    let second = content.find("second section").unwrap();
    assert!(
        first < second,
        "instruction files concatenated in listed order"
    );
}

// ---------------------------------------------------------------------------
// Message translation and ordering
// ---------------------------------------------------------------------------

#[test]
fn test_translates_session_messages_in_order_preserving_thinking_and_usage() {
    let session = test_session();
    let user = Message::user(session.id, "what is 40 + 2?");
    let assistant = assistant_with_thinking(session.id);
    let tool_result = Message::tool(session.id, "call-1", "ok", false);

    let assembler = ContextAssembler::new(base_config(PathBuf::from("."))).with_messages(vec![
        user.clone(),
        assistant.clone(),
        tool_result.clone(),
    ]);
    let request = assembler.assemble(&session, &[]).unwrap();

    assert_eq!(request.messages.len(), 3);

    assert_eq!(request.messages[0].role, Role::User);
    assert_eq!(request.messages[0].content, "what is 40 + 2?");

    assert_eq!(request.messages[1].role, Role::Assistant);
    assert_eq!(request.messages[1].content, "The answer is 42.");
    assert_eq!(request.messages[1].thinking.as_deref(), Some("40 + 2 = 42"));
    assert_eq!(
        request.messages[1].token_usage,
        Some(TokenUsage {
            cost_nanos: 0,
            list_cost_nanos: 0,
            input_tokens: 12,
            output_tokens: 3,
            reasoning_tokens: 6,
            cache_read_tokens: 0,
            cache_write_tokens: 0,
            ..Default::default()
        })
    );

    assert_eq!(request.messages[2].role, Role::Tool);
    assert_eq!(request.messages[2].content, "ok");
}

#[test]
fn test_system_message_always_comes_first() {
    let session = test_session();
    let config = ContextConfig {
        system_prompt: Some("system first".to_string()),
        ..base_config(PathBuf::from("."))
    };
    let assembler = ContextAssembler::new(config)
        .with_messages(vec![Message::user(session.id, "user message")]);
    let request = assembler.assemble(&session, &[]).unwrap();

    assert_eq!(request.messages.len(), 2);
    assert_eq!(request.messages[0].role, Role::System);
    assert_eq!(request.messages[1].role, Role::User);
}

// ---------------------------------------------------------------------------
// Tool definition propagation
// ---------------------------------------------------------------------------

#[test]
fn test_tool_definitions_propagate_to_request() {
    let session = test_session();
    let tools = vec![
        ToolDefinition {
            name: "read".to_string(),
            description: "Read a file".to_string(),
            parameters: json!({ "type": "object" }),
        },
        ToolDefinition {
            name: "write".to_string(),
            description: "Write a file".to_string(),
            parameters: json!({ "type": "object" }),
        },
    ];

    let assembler = ContextAssembler::new(base_config(PathBuf::from(".")));
    let request = assembler.assemble(&session, &tools).unwrap();

    assert_eq!(request.tools, tools);
}

#[test]
fn assemble_propagates_inference_session_identity_when_configured() {
    let session = test_session();
    let config = ContextConfig {
        inference_session_id: Some("ses_test".to_string()),
        ..base_config(PathBuf::from("."))
    };
    let request = ContextAssembler::new(config)
        .assemble(&session, &[])
        .unwrap();
    assert_eq!(request.inference_session_id.as_deref(), Some("ses_test"));
}

// ---------------------------------------------------------------------------
// Context size guard
// ---------------------------------------------------------------------------

#[test]
fn test_context_too_large_returns_context_too_large() {
    let session = test_session();
    let config = ContextConfig {
        system_prompt: Some("x".repeat(1000)),
        max_context_tokens: 100,
        ..base_config(PathBuf::from("."))
    };
    let assembler = ContextAssembler::new(config);

    let err = assembler.assemble(&session, &[]).unwrap_err();
    match err {
        AgentError::ContextTooLarge {
            current_tokens,
            max_tokens,
        } => {
            assert!(current_tokens > max_tokens);
            assert_eq!(max_tokens, 100);
        }
        other => panic!("expected ContextTooLarge, got {other:?}"),
    }
}

#[test]
fn test_context_under_budget_succeeds() {
    let session = test_session();
    let config = ContextConfig {
        system_prompt: Some("short".to_string()),
        ..base_config(PathBuf::from("."))
    };
    let assembler = ContextAssembler::new(config);
    assert!(assembler.assemble(&session, &[]).is_ok());
}

#[test]
fn estimate_includes_schemas_and_counts_tool_output_once() {
    let session = test_session();
    let tool_message = Message::tool(session.id, "call-1", "same output", false);
    let mut assistant = Message::assistant(session.id, "answer").with_thinking("reasoning text");
    assistant.tool_calls.push(mahcode_core::ToolCall {
        id: "call-1".into(),
        name: "search".into(),
        arguments: json!({ "pattern": "needle" }),
    });
    let assembler = ContextAssembler::new(base_config(PathBuf::from(".")))
        .with_messages(vec![assistant, tool_message]);
    let tools = vec![ToolDefinition {
        name: "read".into(),
        description: "read a file".into(),
        parameters: json!({ "type": "object", "properties": { "path": { "type": "string" } } }),
    }];
    let request = assembler.assemble(&session, &tools).unwrap();

    let estimated = ContextAssembler::estimate_request_tokens(&request);
    let without_schema = ContextAssembler::estimate_request_tokens(&CompletionRequest::new(
        request.model.clone(),
        request.messages.clone(),
    ));
    assert!(
        estimated > without_schema,
        "tool schemas are part of the estimate"
    );

    let mut no_duplicate = request.messages[1].clone();
    no_duplicate.content.clear();
    let with_duplicate = ContextAssembler::estimate_request_tokens(&CompletionRequest::new(
        request.model.clone(),
        vec![request.messages[1].clone()],
    ));
    let without_duplicate = ContextAssembler::estimate_request_tokens(&CompletionRequest::new(
        request.model.clone(),
        vec![no_duplicate],
    ));
    assert_eq!(with_duplicate, without_duplicate);
    let mut unreasoned = request.messages.clone();
    unreasoned.iter_mut().for_each(|message| message.thinking = None);
    assert_eq!(
        ContextAssembler::estimate_request_tokens(&CompletionRequest::new(request.model.clone(), unreasoned)),
        without_schema,
        "reasoning traces are not sent back"
    );
}

#[test]
fn tool_history_is_bounded_on_a_copy_and_marks_truncated_output() {
    let session = test_session();
    let large = "x".repeat(MAX_TOOL_RESULT_BYTES + 10_000);
    let message = Message::tool(session.id, "call-1", large.clone(), false);
    let original = message.clone();
    let assembler =
        ContextAssembler::new(base_config(PathBuf::from("."))).with_messages(vec![message]);

    let request = assembler.assemble(&session, &[]).unwrap();
    let copied = &request.messages[0];
    assert!(copied.content.len() <= MAX_TOOL_RESULT_BYTES);
    assert!(copied.content.ends_with(TOOL_OUTPUT_TRUNCATION_MARKER));
    assert_eq!(copied.content, copied.tool_results[0].output);
    assert_eq!(original.content, large);
    assert_eq!(original.tool_results[0].output, large);
}

#[test]
fn tool_history_budget_prefers_latest_results_and_uses_utf8_safe_boundaries() {
    let session = test_session();
    let messages: Vec<Message> = (0..10)
        .map(|index| {
            Message::tool(
                session.id,
                format!("call-{index}"),
                "🦀".repeat(10_000),
                false,
            )
        })
        .collect();
    let original = messages.clone();
    let assembler = ContextAssembler::new(base_config(PathBuf::from("."))).with_messages(messages);

    let request = assembler.assemble(&session, &[]).unwrap();
    let copied = &request.messages;
    assert!(
        copied
            .iter()
            .any(|message| message.content.contains(TOOL_OUTPUT_OMISSION_MARKER))
    );
    assert!(copied[9].content.contains(TOOL_OUTPUT_TRUNCATION_MARKER));
    let output_bytes: usize = copied
        .iter()
        .map(|message| message.tool_results[0].output.len())
        .filter(|len| *len > TOOL_OUTPUT_OMISSION_MARKER.len())
        .sum();
    assert!(output_bytes <= MAX_TOOL_HISTORY_BYTES);
    for message in copied {
        assert!(std::str::from_utf8(message.content.as_bytes()).is_ok());
    }
    assert!(original[0].content.starts_with('🦀'));
    assert!(original[9].content.starts_with('🦀'));
}

#[test]
fn tool_history_bounds_content_only_and_result_only_records() {
    let session = test_session();
    let large = "z".repeat(MAX_TOOL_RESULT_BYTES + 1);
    let content_only = Message::tool(session.id, "content-only", large.clone(), false);
    let mut content_only = content_only;
    content_only.tool_results.clear();
    let result_only = Message::tool(session.id, "result-only", large, false);
    let mut result_only = result_only;
    result_only.content.clear();
    let original_content_only = content_only.clone();
    let original_result_only = result_only.clone();
    let assembler = ContextAssembler::new(base_config(PathBuf::from(".")))
        .with_messages(vec![content_only, result_only]);

    let request = assembler.assemble(&session, &[]).unwrap();
    assert!(request.messages[0].content.len() <= MAX_TOOL_RESULT_BYTES);
    assert!(
        request.messages[0]
            .content
            .ends_with(TOOL_OUTPUT_TRUNCATION_MARKER)
    );
    assert!(request.messages[1].tool_results[0].output.len() <= MAX_TOOL_RESULT_BYTES);
    assert!(
        request.messages[1].tool_results[0]
            .output
            .ends_with(TOOL_OUTPUT_TRUNCATION_MARKER)
    );
    assert!(original_content_only.tool_results.is_empty());
    assert!(original_result_only.content.is_empty());
}

#[test]
fn test_assembler_forwards_thinking_config() {
    let session = test_session();
    let mut config = base_config(PathBuf::from("."));
    config.thinking = Some(mahcode_provider::ThinkingConfig::for_effort("high"));
    let assembler = ContextAssembler::new(config);

    let request = assembler.assemble(&session, &[]).unwrap();
    assert_eq!(
        request.thinking,
        Some(mahcode_provider::ThinkingConfig::for_effort("high"))
    );
}

#[test]
fn test_request_carries_model_image_support() {
    let session = test_session();
    let assembler = ContextAssembler::new(base_config(PathBuf::from(".")));
    assert!(assembler.assemble(&session, &[]).unwrap().supports_images);
    let assembler = assembler.with_supports_images(false);
    assert!(!assembler.assemble(&session, &[]).unwrap().supports_images);
}
