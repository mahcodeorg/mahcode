//! Unit tests for the asynchronous event bus module.
//!
//! Lives in a sibling file per the project's mandatory test-separation rule:
//! never at the bottom of `event.rs`.

use super::*;

use crate::model::{MessageId, SessionId, SessionStatus, TokenUsage};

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
        SystemEvent::ProviderRetry {
            session_id,
            message_id,
            attempt: 2,
            max_retries: 10,
            error: "stream interrupted".to_string(),
            retry_in_seconds: 4,
        },
        SystemEvent::ToolStarted {
            session_id,
            message_id,
            call_id: "call-1".to_string(),
            tool_name: "read".to_string(),
            arguments: None,
        },
        SystemEvent::ToolCompleted {
            session_id,
            message_id,
            call_id: "call-1".to_string(),
            is_error: false,
            output: None,
            images: Vec::new(),
        },
        SystemEvent::SubagentSpawned {
            parent_session_id: parent,
            child_session_id: child,
            call_id: None,
            agent: "rust-coder".to_string(),
            model_id: None,
        },
        SystemEvent::SubagentCompleted {
            parent_session_id: parent,
            child_session_id: child,
            success: true,
            summary: Some("done".to_string()),
        },
        SystemEvent::QuestionRequested {
            session_id,
            message_id,
            call_id: "question-1".to_string(),
            question: "Pick one".to_string(),
            options: vec![QuestionOption {
                label: "Recommended".to_string(),
                description: "Fits the project".to_string(),
                recommended: true,
            }],
            multi: false,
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
                cost_nanos: 0,
                list_cost_nanos: 0,
                input_tokens: 100,
                output_tokens: 250,
                ..TokenUsage::default()
            },
            duration_ms: 1500,
        },
        SystemEvent::CompactionStarted { session_id },
        SystemEvent::CompactionCompleted {
            session_id,
            original_message_count: 25,
            compacted_message_count: 6,
            tokens_before: 42_000,
            tokens_after: 12_000,
            summary: Some("Compacted summary".to_string()),
        },
        SystemEvent::WatchdogStatus {
            session_id,
            enabled: true,
            available: true,
            frequency_seconds: Some(600),
            running: true,
        },
        SystemEvent::ProjectCompactionSettings {
            session_id,
            model: Some("provider/compact-model".to_string()),
            context_limit: Some(250_000),
            session_model_context_window: Some(320_000),
            custom_prompt: true,
            settings_valid: true,
        },
        SystemEvent::WatchdogThinkingDelta {
            session_id,
            delta: "evaluating changes".to_string(),
        },
        SystemEvent::WatchdogMessage {
            session_id,
            message_id,
            kind: "follow-up".to_string(),
            content: "Continue the recent work.".to_string(),
        },
        SystemEvent::TurnCompleted {
            session_id,
            duration_ms: 1_234,
        },
        SystemEvent::SessionIdle { session_id },
        SystemEvent::SessionRenamed {
            session_id,
            title: "A short title".to_string(),
        },
        SystemEvent::SessionModelChanged {
            session_id,
            selected_model: Some("provider/model".to_string()),
        },
        SystemEvent::ProcessStarted {
            session_id,
            process: crate::BackgroundProcess::native(session_id, "npm run dev"),
        },
        SystemEvent::ProcessOutput {
            session_id,
            process_id: "bp_1".to_string(),
            tail: "ready".to_string(),
        },
        SystemEvent::ProcessFinished {
            session_id,
            process: crate::BackgroundProcess::native(session_id, "make"),
        },
        SystemEvent::UserMessageAdded {
            session_id,
            message_id,
            content: "hello from another client".to_string(),
            origin_session_id: None,
            origin_title: None,
            via: None,
        },
        SystemEvent::SessionHistoryChanged { session_id },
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
// Thinking & StepProgress variant serde tests have moved to
// event_serde_tests.rs.
// ---------------------------------------------------------------------------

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
