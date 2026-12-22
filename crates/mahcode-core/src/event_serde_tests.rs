//! Wire-format tests for [`SystemEvent`].
//!
//! Lives in a sibling module so that `event_tests.rs` stays within the
//! project's per-file line budget.

use super::event_tests::all_variants;
use super::*;

use crate::model::{SessionId, SessionStatus, TokenUsage};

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
fn subagent_spawned_model_metadata_is_optional_and_backward_compatible() {
    let parent = SessionId::new();
    let child = SessionId::new();
    let legacy: SystemEvent = serde_json::from_value(json!({
        "type": "subagent_spawned",
        "parent_session_id": parent.to_string(),
        "child_session_id": child.to_string(),
        "agent": "coder"
    }))
    .expect("legacy event without model metadata deserializes");
    assert!(matches!(
        legacy,
        SystemEvent::SubagentSpawned { model_id: None, .. }
    ));

    let with_model = SystemEvent::SubagentSpawned {
        parent_session_id: parent,
        child_session_id: child,
        call_id: None,
        agent: "coder".into(),
        model_id: Some("provider/model".into()),
    };
    let encoded = serde_json::to_value(&with_model).expect("event serializes");
    assert_eq!(encoded["model_id"], json!("provider/model"));
    assert_eq!(
        serde_json::from_value::<SystemEvent>(encoded).expect("event deserializes"),
        with_model
    );
}

#[test]
fn system_event_rejects_unknown_discriminator() {
    let invalid = json!({ "type": "nonsense" }).to_string();
    assert!(serde_json::from_str::<SystemEvent>(&invalid).is_err());
}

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
        cost_nanos: 0,
        list_cost_nanos: 0,
        ..Default::default()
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


#[test]
fn session_model_changed_serde_roundtrip() {
    let session_id = SessionId::new();
    for selected_model in [Some("provider/model".to_string()), None] {
        let event = SystemEvent::SessionModelChanged {
            session_id,
            selected_model: selected_model.clone(),
        };
        let encoded = serde_json::to_value(&event).expect("event serializes");
        assert_eq!(encoded["type"], json!("session_model_changed"));
        assert_eq!(encoded["session_id"], json!(session_id.to_string()));
        assert_eq!(encoded["selected_model"], json!(selected_model));

        let decoded: SystemEvent =
            serde_json::from_value(encoded).expect("event deserializes");
        assert_eq!(decoded, event);
    }

    let without_field: SystemEvent = serde_json::from_value(json!({
        "type": "session_model_changed",
        "session_id": session_id.to_string(),
    }))
    .expect("missing selected_model defaults to None");
    assert_eq!(
        without_field,
        SystemEvent::SessionModelChanged {
            session_id,
            selected_model: None,
        }
    );
}

#[test]
fn tool_completed_images_omitted_when_empty_and_backward_compatible() {
    let session_id = SessionId::new();
    let message_id = MessageId::new();

    let empty = SystemEvent::ToolCompleted {
        session_id,
        message_id,
        call_id: "call-empty".to_string(),
        is_error: false,
        output: Some("ok".to_string()),
        images: Vec::new(),
    };
    let encoded = serde_json::to_value(&empty).expect("event serializes");
    assert!(
        encoded.get("images").is_none(),
        "empty images must be omitted from JSON: {encoded}"
    );
    let decoded: SystemEvent = serde_json::from_value(encoded).expect("event deserializes");
    assert_eq!(decoded, empty);

    // Legacy payloads without an `images` key deserialize with `images: []`.
    let legacy: SystemEvent = serde_json::from_value(json!({
        "type": "tool_completed",
        "session_id": session_id.to_string(),
        "message_id": message_id.to_string(),
        "call_id": "call-legacy",
        "is_error": false,
        "output": "legacy output"
    }))
    .expect("legacy ToolCompleted without images deserializes");
    assert!(matches!(
        legacy,
        SystemEvent::ToolCompleted { ref images, .. } if images.is_empty()
    ));

    // Populated images round-trip intact.
    let with_image = SystemEvent::ToolCompleted {
        session_id,
        message_id,
        call_id: "call-shot".to_string(),
        is_error: false,
        output: Some("captured screenshot".to_string()),
        images: vec![crate::model::ImageAttachment {
            media_type: "image/png".to_string(),
            data: "iVBORw0KGgo=".to_string(),
        }],
    };
    let encoded = serde_json::to_value(&with_image).expect("event with image serializes");
    assert_eq!(encoded["images"][0]["media_type"], json!("image/png"));
    assert_eq!(encoded["images"][0]["data"], json!("iVBORw0KGgo="));
    let roundtrip: SystemEvent =
        serde_json::from_value(encoded).expect("event with image deserializes");
    assert_eq!(roundtrip, with_image);
}

#[test]
fn session_migration_events_serde_roundtrip() {
    let session_id = SessionId::new();
    let started = SystemEvent::SessionMigrationStarted {
        session_id,
        from: "Codex".to_string(),
        from_key: "codex".to_string(),
        to: "Claude Code".to_string(),
        to_key: "claude_code".to_string(),
        model: Some("Opus (claude-code/opus)".to_string()),
        strategy: "summarize".to_string(),
        summary_model: Some("Gemini 4 Hydrogen (Medium)".to_string()),
        headline: "Summarizing with Gemini 4 Hydrogen (Medium) and migrating to Claude Code from Codex".to_string(),
    };
    let encoded = serde_json::to_value(&started).expect("started serializes");
    assert_eq!(encoded["type"], json!("session_migration_started"));
    assert_eq!(encoded["session_id"], json!(session_id.to_string()));
    assert_eq!(encoded["from"], json!("Codex"));
    assert_eq!(encoded["from_key"], json!("codex"));
    assert_eq!(encoded["to"], json!("Claude Code"));
    assert_eq!(encoded["to_key"], json!("claude_code"));
    assert_eq!(encoded["strategy"], json!("summarize"));
    let decoded: SystemEvent = serde_json::from_value(encoded).expect("started deserializes");
    assert_eq!(decoded, started);

    let finished = SystemEvent::SessionMigrationFinished {
        session_id,
        headline: "Migrating to Claude Code from Codex".to_string(),
        carried: 12,
        omitted: 3,
        method: "bridged".to_string(),
    };
    let encoded = serde_json::to_value(&finished).expect("finished serializes");
    assert_eq!(encoded["type"], json!("session_migration_finished"));
    assert_eq!(encoded["session_id"], json!(session_id.to_string()));
    assert_eq!(encoded["carried"], json!(12));
    assert_eq!(encoded["omitted"], json!(3));
    assert_eq!(encoded["method"], json!("bridged"));
    let decoded: SystemEvent = serde_json::from_value(encoded).expect("finished deserializes");
    assert_eq!(decoded, finished);
}

#[test]
fn session_read_changed_matches_the_web_client_shape() {
    let session_id = crate::SessionId::new();
    let unread = SystemEvent::SessionReadChanged {
        session_id,
        last_read_at: None,
        unread: true,
    };
    let json = serde_json::to_value(&unread).expect("serialize");
    assert_eq!(
        json,
        serde_json::json!({
            "type": "session_read_changed",
            "session_id": session_id.to_string(),
            "last_read_at": null,
            "unread": true,
        })
    );
    let back: SystemEvent = serde_json::from_value(json).expect("deserialize");
    assert_eq!(back, unread);
}
