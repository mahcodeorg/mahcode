//! Unit tests for [`StreamAccumulator`](super::StreamAccumulator).
//!
//! Lives in a sibling file per the project's mandatory test-separation rule:
//! never at the bottom of `accumulator.rs`.

use futures_util::stream::StreamExt;
use serde_json::json;

use super::{ProviderError, StreamAccumulator, StreamChunk, ToolCallDelta};
use mahcode_core::{EventBus, Role, SessionId, SystemEvent, TokenUsage};

fn session_id() -> SessionId {
    SessionId::new()
}

fn test_usage() -> TokenUsage {
    TokenUsage {
        input_tokens: 123,
        output_tokens: 456,
        reasoning_tokens: 7,
        cache_read_tokens: 0,
        cache_write_tokens: 0,
        cost_nanos: 0,
        list_cost_nanos: 0,
        ..Default::default()
    }
}

// ---------------------------------------------------------------------------
// Thinking channel
// ---------------------------------------------------------------------------

#[tokio::test]
async fn thinking_deltas_accumulate_and_publish_thinking_delta_events() {
    let session_id = session_id();
    let sid = session_id;
    let bus = EventBus::new(16);
    let mut rx = bus.subscribe();
    let mut acc = StreamAccumulator::new(session_id).with_event_bus(bus);

    acc.process_chunk(StreamChunk::Thinking("while ".into()))
        .unwrap();
    acc.process_chunk(StreamChunk::Thinking("true {".into()))
        .unwrap();
    acc.process_chunk(StreamChunk::Thinking(" }".into()))
        .unwrap();

    assert_eq!(acc.thinking_buffer, "while true { }");
    assert!(acc.content_buffer.is_empty());

    let mut deltas = Vec::new();
    for _ in 0..3 {
        deltas.push(rx.recv().await.expect("thinking delta event"));
    }
    assert!(matches!(
        &deltas[0],
        SystemEvent::ThinkingDelta { session_id, delta, .. }
            if *session_id == sid && delta.as_str() == "while "
    ));
    assert!(matches!(
        &deltas[1],
        SystemEvent::ThinkingDelta { session_id, delta, .. }
            if *session_id == sid && delta.as_str() == "true {"
    ));
    assert!(matches!(
        &deltas[2],
        SystemEvent::ThinkingDelta { session_id, delta, .. }
            if *session_id == sid && delta.as_str() == " }"
    ));
}

// ---------------------------------------------------------------------------
// Content channel
// ---------------------------------------------------------------------------

#[tokio::test]
async fn content_deltas_accumulate_and_publish_token_delta_events() {
    let session_id = session_id();
    let sid = session_id;
    let bus = EventBus::new(16);
    let mut rx = bus.subscribe();
    let mut acc = StreamAccumulator::new(session_id).with_event_bus(bus);

    acc.process_chunk(StreamChunk::Content("hello ".into()))
        .unwrap();
    acc.process_chunk(StreamChunk::Content("world".into()))
        .unwrap();

    assert_eq!(acc.content_buffer, "hello world");
    assert!(acc.thinking_buffer.is_empty());

    let mut deltas = Vec::new();
    for _ in 0..2 {
        deltas.push(rx.recv().await.expect("token delta event"));
    }
    assert!(matches!(
        &deltas[0],
        SystemEvent::TokenDelta { session_id, delta, .. }
            if *session_id == sid && delta.as_str() == "hello "
    ));
    assert!(matches!(
        &deltas[1],
        SystemEvent::TokenDelta { session_id, delta, .. }
            if *session_id == sid && delta.as_str() == "world"
    ));
}

// ---------------------------------------------------------------------------
// Tool calls
// ---------------------------------------------------------------------------

#[tokio::test]
async fn multi_chunk_tool_calls_merge_into_complete_tool_calls() {
    let mut acc = StreamAccumulator::new(SessionId::new());

    // Index 0: id first, name second, arguments split across two chunks.
    acc.process_chunk(StreamChunk::ToolCall(ToolCallDelta {
        index: 0,
        id: Some("call-echo-1".into()),
        name: None,
        arguments_delta: r#"{"msg": "#.into(),
    }))
    .unwrap();
    acc.process_chunk(StreamChunk::ToolCall(ToolCallDelta {
        index: 0,
        id: None,
        name: Some("echo".into()),
        arguments_delta: "\"world\"}".into(),
    }))
    .unwrap();

    // Index 2 arrives before index 0 finishes; BTreeMap keeps index order.
    acc.process_chunk(StreamChunk::ToolCall(ToolCallDelta {
        index: 2,
        id: Some("call-read-3".into()),
        name: Some("read".into()),
        arguments_delta: r#"{"path": "/tmp/x"}"#.into(),
    }))
    .unwrap();

    // Invalid JSON arguments fall back to the raw buffer as a JSON string.
    acc.process_chunk(StreamChunk::ToolCall(ToolCallDelta {
        index: 1,
        id: None,
        name: None,
        arguments_delta: "{not json".into(),
    }))
    .unwrap();

    let message = acc.into_message();
    assert_eq!(message.role, Role::Assistant);

    // Tool calls in index order: 0, 1, 2.
    assert_eq!(message.tool_calls.len(), 3);

    let call = &message.tool_calls[0];
    assert_eq!(call.id, "call-echo-1");
    assert_eq!(call.name, "echo");
    assert_eq!(call.arguments, json!({"msg": "world"}));

    let call = &message.tool_calls[1];
    assert_eq!(call.id, "call_1");
    assert_eq!(call.name, "tool_1");
    assert_eq!(call.arguments, json!("{not json"));

    let call = &message.tool_calls[2];
    assert_eq!(call.id, "call-read-3");
    assert_eq!(call.name, "read");
    assert_eq!(call.arguments, json!({"path": "/tmp/x"}));
}

// ---------------------------------------------------------------------------
// Usage
// ---------------------------------------------------------------------------

#[test]
fn usage_stats_accumulate() {
    let mut acc = StreamAccumulator::new(SessionId::new());
    acc.process_chunk(StreamChunk::Usage(test_usage())).unwrap();

    assert_eq!(acc.token_usage, Some(test_usage()));

    let message = acc.into_message();
    assert_eq!(
        message.token_usage,
        Some(TokenUsage { context_tokens: Some(123), ..test_usage() })
    );
    assert_eq!(message.content, "");
    assert_eq!(message.thinking, None);
    assert!(message.tool_calls.is_empty());
}

#[test]
fn partial_usage_chunks_merge_without_double_counting_snapshots() {
    let mut acc = StreamAccumulator::new(SessionId::new());
    let input = TokenUsage {
        cost_nanos: 0,
        list_cost_nanos: 0,
        input_tokens: 50,
        cache_read_tokens: 8,
        ..Default::default()
    };
    acc.process_chunk(StreamChunk::Usage(input)).unwrap();

    let output = TokenUsage {
        cost_nanos: 0,
        list_cost_nanos: 0,
        output_tokens: 24,
        reasoning_tokens: 5,
        ..Default::default()
    };
    acc.process_chunk(StreamChunk::Usage(output)).unwrap();

    // A repeated cumulative snapshot must not be counted a second time.
    let cumulative = TokenUsage {
        input_tokens: 50,
        output_tokens: 24,
        reasoning_tokens: 5,
        cache_read_tokens: 8,
        cache_write_tokens: 2,
        cost_nanos: 0,
        list_cost_nanos: 0,
        ..Default::default()
    };
    acc.process_chunk(StreamChunk::Usage(cumulative)).unwrap();

    assert_eq!(
        acc.token_usage,
        Some(TokenUsage {
            cost_nanos: 0,
            list_cost_nanos: 0,
            input_tokens: 50,
            output_tokens: 24,
            reasoning_tokens: 5,
            cache_read_tokens: 8,
            cache_write_tokens: 2,
            ..Default::default()
        })
    );
}

// ---------------------------------------------------------------------------
// Stream error handling
// ---------------------------------------------------------------------------

#[tokio::test]
async fn stream_error_propagates_after_partial_accumulation() {
    let mut acc = StreamAccumulator::new(SessionId::new());
    let stream = futures_util::stream::iter(vec![
        Ok(StreamChunk::Content("partial ".into())),
        Err(ProviderError::Stream("upstream hung up".into())),
        Ok(StreamChunk::Done(None)),
    ])
    .boxed();

    let err = acc.consume_stream(stream).await.unwrap_err();
    assert!(matches!(err, ProviderError::Stream(msg) if msg == "upstream hung up"));

    // Chunks before the error were still accumulated.
    assert_eq!(acc.content_buffer, "partial ");
}

// ---------------------------------------------------------------------------
// Full stream consumption
// ---------------------------------------------------------------------------

#[tokio::test]
async fn consume_stream_builds_complete_message_and_broadcasts_events() {
    let session_id = session_id();
    let sid = session_id;
    let bus = EventBus::new(16);
    let mut rx = bus.subscribe();
    let mut acc = StreamAccumulator::new(session_id).with_event_bus(bus);

    let stream = futures_util::stream::iter(vec![
        Ok(StreamChunk::Thinking("let me think".into())),
        Ok(StreamChunk::Content("hello ".into())),
        Ok(StreamChunk::ToolCall(ToolCallDelta {
            index: 0,
            id: Some("call-1".into()),
            name: Some("echo".into()),
            arguments_delta: r#"{"text": "hi"}"#.into(),
        })),
        Ok(StreamChunk::Usage(test_usage())),
        Ok(StreamChunk::Done(None)),
    ])
    .boxed();

    let message = acc.consume_stream(stream).await.expect("stream consumed");

    assert_eq!(message.role, Role::Assistant);
    assert_eq!(message.session_id, session_id);
    assert_eq!(message.content, "hello ");
    assert_eq!(message.thinking.as_deref(), Some("let me think"));
    assert_eq!(
        message.token_usage,
        Some(TokenUsage { context_tokens: Some(123), ..test_usage() })
    );
    assert_eq!(message.tool_calls.len(), 1);
    assert_eq!(message.tool_calls[0].id, "call-1");
    assert_eq!(message.tool_calls[0].name, "echo");
    assert_eq!(message.tool_calls[0].arguments, json!({"text": "hi"}));

    // `Done` and usage chunks emit no events: only deltas are streamed here.
    let mut saw_thinking = false;
    let mut saw_token = false;
    for _ in 0..2 {
        match rx.recv().await.expect("event") {
            SystemEvent::ThinkingDelta {
                session_id, delta, ..
            } if session_id == sid && delta == "let me think" => {
                saw_thinking = true;
            }
            SystemEvent::TokenDelta {
                session_id, delta, ..
            } if session_id == sid && delta == "hello " => {
                saw_token = true;
            }
            _ => {}
        }
    }
    assert!(saw_thinking, "expected a ThinkingDelta event");
    assert!(saw_token, "expected a TokenDelta event");
    assert!(
        rx.try_recv().is_err(),
        "usage chunks and Done do not publish extra events"
    );

    // The accumulator is still inspectable after consumption.
    assert_eq!(acc.token_usage, Some(test_usage()));
}
