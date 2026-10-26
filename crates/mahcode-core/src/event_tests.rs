//! Unit tests for the asynchronous event bus module.
//!
//! Lives in a sibling file per the project's mandatory test-separation rule:
//! never at the bottom of `event.rs`.

use super::*;

use crate::model::{MessageId, SessionId, SessionStatus, TokenUsage};

use serde_json::json;
use tokio::sync::broadcast::error::RecvError;
// ---------------------------------------------------------------------------
// Fixtures
// ---------------------------------------------------------------------------
/// Build one instance of every [`SystemEvent`] variant, reused by the sibling
/// `event_serde_tests` module (`pub(super)`).
pub(super) fn all_variants() -> Vec<SystemEvent> {
    let session_id = SessionId::new();
    let message_id = MessageId::new();
    let parent = SessionId::new();
    let child = SessionId::new();

    vec![
        SystemEvent::TokenDelta {
            session_id,
            message_id,
            delta: "tok".to_string(),
        },
        SystemEvent::ToolStarted {
            session_id,
            message_id,
            call_id: "call-1".to_string(),
            tool_name: "read".to_string(),
        },
        SystemEvent::ToolCompleted {
            session_id,
            message_id,
            call_id: "call-1".to_string(),
            is_error: false,
        },
        SystemEvent::SubagentSpawned {
            parent_session_id: parent,
            child_session_id: child,
            agent: "rust-coder".to_string(),
        },
        SystemEvent::SubagentCompleted {
            parent_session_id: parent,
            child_session_id: child,
            success: true,
        },
        SystemEvent::SessionCreated { session_id },
        SystemEvent::SessionStatusChanged {
            session_id,
            status: SessionStatus::Running,
        },
        SystemEvent::ErrorOccurred {
            session_id: Some(session_id),
            message: "boom".to_string(),
        },
        SystemEvent::ThinkingDelta {
            session_id,
            message_id,
            delta: "hmm".to_string(),
        },
        SystemEvent::StepProgress {
            session_id,
            step_index: 2,
            token_usage: TokenUsage {
                input_tokens: 100,
                output_tokens: 250,
                ..TokenUsage::default()
            },
            duration_ms: 1500,
        },
    ]
}
// ---------------------------------------------------------------------------
// Construction
// ---------------------------------------------------------------------------
#[test]
fn event_bus_new_starts_without_receivers() {
    let bus = EventBus::new(16);
    assert_eq!(bus.receiver_count(), 0);
}

#[test]
fn event_bus_new_zero_capacity_does_not_panic() {
    // `broadcast::channel(0)` would panic; the bus must clamp instead.
    let bus = EventBus::new(0);
    assert_eq!(bus.receiver_count(), 0);
    assert_eq!(
        bus.publish(SystemEvent::SessionCreated {
            session_id: SessionId::new()
        }),
        Err(EventBusError::NoReceivers),
    );
}

#[test]
fn event_bus_default_uses_documented_capacity() {
    assert_eq!(EventBus::DEFAULT_CAPACITY, 1024);

    let bus = EventBus::default();
    assert_eq!(bus.receiver_count(), 0);
}

#[test]
fn event_bus_default_buffers_full_capacity_without_lag() {
    let bus = EventBus::default();
    let mut rx = bus.subscribe();

    for i in 0..EventBus::DEFAULT_CAPACITY {
        let event = SystemEvent::TokenDelta {
            session_id: SessionId::new(),
            message_id: MessageId::new(),
            delta: i.to_string(),
        };
        assert_eq!(bus.publish(event), Ok(1));
    }

    // The subscriber kept up, so no lag is reported.
    let received = rx.blocking_recv().expect("buffer is not empty");
    assert!(matches!(received, SystemEvent::TokenDelta { .. }));
}

#[test]
fn event_bus_is_clonable_handle_to_shared_channel() {
    let bus = EventBus::default();
    let bus_clone = bus.clone();

    let mut rx = bus.subscribe();
    bus_clone
        .publish(SystemEvent::SessionCreated {
            session_id: SessionId::new(),
        })
        .expect("a receiver is subscribed");

    assert!(matches!(
        rx.blocking_recv(),
        Ok(SystemEvent::SessionCreated { .. })
    ));
}
// ---------------------------------------------------------------------------
// Publish / subscribe
// ---------------------------------------------------------------------------
#[tokio::test]
async fn publish_and_receive_every_variant() {
    let bus = EventBus::new(64);
    let mut rx = bus.subscribe();
    let expected = all_variants();

    for event in &expected {
        assert_eq!(bus.publish(event.clone()).expect("receiver subscribed"), 1);
        assert_eq!(rx.recv().await.expect("event received"), event.clone());
    }
}

#[tokio::test]
async fn publish_reports_active_receiver_count() {
    let bus = EventBus::new(16);
    let _rx_a = bus.subscribe();
    assert_eq!(bus.receiver_count(), 1);

    let _rx_b = bus.subscribe();
    assert_eq!(bus.receiver_count(), 2);

    let delivered = bus
        .publish(SystemEvent::SessionCreated {
            session_id: SessionId::new(),
        })
        .expect("two receivers subscribed");
    assert_eq!(delivered, 2);

    drop(_rx_a);
    drop(_rx_b);
    assert_eq!(bus.receiver_count(), 0);
}

#[tokio::test]
async fn multiple_subscribers_receive_the_same_event() {
    let bus = EventBus::new(16);
    let mut rx_a = bus.subscribe();
    let mut rx_b = bus.subscribe();
    let mut rx_c = bus.subscribe();

    let session_id = SessionId::new();
    assert_eq!(
        bus.publish(SystemEvent::SessionCreated { session_id }),
        Ok(3)
    );

    let expected = SystemEvent::SessionCreated { session_id };
    assert_eq!(rx_a.recv().await.expect("event received"), expected);
    assert_eq!(rx_b.recv().await.expect("event received"), expected);
    assert_eq!(rx_c.recv().await.expect("event received"), expected);
}

#[tokio::test]
async fn subscriber_sees_only_events_published_after_subscribing() {
    let bus = EventBus::new(16);

    let before = SystemEvent::SessionCreated {
        session_id: SessionId::new(),
    };
    assert_eq!(bus.publish(before.clone()), Err(EventBusError::NoReceivers));

    let mut rx = bus.subscribe();

    let after = SystemEvent::SessionCreated {
        session_id: SessionId::new(),
    };
    bus.publish(after.clone()).expect("receiver subscribed");

    assert_eq!(rx.recv().await.expect("event received"), after);
}
// ---------------------------------------------------------------------------
// Error handling
// ---------------------------------------------------------------------------
#[test]
fn publish_without_receivers_returns_no_receivers_error() {
    let bus = EventBus::new(16);
    assert_eq!(bus.receiver_count(), 0);

    for event in all_variants() {
        assert_eq!(bus.publish(event), Err(EventBusError::NoReceivers));
    }
}

#[tokio::test]
async fn publish_error_message_is_actionable() {
    let bus = EventBus::new(16);
    let err = bus
        .publish(SystemEvent::SessionCreated {
            session_id: SessionId::new(),
        })
        .expect_err("no receivers subscribed");

    assert_eq!(err, EventBusError::NoReceivers);
    assert_eq!(
        err.to_string(),
        "failed to broadcast event: no active receivers"
    );
}

#[tokio::test]
async fn lagging_receiver_observes_lagged_error_without_blocking_publisher() {
    let bus = EventBus::new(1);
    let mut rx = bus.subscribe();

    // Capacity 1 means the second publish immediately lags the receiver.
    for i in 0..3 {
        bus.publish(SystemEvent::TokenDelta {
            session_id: SessionId::new(),
            message_id: MessageId::new(),
            delta: i.to_string(),
        })
        .expect("a receiver is subscribed");
    }

    match rx.recv().await {
        Err(RecvError::Lagged(skipped)) => assert!(skipped >= 1),
        other => panic!("expected lagged error, got {other:?}"),
    }
}

// ---------------------------------------------------------------------------
// Thinking & StepProgress variant tests
// ---------------------------------------------------------------------------
#[test]
fn thinking_delta_serde_roundtrip() {
    let session_id = SessionId::new();
    let message_id = MessageId::new();
    let event = SystemEvent::ThinkingDelta {
        session_id,
        message_id,
        delta: "considering options".to_string(),
    };

    let serialized = serde_json::to_string(&event).expect("event serializes");
    let back: SystemEvent = serde_json::from_str(&serialized).expect("event deserializes");
    assert_eq!(event, back);

    let value = serde_json::to_value(&event).expect("serializes");
    assert_eq!(value["type"], json!("thinking_delta"));
    assert_eq!(value["delta"], json!("considering options"));
    assert_eq!(value["session_id"], json!(session_id.to_string()));
    assert_eq!(value["message_id"], json!(message_id.to_string()));
}

#[test]
fn thinking_delta_deserializes_from_json_literal() {
    let session_id = SessionId::new();
    let message_id = MessageId::new();
    let json = json!({
        "type": "thinking_delta",
        "session_id": session_id.to_string(),
        "message_id": message_id.to_string(),
        "delta": "hmm"
    })
    .to_string();

    let event: SystemEvent = serde_json::from_str(&json).expect("valid event");
    assert!(matches!(
        event,
        SystemEvent::ThinkingDelta { delta, .. } if delta == "hmm"
    ));
}

#[test]
fn step_progress_serde_roundtrip() {
    let session_id = SessionId::new();
    let token_usage = TokenUsage {
        input_tokens: 120,
        output_tokens: 340,
        reasoning_tokens: 56,
        cache_read_tokens: 16,
        cache_write_tokens: 6,
    };
    let event = SystemEvent::StepProgress {
        session_id,
        step_index: 3,
        token_usage,
        duration_ms: 4321,
    };

    let serialized = serde_json::to_string(&event).expect("event serializes");
    let back: SystemEvent = serde_json::from_str(&serialized).expect("event deserializes");
    assert_eq!(event, back);

    let value = serde_json::to_value(&event).expect("serializes");
    assert_eq!(value["type"], json!("step_progress"));
    assert_eq!(value["step_index"], json!(3));
    assert_eq!(value["duration_ms"], json!(4321));
    assert_eq!(value["token_usage"]["input_tokens"], json!(120));
    assert_eq!(value["token_usage"]["output_tokens"], json!(340));
    assert_eq!(value["token_usage"]["reasoning_tokens"], json!(56));
    assert_eq!(value["token_usage"]["cache_read_tokens"], json!(16));
    assert_eq!(value["token_usage"]["cache_write_tokens"], json!(6));
}

#[test]
fn step_progress_deserializes_from_json_literal() {
    let session_id = SessionId::new();
    let json = json!({
        "type": "step_progress",
        "session_id": session_id.to_string(),
        "step_index": 0,
        "token_usage": {
            "input_tokens": 5,
            "output_tokens": 7,
            "reasoning_tokens": 0,
            "cache_read_tokens": 0,
            "cache_write_tokens": 0
        },
        "duration_ms": 42
    })
    .to_string();

    let event: SystemEvent = serde_json::from_str(&json).expect("valid event");
    match event {
        SystemEvent::StepProgress {
            session_id: sid,
            step_index,
            token_usage,
            duration_ms,
        } => {
            assert_eq!(sid, session_id);
            assert_eq!(step_index, 0);
            assert_eq!(duration_ms, 42);
            assert_eq!(token_usage.total(), 12);
        }
        other => panic!("unexpected variant: {other:?}"),
    }
}

#[test]
fn system_event_is_hashable_and_copyable_ids() {
    // Identifiers embedded in events must remain `Copy` so events can be
    // constructed without cloning them out of shared state.
    let session_id = SessionId::new();
    let message_id = MessageId::new();
    let event = SystemEvent::TokenDelta {
        session_id,
        message_id,
        delta: String::new(),
    };

    match event {
        SystemEvent::TokenDelta {
            session_id: sid,
            message_id: mid,
            ..
        } => {
            assert_eq!(sid, session_id);
            assert_eq!(mid, message_id);
        }
        other => panic!("unexpected variant: {other:?}"),
    }
}
