use mahcode_core::{Message, SessionId, TokenUsage, ToolCall};
use serde_json::json;

use super::super::inspection::bounded_message_projection;

#[test]
fn bounded_inspection_marks_omitted_tool_calls_and_preserves_complete_shape() {
    let session_id = SessionId::new();
    let mut message = Message::assistant(session_id, "short");
    for index in 0..3 {
        message.tool_calls.push(ToolCall {
            id: format!("call-{index}"),
            name: "read".into(),
            arguments: json!({"path":format!("file-{index}.txt")}),
        });
    }

    let projected = bounded_message_projection(&message, 2_048).unwrap();
    let encoded = serde_json::to_string(&projected).unwrap();
    let output: serde_json::Value = serde_json::from_str(&encoded).unwrap();
    assert!(encoded.len() <= 2_048);
    assert_eq!(output["tool_calls"].as_array().unwrap().len(), 2);
    assert_eq!(output["truncation"]["omitted_entries"], 1);
    assert_eq!(output["truncation"]["omitted_fields"], 0);

    let complete = Message::assistant(session_id, "whole");
    let complete_projection = bounded_message_projection(&complete, 2_048).unwrap();
    assert!(complete_projection.truncation.is_none());
    assert_eq!(
        serde_json::to_value(complete_projection).unwrap(),
        serde_json::to_value(complete).unwrap()
    );
}

#[test]
fn bounded_inspection_counts_fields_removed_by_fallback() {
    let session_id = SessionId::new();
    let mut message = Message::assistant(session_id, "x".repeat(10_000));
    message.thinking = Some("private reasoning".into());
    message.token_usage = Some(TokenUsage {
        cost_nanos: 0,
        list_cost_nanos: 0,
        input_tokens: 10,
        output_tokens: 2,
        ..TokenUsage::default()
    });
    for index in 0..3 {
        message.tool_calls.push(ToolCall {
            id: format!("call-{index}"),
            name: "read".into(),
            arguments: json!({"path":"file.txt"}),
        });
    }

    let projected = bounded_message_projection(&message, 400).unwrap();
    let encoded = serde_json::to_string(&projected).unwrap();
    let output: serde_json::Value = serde_json::from_str(&encoded).unwrap();
    assert!(encoded.len() <= 400);
    assert_eq!(output["tool_calls"].as_array().unwrap().len(), 0);
    assert_eq!(output["thinking"], serde_json::Value::Null);
    assert_eq!(output["token_usage"], serde_json::Value::Null);
    assert_eq!(output["truncation"]["omitted_entries"], 3);
    assert!(output["truncation"]["omitted_fields"].as_u64().unwrap() >= 3);
    assert!(output["truncation"]["omitted_text_chars"].as_u64().unwrap() > 0);
}
