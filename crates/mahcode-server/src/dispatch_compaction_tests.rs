//! Manual and automatic compaction persistence and dispatch tests.

use super::*;

#[test]
fn compaction_continuation_is_replayed_until_assistant_reply_then_omitted() {
    for handoff in [
        "Manual context compaction just completed.",
        "Automatic context compaction occurred.",
    ] {
        let fixture = fixture();
        let checkpoint = Message::system(
            fixture.session_id,
            "<conversation-checkpoint>state</conversation-checkpoint>",
        );
        let mut continuation = Message::system(
            fixture.session_id,
            format!("{handoff} Rehydrate relevant details."),
        );
        continuation.created_at = checkpoint.created_at + chrono::Duration::milliseconds(1);
        fixture.state.db.insert_message_once(&checkpoint).unwrap();
        fixture.state.db.insert_message_once(&continuation).unwrap();

        let pending = load_session_history(&fixture.state.db, &fixture.session_id).unwrap();
        assert!(
            pending
                .iter()
                .any(|message| message.content.starts_with(handoff))
        );

        let mut assistant = Message::assistant(fixture.session_id, "Resumed from checkpoint.");
        assistant.created_at = continuation.created_at + chrono::Duration::milliseconds(1);
        fixture.state.db.insert_message_once(&assistant).unwrap();

        let reloaded = load_session_history(&fixture.state.db, &fixture.session_id).unwrap();
        assert!(
            reloaded
                .iter()
                .any(|message| message.content.starts_with("<conversation-checkpoint>"))
        );
        assert!(
            !reloaded
                .iter()
                .any(|message| message.content.starts_with(handoff))
        );
        assert!(
            reloaded
                .iter()
                .any(|message| message.content == "Resumed from checkpoint.")
        );
    }
}

#[tokio::test]
async fn manual_dispatch_compact_persists_summary_and_stops_without_resuming_generation() {
    let Fixture {
        mut state,
        bus,
        session_id,
        ..
    } = fixture();
    let mut rx = bus.subscribe();

    let provider = Arc::new(ScriptedProvider::new(vec![
        vec![
            StreamChunk::Content("Initial detailed response about architecture.".to_string()),
            StreamChunk::Done(None),
        ],
        vec![
            StreamChunk::Thinking("Summarizing key decisions...".to_string()),
            StreamChunk::Content(
                "### Objective & Current Goal\nArchitecture established.".to_string(),
            ),
            StreamChunk::Done(None),
        ],
    ]));
    state.provider = Some(provider.clone());

    dispatch_turn(
        state.clone(),
        session_id,
        "explain the architecture".to_string(),
        None,
    )
    .await;
    let _ = collect_events(&mut rx).await;

    crate::dispatch_compact::dispatch_compact(state.clone(), session_id, None).await;
    let compact_events = collect_events(&mut rx).await;
    let started = compact_events
        .iter()
        .position(|event| matches!(event, SystemEvent::CompactionStarted { .. }))
        .expect("manual compaction start event");
    let first_summary_delta = compact_events
        .iter()
        .position(|event| {
            matches!(
                event,
                SystemEvent::ThinkingDelta { .. } | SystemEvent::TokenDelta { .. }
            )
        })
        .expect("summary stream event");
    let completed = compact_events
        .iter()
        .position(|event| matches!(event, SystemEvent::CompactionCompleted { .. }))
        .expect("manual compaction completion event");
    assert!(started < first_summary_delta && first_summary_delta < completed);
    assert!(compact_events.iter().any(|event| matches!(
        event,
        SystemEvent::ThinkingDelta { delta, .. } if delta.contains("Summarizing key decisions")
    )));
    assert!(compact_events.iter().any(|event| matches!(
        event,
        SystemEvent::TokenDelta { delta, .. } if delta.contains("Architecture established")
    )));
    assert!(compact_events.iter().any(|event| matches!(
        event,
        SystemEvent::CompactionCompleted {
            session_id: event_session,
            original_message_count: 2,
            compacted_message_count: 1,
            ..
        } if *event_session == session_id
    )));

    let db_messages = state.db.list_messages(&session_id).expect("messages load");
    assert_eq!(db_messages.len(), 4);
    assert_eq!(db_messages[0].role, Role::User);
    assert_eq!(db_messages[0].content, "explain the architecture");
    assert_eq!(db_messages[1].role, Role::Assistant);
    assert_eq!(db_messages[2].role, Role::Assistant);
    assert!(db_messages[2].content.contains("Architecture established."));
    assert_eq!(db_messages[3].role, Role::System);
    assert!(
        db_messages[3]
            .content
            .starts_with("<conversation-checkpoint>")
    );
    assert!(!db_messages.iter().any(|message| {
        message
            .content
            .contains("context compaction just completed")
    }));

    let requests = provider.requests();
    assert_eq!(
        requests.len(),
        2,
        "manual compaction must not request a follow-up turn"
    );
    assert!(requests[1].messages.iter().any(|message| {
        message.role == Role::System
            && message
                .content
                .contains("This compaction was triggered manual")
    }));
}

#[tokio::test]
async fn manual_compaction_bounds_and_normalizes_tool_history_before_synthesis() {
    let Fixture {
        mut state,
        session_id,
        ..
    } = fixture();
    let assistant = Message::assistant(session_id, "Inspecting a large tool result.");
    let assistant_id = assistant.id;
    state.db.insert_message(&assistant).unwrap();
    let huge_output = "sensitive tool output ".repeat(20_000);
    state
        .db
        .insert_tool_call(&ToolCallRecord {
            id: format!("{assistant_id}:large-result"),
            session_id,
            message_id: Some(assistant_id),
            tool_name: "read".into(),
            arguments: serde_json::json!({ "path": "large.txt" }),
            result: Some(huge_output),
            is_error: false,
            duration_ms: Some(1),
            created_at: Utc::now(),
        })
        .unwrap();

    let provider = Arc::new(ScriptedProvider::new(vec![vec![
        StreamChunk::Content("A concise checkpoint.".into()),
        StreamChunk::Done(None),
    ]]));
    state.provider = Some(provider.clone());

    crate::dispatch_compact::dispatch_compact(state, session_id, None).await;

    let requests = provider.requests();
    let synthesis_tool = requests[0]
        .messages
        .iter()
        .find(|message| message.role == Role::Tool)
        .expect("synthesis request retains normalized tool history");
    assert!(synthesis_tool.content.len() <= 32 * 1024);
    assert!(synthesis_tool.content.contains("Tool output truncated"));
    assert_eq!(
        synthesis_tool.tool_results[0].output, synthesis_tool.content,
        "both provider-facing representations must use the same bounded output"
    );
}
