//! Unit tests for the asynchronous tool module.
//!
//! Lives in a sibling file per the project's mandatory test-separation rule:
//! never at the bottom of `tool.rs`.

use super::*;

use crate::model::{MessageId, SessionId, ToolCall, ToolResult};

use serde_json::json;
use std::path::PathBuf;

// ---------------------------------------------------------------------------
// Mock tool fixture
// ---------------------------------------------------------------------------

/// Mock tool that echoes back the `text` parameter.
struct EchoTool;

impl AsyncTool for EchoTool {
    fn name(&self) -> &str {
        "echo"
    }

    fn description(&self) -> &str {
        "Echoes back the `text` parameter."
    }

    fn parameters_schema(&self) -> serde_json::Value {
        json!({
            "type": "object",
            "properties": {
                "text": { "type": "string" }
            },
            "required": ["text"]
        })
    }

    fn execute<'a>(
        &'a self,
        ctx: &'a ToolContext,
        call_id: &'a str,
        params: serde_json::Value,
    ) -> BoxFuture<'a, Result<ToolResult, ToolError>> {
        Box::pin(async move {
            if ctx.is_cancelled() {
                return Err(ToolError::Cancelled);
            }
            let text = params
                .get("text")
                .and_then(|value| value.as_str())
                .ok_or_else(|| {
                    ToolError::InvalidArguments("missing 'text' parameter".to_string())
                })?;
            Ok(ToolResult {
                call_id: call_id.to_string(),
                output: text.to_string(),
                is_error: false,
                images: Vec::new(),
            })
        })
    }
}

/// Build a registered `Arc<dyn AsyncTool>` echo tool.
fn echo_tool() -> Arc<dyn AsyncTool> {
    Arc::new(EchoTool)
}

/// Build a fresh [`ToolContext`] with cancellation not requested.
fn test_context() -> ToolContext {
    ToolContext::new(
        SessionId::new(),
        MessageId::new(),
        PathBuf::from("/tmp/mahcode-tool-tests"),
    )
}

/// Build a sample [`ToolCall`] targeting the echo tool.
fn echo_call(text: &str) -> ToolCall {
    ToolCall {
        id: "call-1".to_string(),
        name: "echo".to_string(),
        arguments: json!({ "text": text }),
    }
}

// ---------------------------------------------------------------------------
// Mock tool implementation
// ---------------------------------------------------------------------------

#[test]
fn echo_tool_trait_methods() {
    let tool = EchoTool;
    assert_eq!(tool.name(), "echo");
    assert_eq!(tool.description(), "Echoes back the `text` parameter.");
    assert_eq!(
        tool.parameters_schema(),
        json!({
            "type": "object",
            "properties": {
                "text": { "type": "string" }
            },
            "required": ["text"]
        })
    );
}

#[test]
fn echo_tool_definition_composition() {
    let tool = EchoTool;
    let definition = tool.definition();
    assert_eq!(definition.name, "echo");
    assert_eq!(definition.description, "Echoes back the `text` parameter.");
    assert_eq!(
        definition.parameters,
        json!({
            "type": "object",
            "properties": {
                "text": { "type": "string" }
            },
            "required": ["text"]
        })
    );
}

#[tokio::test]
async fn echo_tool_executes_successfully() {
    let tool = EchoTool;
    let ctx = test_context();

    let result = tool
        .execute(&ctx, "call-1", json!({ "text": "hello" }))
        .await
        .expect("echo should succeed");

    assert_eq!(result.call_id, "call-1");
    assert_eq!(result.output, "hello");
    assert!(!result.is_error);
}

#[tokio::test]
async fn echo_tool_rejects_invalid_arguments() {
    let tool = EchoTool;
    let ctx = test_context();

    let err = tool
        .execute(&ctx, "call-1", json!({ "nope": 1 }))
        .await
        .unwrap_err();

    assert!(matches!(err, ToolError::InvalidArguments(_)));
    assert_eq!(
        err.to_string(),
        "invalid tool arguments: missing 'text' parameter"
    );
}

#[tokio::test]
async fn echo_tool_respects_cancellation() {
    let tool = EchoTool;
    let ctx = test_context();
    ctx.cancel();

    let err = tool
        .execute(&ctx, "call-1", json!({ "text": "ignored" }))
        .await
        .unwrap_err();

    assert_eq!(err, ToolError::Cancelled);
}

// ---------------------------------------------------------------------------
// ToolContext
// ---------------------------------------------------------------------------

#[test]
fn tool_context_cancellation_flag() {
    let ctx = test_context();
    assert!(!ctx.is_cancelled());

    ctx.cancel();
    assert!(ctx.is_cancelled());
}

// ---------------------------------------------------------------------------
// ToolRegistry
// ---------------------------------------------------------------------------

#[test]
fn registry_register_get_has_list() {
    let mut registry = ToolRegistry::new();

    assert!(!registry.has("echo"));
    assert!(registry.get("echo").is_none());
    assert!(registry.list().is_empty());

    registry.register(echo_tool());

    assert!(registry.has("echo"));
    let fetched = registry.get("echo").expect("echo is registered");
    assert_eq!(fetched.name(), "echo");

    let tools = registry.list();
    assert_eq!(tools.len(), 1);
    assert_eq!(tools[0].name(), "echo");

    let definitions = registry.definitions();
    assert_eq!(definitions.len(), 1);
    assert_eq!(definitions[0].name, "echo");
    assert_eq!(
        definitions[0].description,
        "Echoes back the `text` parameter."
    );
}

#[test]
fn registry_default_is_empty() {
    let registry: ToolRegistry = Default::default();
    assert!(registry.list().is_empty());
    assert!(!registry.has("anything"));
}

// ---------------------------------------------------------------------------
// Helper: second mock tool sharing a name with `EchoTool`
// ---------------------------------------------------------------------------

/// Mock tool that deliberately shares the `"echo"` name to test overwrite.
struct OtherEchoTool;

impl AsyncTool for OtherEchoTool {
    fn name(&self) -> &str {
        "echo"
    }

    fn description(&self) -> &str {
        "a different echo"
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
        Box::pin(
            async move { unreachable!("other echo tool should not be called in overwrite test") },
        )
    }
}

#[test]
fn registry_register_overwrites_by_name() {
    let mut registry = ToolRegistry::new();
    registry.register(echo_tool());

    registry.register(Arc::new(OtherEchoTool));
    assert_eq!(registry.list().len(), 1);
    assert_eq!(
        registry.get("echo").unwrap().description(),
        "a different echo"
    );
}

#[tokio::test]
async fn registry_execute_returns_success() {
    let mut registry = ToolRegistry::new();
    registry.register(echo_tool());

    let ctx = test_context();
    let result = registry.execute(&ctx, &echo_call("hello")).await.unwrap();

    assert_eq!(result.call_id, "call-1");
    assert_eq!(result.output, "hello");
    assert!(!result.is_error);
}

#[tokio::test]
async fn registry_execute_returns_not_found() {
    let registry = ToolRegistry::new();
    let ctx = test_context();
    let call = ToolCall {
        id: "call-2".to_string(),
        name: "missing".to_string(),
        arguments: json!({}),
    };

    let err = registry.execute(&ctx, &call).await.unwrap_err();
    assert_eq!(err, ToolError::NotFound("missing".to_string()));
    assert_eq!(err.to_string(), "tool not found: missing");
}

#[tokio::test]
async fn registry_execute_returns_cancelled() {
    let mut registry = ToolRegistry::new();
    registry.register(echo_tool());

    let ctx = test_context();
    ctx.cancel();

    let err = registry
        .execute(&ctx, &echo_call("ignored"))
        .await
        .unwrap_err();

    assert_eq!(err, ToolError::Cancelled);
    assert!(matches!(err, ToolError::Cancelled));
}

// ---------------------------------------------------------------------------
// ToolError serialization and display
// ---------------------------------------------------------------------------

#[test]
fn tool_error_display_formatting() {
    assert_eq!(
        ToolError::InvalidArguments("bad json".to_string()).to_string(),
        "invalid tool arguments: bad json"
    );
    assert_eq!(
        ToolError::ExecutionFailed("boom".to_string()).to_string(),
        "tool execution failed: boom"
    );
    assert_eq!(
        ToolError::NotFound("nope".to_string()).to_string(),
        "tool not found: nope"
    );
    assert_eq!(ToolError::Cancelled.to_string(), "tool execution cancelled");
    assert_eq!(
        ToolError::PermissionRequired {
            canonical_path: "/Users/test/.config/file".to_string(),
            suggested_directory: "/Users/test/.config".to_string(),
            capability: PermissionCapability::Read,
        }
        .to_string(),
        "permission required: read access to /Users/test/.config/file"
    );
    assert_eq!(
        ToolError::PermissionDenied {
            canonical_path: "/Users/test/.config/file".to_string(),
            capability: PermissionCapability::Write,
        }
        .to_string(),
        "permission denied: write access to /Users/test/.config/file"
    );
    assert_eq!(
        ToolError::Internal("panic".to_string()).to_string(),
        "internal error: panic"
    );
}

#[test]
fn tool_error_serde_round_trip() {
    let cases = [
        ToolError::InvalidArguments("x".to_string()),
        ToolError::ExecutionFailed("y".to_string()),
        ToolError::NotFound("z".to_string()),
        ToolError::Cancelled,
        ToolError::PermissionRequired {
            canonical_path: "/outside/file".to_string(),
            suggested_directory: "/outside".to_string(),
            capability: PermissionCapability::Read,
        },
        ToolError::PermissionDenied {
            canonical_path: "/outside/file".to_string(),
            capability: PermissionCapability::Write,
        },
        ToolError::Internal("w".to_string()),
    ];

    for original in cases {
        let json = serde_json::to_string(&original).expect("serializes");
        let back: ToolError = serde_json::from_str(&json).expect("deserializes");
        assert_eq!(back, original);
    }
}

#[test]
fn permission_grant_only_covers_descendants_for_its_capability() {
    let grant = PermissionGrant {
        canonical_directory: std::path::PathBuf::from("/home/user/skills"),
        capability: PermissionCapability::Read,
    };
    assert!(grant.covers(
        std::path::Path::new("/home/user/skills/review/SKILL.md"),
        PermissionCapability::Read
    ));
    assert!(!grant.covers(
        std::path::Path::new("/home/user/skills-archive/SKILL.md"),
        PermissionCapability::Read
    ));
    assert!(!grant.covers(
        std::path::Path::new("/home/user/skills/review/SKILL.md"),
        PermissionCapability::Write
    ));
}

#[test]
fn write_grant_also_covers_reads() {
    let grant = PermissionGrant {
        canonical_directory: std::path::PathBuf::from("/private/tmp"),
        capability: PermissionCapability::Write,
    };
    let target = std::path::Path::new("/private/tmp/deepdive.png");
    assert!(grant.covers(target, PermissionCapability::Read));
    assert!(grant.covers(target, PermissionCapability::Write));
    assert!(!grant.covers(target, PermissionCapability::Automation));
}

// ---------------------------------------------------------------------------
// ToolDefinition JSON serialization
// ---------------------------------------------------------------------------

#[test]
fn tool_definition_serializes_matching_schema() {
    let definition = ToolDefinition {
        name: "read".to_string(),
        description: "Read a file from disk.".to_string(),
        parameters: json!({
            "type": "object",
            "properties": {
                "path": { "type": "string" },
                "limit": { "type": "integer" }
            },
            "required": ["path"]
        }),
    };

    let serialized = serde_json::to_string(&definition).expect("serializes");
    let deserialized: ToolDefinition = serde_json::from_str(&serialized).expect("deserializes");
    assert_eq!(deserialized, definition);

    // Spot-check the wire shape.
    let value: serde_json::Value = serde_json::from_str(&serialized).unwrap();
    assert_eq!(value["name"], "read");
    assert_eq!(value["description"], "Read a file from disk.");
    assert_eq!(value["parameters"]["required"][0], "path");
}
