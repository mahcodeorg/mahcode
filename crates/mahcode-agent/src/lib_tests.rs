//! Unit tests for the `mahcode-agent` crate root.
//!
//! Lives in a sibling file per the project's mandatory test-separation rule:
//! never at the bottom of `lib.rs`.

use super::*;

#[test]
fn test_core_model_types_are_reexported() {
    let session = Session::new("coder", "mahcode", None);
    let message = Message::user(session.id, "hello world");

    assert_eq!(message.role, Role::User);
    assert_eq!(message.session_id, session.id);
    assert_eq!(message.content, "hello world");
    assert!(message.thinking.is_none());
    assert!(message.token_usage.is_none());

    // ToolDefinition flows through from mahcode-core too.
    let _definition = ToolDefinition {
        name: "grep".to_string(),
        description: "Search files".to_string(),
        parameters: serde_json::json!({ "type": "object" }),
    };
}

#[test]
fn test_agent_error_display_strings() {
    assert_eq!(AgentError::Cancelled.to_string(), "cancelled");

    assert_eq!(
        AgentError::ToolNotFound("grep".to_string()).to_string(),
        "tool not found: grep"
    );
    assert_eq!(
        AgentError::ToolExecution("exit code 1".to_string()).to_string(),
        "tool execution failed: exit code 1"
    );
    assert_eq!(
        AgentError::MaxStepsExceeded(10).to_string(),
        "max steps exceeded (10)"
    );
    assert_eq!(
        AgentError::CompactionFailed("summary too long".to_string()).to_string(),
        "compaction failed: summary too long"
    );
    assert_eq!(
        AgentError::SubagentError("child crashed".to_string()).to_string(),
        "subagent error: child crashed"
    );
    assert_eq!(
        AgentError::OverseerError("plan rejected".to_string()).to_string(),
        "overseer error: plan rejected"
    );
    assert_eq!(
        AgentError::ContextTooLarge {
            current_tokens: 12_000,
            max_tokens: 8_192,
        }
        .to_string(),
        "context too large: 12000 tokens > 8192 max"
    );
}

#[test]
fn test_provider_error_converts_into_agent_error() {
    let provider_err = mahcode_provider::error::ProviderError::RateLimit("slow down".into());
    let agent_err: AgentError = provider_err.into();
    assert!(matches!(agent_err, AgentError::Provider(_)));
}

#[test]
fn test_io_and_serialization_errors_convert_into_agent_error() {
    let io_err: AgentError = std::io::Error::new(std::io::ErrorKind::NotFound, "missing").into();
    assert!(matches!(io_err, AgentError::Io(_)));

    let serde_err: AgentError = serde_json::from_str::<serde_json::Value>("not json")
        .unwrap_err()
        .into();
    assert!(matches!(serde_err, AgentError::Serialization(_)));
}
