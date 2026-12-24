use mahcode_core::SessionId;

use super::*;
use crate::context::MAX_TOOL_RESULT_BYTES;

#[test]
fn a_tool_result_is_counted_once() {
    let message = Message::tool(SessionId::new(), "call-1", "x".repeat(4_000), false);

    assert_eq!(message_tokens(&message), 1_000);
}

#[test]
fn content_that_is_not_a_copy_of_the_result_is_counted() {
    let mut message = Message::tool(SessionId::new(), "call-1", "x".repeat(400), false);
    message.content = "y".repeat(400);

    assert_eq!(message_tokens(&message), 200);
}

#[test]
fn a_history_is_sized_after_the_request_bounds() {
    let session = SessionId::new();
    let history = vec![Message::tool(session, "call-1", "x".repeat(MAX_TOOL_RESULT_BYTES * 10), false)];

    assert_eq!(sent_tokens(&history), MAX_TOOL_RESULT_BYTES / 4);
}
