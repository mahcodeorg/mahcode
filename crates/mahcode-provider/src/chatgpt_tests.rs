//! Tests for ChatGPT Responses request mapping and stream terminal handling.

use mahcode_core::{Message, SessionId, ToolCall, ToolDefinition, ToolResult};
use serde_json::json;

use super::*;

#[test]
fn request_uses_responses_contract_and_maps_system_to_developer() {
    let session = SessionId::new();
    let request = CompletionRequest::new(
        "gpt-test",
        vec![
            Message::system(session, "instructions"),
            Message::user(session, "hello"),
        ],
    )
    .with_temperature(0.3)
    .with_max_tokens(100);
    let body = ChatGptProvider::build_request_body(&request);
    assert_eq!(body["model"], "gpt-test");
    assert_eq!(body["store"], false);
    assert_eq!(body["stream"], true);
    assert_eq!(body["input"][0]["role"], "developer");
    assert_eq!(body["input"][1]["role"], "user");
    assert!(
        body["input"]
            .as_array()
            .unwrap()
            .iter()
            .all(|m| m["role"] != "system")
    );
    assert!(body.get("temperature").is_none());
    assert!(body.get("max_output_tokens").is_none());
}

#[test]
fn request_maps_tool_definitions_to_responses_function_tools() {
    let tool = ToolDefinition {
        name: "read".into(),
        description: "read a file".into(),
        parameters: json!({"type":"object"}),
    };
    let body = ChatGptProvider::build_request_body(
        &CompletionRequest::new("slug", vec![]).with_tools(vec![tool]),
    );
    assert!(body.get("tools").is_none());
    assert_eq!(body["input"][0]["type"], "additional_tools");
    assert_eq!(body["input"][0]["role"], "developer");
    assert_eq!(body["input"][0]["tools"][0]["type"], "function");
    assert_eq!(body["input"][0]["tools"][0]["name"], "read");
    assert_eq!(body["input"][0]["tools"][0]["parameters"]["type"], "object");
}

#[test]
fn request_maps_history_tool_calls_and_results() {
    let session = SessionId::new();
    let mut assistant = Message::assistant(session, "running a tool");
    assistant.tool_calls.push(ToolCall {
        id: "call-test".into(),
        name: "read".into(),
        arguments: json!({"path":"src/lib.rs"}),
    });
    let mut tool_result = Message::user(session, "");
    tool_result.role = mahcode_core::Role::Tool;
    tool_result.tool_results.push(ToolResult {
        call_id: "call-test".into(),
        output: "contents".into(),
        is_error: false,
        images: Vec::new(),
    });
    let body = ChatGptProvider::build_request_body(&CompletionRequest::new(
        "slug",
        vec![assistant, tool_result],
    ));
    assert_eq!(body["input"][1]["type"], "function_call");
    assert_eq!(body["input"][1]["call_id"], "call-test");
    assert_eq!(body["input"][2]["type"], "function_call_output");
    assert_eq!(body["input"][2]["output"], "contents");
}

#[test]
fn text_delta_is_translated() {
    let (chunks, terminal) =
        parse_response_event(r#"{"type":"response.output_text.delta","delta":"hello"}"#);
    assert!(!terminal);
    assert!(matches!(&chunks[0], Ok(StreamChunk::Content(text)) if text == "hello"));
}

#[test]
fn function_call_events_become_tool_call_deltas() {
    let (added, _) = parse_response_event(
        r#"{"type":"response.output_item.added","output_index":2,"item":{"type":"function_call","call_id":"call-test","name":"read","arguments":""}}"#,
    );
    assert!(
        matches!(&added[0], Ok(StreamChunk::ToolCall(call)) if call.id.as_deref() == Some("call-test") && call.name.as_deref() == Some("read"))
    );
    let (delta, _) = parse_response_event(
        r#"{"type":"response.function_call_arguments.delta","output_index":2,"item_id":"item-test","delta":"{\"path\":"}"#,
    );
    assert!(
        matches!(&delta[0], Ok(StreamChunk::ToolCall(call)) if call.arguments_delta.contains("path"))
    );
}

#[test]
fn only_completed_event_is_successful_terminal() {
    let (done, terminal) = parse_response_event(
        r#"{"type":"response.completed","response":{"usage":{"input_tokens":8,"output_tokens":3}}}"#,
    );
    assert!(terminal);
    assert!(done.iter().any(
        |chunk| matches!(chunk, Ok(StreamChunk::Done(Some(reason))) if reason == "completed")
    ));
    assert!(done.iter().any(|chunk| matches!(chunk, Ok(StreamChunk::Usage(usage)) if usage.input_tokens == 8 && usage.output_tokens == 3)));
    let (incomplete, terminal) = parse_response_event(
        r#"{"type":"response.incomplete","response":{"incomplete_details":{"reason":"max_output_tokens"}}}"#,
    );
    assert!(!terminal);
    assert!(
        matches!(&incomplete[0], Err(ProviderError::Stream(message)) if message.contains("max_output_tokens"))
    );
    let (failed, terminal) = parse_response_event(
        r#"{"type":"response.failed","response":{"error":{"message":"plan usage unavailable"}}}"#,
    );
    assert!(!terminal);
    assert!(
        matches!(&failed[0], Err(ProviderError::Stream(message)) if message == "plan usage unavailable")
    );
}

#[test]
fn unknown_event_does_not_claim_success() {
    let (chunks, terminal) = parse_response_event(r#"{"type":"response.created"}"#);
    assert!(!terminal);
    assert!(chunks.is_empty());
}

#[test]
fn provider_name_identifies_subscription_provider() {
    assert_eq!(
        ChatGptProvider::new(std::env::temp_dir()).provider_name(),
        "chatgpt"
    );
}
