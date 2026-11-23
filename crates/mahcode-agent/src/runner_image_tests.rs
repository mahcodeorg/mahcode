//! Images returned by a tool (browser screenshots) must reach the next
//! provider request, not just the text output.

use super::{CancellationToken, ScriptedTurn, TurnResult, test_runner};
use mahcode_core::model::ImageAttachment;
use mahcode_core::tool::{AsyncTool, BoxFuture, ToolContext, ToolError};
use mahcode_core::{Role, ToolCall, ToolResult};
use serde_json::json;
use std::sync::Arc;
use tempfile::TempDir;

struct ScreenshotTool;

impl AsyncTool for ScreenshotTool {
    fn name(&self) -> &str {
        "screenshot"
    }
    fn description(&self) -> &str {
        "returns an image"
    }
    fn parameters_schema(&self) -> serde_json::Value {
        json!({"type": "object"})
    }
    fn execute<'a>(
        &'a self,
        _ctx: &'a ToolContext,
        call_id: &'a str,
        _params: serde_json::Value,
    ) -> BoxFuture<'a, Result<ToolResult, ToolError>> {
        Box::pin(async move {
            Ok(ToolResult {
                call_id: call_id.to_owned(),
                output: "Screenshot 1200x800".into(),
                is_error: false,
                images: vec![ImageAttachment { media_type: "image/jpeg".into(), data: "/9j/".into() }],
            })
        })
    }
}

#[tokio::test]
async fn tool_images_reach_the_next_request() {
    let dir = TempDir::new().unwrap();
    let (mut runner, provider, _bus) = test_runner(dir.path());
    provider.queue_turn(ScriptedTurn {
        tool_calls: vec![ToolCall { id: "call-1".into(), name: "screenshot".into(), arguments: json!({}) }],
        ..Default::default()
    });
    provider.queue_turn(ScriptedTurn { content: vec!["I see it.".into()], ..Default::default() });
    runner.tools_mut().register(Arc::new(ScreenshotTool));

    let result = runner.run_turn(Some("look"), CancellationToken::new()).await.unwrap();
    assert!(matches!(result, TurnResult::Completed { .. }));

    let requests = provider.requests();
    let tool_message = requests[1]
        .messages
        .iter()
        .find(|m| m.role == Role::Tool)
        .expect("tool result in the second request");
    assert_eq!(tool_message.tool_results[0].call_id, "call-1");
    assert_eq!(tool_message.tool_results[0].images.len(), 1);
    assert_eq!(tool_message.tool_results[0].images[0].media_type, "image/jpeg");
}
