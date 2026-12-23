use super::*;

#[test]
fn labels_by_sender() {
    let session = SessionId::new();
    let (parent, other) = (SessionId::new(), SessionId::new());
    let mut messages = vec![
        Message::user(session, "Never deploy on Fridays."),
        Message::user(session, "Fix the pool."),
        Message::user(session, "I suggest deploying on Friday."),
        Message::user(session, format!("{WORKER_WAKE_PREFIX}fix\" finished]\ndone")),
        Message::system(session, format!("{NOTE_PREFIX}: note]")),
    ];
    let origins = HashMap::from([(messages[1].id, parent), (messages[2].id, other)]);
    let originals: Vec<String> = messages.iter().map(|m| m.content.clone()).collect();
    Senders::new(origins, vec![parent]).mark_messages(&mut messages);

    assert_eq!(messages[0].content, originals[0]);
    for (index, label) in [
        (1, PARENT_SESSION_LABEL),
        (2, OTHER_SESSION_LABEL),
        (3, AUTOMATED_LABEL),
    ] {
        assert_eq!(messages[index].content, format!("{label} {}", originals[index]));
    }
    assert_eq!(messages[4].content, originals[4]);
}
