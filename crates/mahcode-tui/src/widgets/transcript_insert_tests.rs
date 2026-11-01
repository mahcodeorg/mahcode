use super::*;

#[test]
fn transcript_state_insert_at_preserves_order_and_keeps_queued_messages_last() {
    let mut state = TranscriptState::new();
    state.push(TranscriptItem::User("before".to_string()));
    state.push(TranscriptItem::QueuedUser {
        text: "queued".to_string(),
        id: 1,
    });

    state.insert_at(1, TranscriptItem::System("inserted".to_string()));

    assert!(matches!(&state.items()[0], TranscriptItem::User(text) if text == "before"));
    assert!(matches!(&state.items()[1], TranscriptItem::System(text) if text == "inserted"));
    assert!(matches!(
        &state.items()[2],
        TranscriptItem::QueuedUser { text, .. } if text == "queued"
    ));
}
