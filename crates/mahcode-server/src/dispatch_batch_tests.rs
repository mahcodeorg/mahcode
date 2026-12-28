use super::*;

#[tokio::test]
async fn queued_batch_persists_distinct_messages_and_runs_once_before_idle() {
    let Fixture {
        mut state,
        bus,
        session_id,
        _temp_dir,
    } = fixture();
    let skill_dir = _temp_dir.path().join(".mc/skills/batch-skill");
    std::fs::create_dir_all(&skill_dir).unwrap();
    std::fs::write(
        skill_dir.join("SKILL.md"),
        "---\nname: batch-skill\ndescription: batch test\n---\nBATCH_SKILL_CONTEXT",
    )
    .unwrap();
    let mut rx = bus.subscribe();
    let provider = Arc::new(ScriptedProvider::new(vec![vec![
        StreamChunk::Content("handled both".to_string()),
        StreamChunk::Done(None),
    ]]));
    state.provider = Some(provider.clone());
    let first_id = mahcode_core::MessageId::new();
    let second_id = mahcode_core::MessageId::new();
    let batch_id = mahcode_core::MessageId::new();
    let (ack_tx, mut ack_rx) = crate::ws_outbox::channel(crate::ws_outbox::MAX_QUEUED_BYTES);

    dispatch_turn_with_messages(
        state.clone(),
        session_id,
        vec![
            ("first queued".into(), Some(first_id)),
            ("second queued @batch-skill".into(), Some(second_id)),
        ],
        None,
        Some(ack_tx),
        Some(batch_id),
    )
    .await;

    let persisted = state.db.list_messages(&session_id).unwrap();
    assert_eq!(
        persisted
            .iter()
            .filter(|message| message.role == Role::User)
            .map(|message| message.content.as_str())
            .collect::<Vec<_>>(),
        ["first queued", "second queued @batch-skill"]
    );
    assert_eq!(
        provider.requests().len(),
        1,
        "one batch triggers one model turn"
    );
    assert!(
        provider.requests()[0].messages[0]
            .content
            .contains("BATCH_SKILL_CONTEXT")
    );
    assert_eq!(
        ack_rx.try_recv().unwrap(),
        serde_json::to_string(&crate::ws::ServerMessage::MessagesAccepted { batch_id }).unwrap()
    );
    let events = collect_events(&mut rx).await;
    assert!(
        events
            .iter()
            .any(|event| matches!(event, SystemEvent::TurnCompleted { .. }))
    );
    assert!(matches!(
        events.last(),
        Some(SystemEvent::SessionStatusChanged {
            status: SessionStatus::Idle,
            ..
        })
    ));
    assert!(
        state
            .active_steers
            .read()
            .unwrap()
            .get(&session_id)
            .is_none()
    );
}

#[test]
fn external_batch_prompt_includes_every_accepted_message() {
    use crate::dispatch::join_external_batch_prompt;
    assert_eq!(
        join_external_batch_prompt(&[], "fallback"),
        "fallback"
    );
    assert_eq!(
        join_external_batch_prompt(&["only one".into()], "fallback"),
        "only one"
    );
    assert_eq!(
        join_external_batch_prompt(&["first".into(), "second".into(), "third".into()], "first"),
        "first\n\nsecond\n\nthird"
    );
}
