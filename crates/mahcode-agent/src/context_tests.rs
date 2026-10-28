//! Unit tests for the context assembler.
//!
//! Lives in a sibling file per the project's mandatory test-separation rule:
//! never at the bottom of `context.rs`.

use super::*;

use crate::context::{ContextAssembler, ContextConfig};
use std::path::PathBuf;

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
    }
}

fn assistant_with_thinking(session_id: SessionId) -> Message {
    Message::assistant(session_id, "The answer is 42.")
        .with_thinking("40 + 2 = 42".to_string())
        .with_token_usage(TokenUsage {
            input_tokens: 12,
            output_tokens: 3,
            reasoning_tokens: 6,
            cache_read_tokens: 0,
            cache_write_tokens: 0,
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
            input_tokens: 12,
            output_tokens: 3,
            reasoning_tokens: 6,
            cache_read_tokens: 0,
            cache_write_tokens: 0,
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
