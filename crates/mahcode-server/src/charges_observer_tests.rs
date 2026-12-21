//! Tests for the per-step charge observer (`charges_observer.rs`).

use crate::charges_observer::{charge_observer_for_model, is_charge_provider};
use crate::db::Database;
use mahcode_core::{Message, SessionId, TokenUsage};
use std::sync::Arc;

fn open() -> std::sync::Arc<Database> {
    std::sync::Arc::new(Database::open_in_memory().expect("in-memory database"))
}

fn assistant_message(cost_nanos: u64, list_cost_nanos: u64) -> Message {
    let mut message = Message::assistant(SessionId::new(), "reply");
    message.token_usage = Some(TokenUsage {
        input_tokens: 10,
        output_tokens: 5,
        reasoning_tokens: 0,
        cache_read_tokens: 0,
        cache_write_tokens: 0,
        cost_nanos,
        list_cost_nanos,
        ..Default::default()
    });
    message
}

#[test]
fn charge_provider_detection() {
    assert!(is_charge_provider("opencode-go/glm-5.3-flash"));
    assert!(is_charge_provider("opencode-free/gpt-5"));
    assert!(!is_charge_provider("wirellm/main"));
    assert!(!is_charge_provider("claude-code/opus"));
    assert!(!is_charge_provider("opencode-go"));
}

#[test]
fn observer_records_positive_allowance_for_pool_model() {
    let db = open();
    let session_id = SessionId::new();
    let observer = charge_observer_for_model(
        Arc::clone(&db),
        session_id,
        "opencode-go/glm-5.3-flash".to_string(),
    );
    observer(&assistant_message(11_950, 11_950));
    let sum = db
        .sum_charges("opencode-go", "opencode-go/glm-5.3-flash", 0)
        .expect("sum");
    assert_eq!(sum, 11_950);
}

#[test]
fn observer_skips_zero_allowance() {
    let db = open();
    let session_id = SessionId::new();
    let observer = charge_observer_for_model(
        Arc::clone(&db),
        session_id,
        "opencode-go/glm-5.3-flash".to_string(),
    );
    observer(&assistant_message(0, 0));
    let sum = db
        .sum_charges("opencode-go", "opencode-go/glm-5.3-flash", 0)
        .expect("sum");
    assert_eq!(sum, 0);
}

#[test]
fn observer_skips_non_pool_models() {
    let db = open();
    let session_id = SessionId::new();
    let observer = charge_observer_for_model(
        Arc::clone(&db),
        session_id,
        "wirellm/main".to_string(),
    );
    observer(&assistant_message(11_950, 11_950));
    let sum = db
        .sum_charges("wirellm", "wirellm/main", 0)
        .expect("sum");
    assert_eq!(sum, 0);
}

#[test]
fn observer_skips_non_assistant_messages() {
    let db = open();
    let session_id = SessionId::new();
    let observer = charge_observer_for_model(
        Arc::clone(&db),
        session_id,
        "opencode-go/glm-5.3-flash".to_string(),
    );
    let mut tool_message = Message::tool(session_id, "call", "out", false);
    tool_message.token_usage = Some(TokenUsage {
        input_tokens: 1,
        output_tokens: 1,
        reasoning_tokens: 0,
        cache_read_tokens: 0,
        cache_write_tokens: 0,
        cost_nanos: 11_950,
        list_cost_nanos: 11_950,
        ..Default::default()
    });
    observer(&tool_message);
    let sum = db
        .sum_charges("opencode-go", "opencode-go/glm-5.3-flash", 0)
        .expect("sum");
    assert_eq!(sum, 0);
}

#[test]
fn observer_accumulates_multiple_steps() {
    let db = open();
    let session_id = SessionId::new();
    let observer = charge_observer_for_model(
        Arc::clone(&db),
        session_id,
        "opencode-go/glm-5.3-flash".to_string(),
    );
    observer(&assistant_message(100, 100));
    observer(&assistant_message(250, 300));
    let sum = db
        .sum_charges("opencode-go", "opencode-go/glm-5.3-flash", 0)
        .expect("sum");
    assert_eq!(sum, 350);
}
