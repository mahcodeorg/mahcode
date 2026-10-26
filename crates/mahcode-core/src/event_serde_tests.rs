//! Wire-format tests for [`SystemEvent`].
//!
//! Lives in a sibling module so that `event_tests.rs` stays within the
//! project's per-file line budget.

use super::event_tests::all_variants;
use super::*;

use crate::model::{SessionId, SessionStatus};

use serde_json::json;

// ---------------------------------------------------------------------------
// Serde roundtrips
// ---------------------------------------------------------------------------

#[test]
fn system_event_serde_roundtrip_for_all_variants() {
    for event in all_variants() {
        let serialized = serde_json::to_string(&event).expect("event serializes");
        assert!(serialized.contains("\"type\""));

        let deserialized: SystemEvent =
            serde_json::from_str(&serialized).expect("event deserializes");
        assert_eq!(event, deserialized);
    }
}

#[test]
fn system_event_json_shape_uses_snake_case_discriminator() {
    let session_id = SessionId::new();
    let message_id = MessageId::new();

    let token_delta = SystemEvent::TokenDelta {
        session_id,
        message_id,
        delta: "tok".to_string(),
    };
    let value = serde_json::to_value(&token_delta).expect("serializes");
    assert_eq!(value["type"], json!("token_delta"));
    assert_eq!(value["delta"], json!("tok"));

    let error = SystemEvent::ErrorOccurred {
        session_id: None,
        message: "no session".to_string(),
    };
    let value = serde_json::to_value(&error).expect("serializes");
    assert_eq!(value["type"], json!("error_occurred"));
    assert_eq!(value["message"], json!("no session"));
    assert!(value["session_id"].is_null());
}

#[test]
fn system_event_serde_roundtrip_with_unset_session_id() {
    let event = SystemEvent::ErrorOccurred {
        session_id: None,
        message: "daemon offline".to_string(),
    };

    let serialized = serde_json::to_string(&event).unwrap();
    let back: SystemEvent = serde_json::from_str(&serialized).unwrap();
    assert_eq!(event, back);
    assert!(matches!(
        back,
        SystemEvent::ErrorOccurred {
            session_id: None,
            ..
        }
    ));
}

#[test]
fn system_event_deserializes_from_json_literal() {
    let json = json!({
        "type": "session_status_changed",
        "session_id": SessionId::new().to_string(),
        "status": "faulted"
    });
    let serialized = json.to_string();
    let event: SystemEvent = serde_json::from_str(&serialized).expect("valid event");
    assert!(matches!(
        event,
        SystemEvent::SessionStatusChanged {
            status: SessionStatus::Faulted,
            ..
        }
    ));
}

#[test]
fn system_event_rejects_unknown_discriminator() {
    let invalid = json!({ "type": "nonsense" }).to_string();
    assert!(serde_json::from_str::<SystemEvent>(&invalid).is_err());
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
