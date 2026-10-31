use super::populate_child_view_from_messages;
use mahcode_core::{MessageId, Role, SessionId, TokenUsage};
use mahcode_server::MessageRecord;
use mahcode_tui::{App, TranscriptItem};
use serde_json::json;

fn message(
    child_id: SessionId,
    role: Role,
    content: &str,
    extra: serde_json::Value,
) -> MessageRecord {
    serde_json::from_value(json!({
        "id": MessageId::new(),
        "session_id": child_id,
        "role": role,
        "content": content,
        "thinking": extra.get("thinking").cloned().unwrap_or(serde_json::Value::Null),
        "token_usage": extra.get("token_usage").cloned().unwrap_or(serde_json::Value::Null),
        "created_at": "2025-01-01T00:00:00Z",
        "tool_calls": extra.get("tool_calls").cloned().unwrap_or(json!([]))
    }))
    .expect("message record deserializes")
}

#[test]
fn child_hydration_restores_user_thinking_tool_output_and_context_usage() {
    let child_id = SessionId::new();
    let messages = vec![
        message(child_id, Role::User, "implement the feature", json!({})),
        message(
            child_id,
            Role::Assistant,
            "Finished implementation.",
            json!({
                "thinking": "I inspected the source first.",
                "token_usage": TokenUsage {
                    input_tokens: 3400,
                    output_tokens: 800,
                    reasoning_tokens: 120,
                    cache_read_tokens: 600,
                    cache_write_tokens: 40,
                },
                "tool_calls": [{
                    "id": "tool-1",
                    "session_id": child_id,
                    "message_id": MessageId::new(),
                    "tool_name": "edit",
                    "arguments": {"path": "src/app.ts"},
                    "result": "updated src/app.ts",
                    "is_error": false,
                    "duration_ms": 17,
                    "created_at": "2025-01-01T00:00:01Z"
                }]
            }),
        ),
    ];
    let mut app = App::new();

    assert!(populate_child_view_from_messages(
        &mut app,
        child_id,
        messages,
        Some("anthropic/claude-sonnet".into()),
    ));

    let view = &app.subagent_views[&child_id];
    assert!(
        matches!(view.transcript.items()[0], TranscriptItem::User(ref text) if text == "implement the feature")
    );
    assert!(matches!(
        &view.transcript.items()[1],
        TranscriptItem::Assistant { content, thinking: Some(thinking), tools, .. }
            if content == "Finished implementation."
                && thinking.thinking == "I inspected the source first."
                && tools.len() == 1
                && tools[0].output.as_deref() == Some("updated src/app.ts")
    ));
    assert_eq!(view.token_usage.total(), 4_200);
    assert_eq!(view.token_usage.reasoning_tokens, 120);
    assert_eq!(view.token_usage.cache_read_tokens, 600);
    assert_eq!(view.token_usage.cache_write_tokens, 40);
    assert_eq!(view.current_prompt_input_tokens, Some(3_400));
    assert_eq!(view.model_id.as_deref(), Some("anthropic/claude-sonnet"));
}

#[test]
fn child_hydration_keeps_existing_live_content_when_history_is_empty() {
    let child_id = SessionId::new();
    let mut app = App::new();
    app.subagent_views
        .entry(child_id)
        .or_default()
        .transcript
        .push(TranscriptItem::Assistant {
            content: "live result".into(),
            thinking: None,
            tools: Vec::new(),
            duration: None,
        });

    let applied = populate_child_view_from_messages(&mut app, child_id, Vec::new(), None);

    assert!(!applied);
    assert!(matches!(
        app.subagent_views[&child_id].transcript.items().first(),
        Some(TranscriptItem::Assistant { content, .. }) if content == "live result"
    ));
}
