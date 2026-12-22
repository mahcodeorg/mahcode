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

    // Seed 6 older turns so the 7th turn below creates compactable older history
    // while keeping the most recent 5 turns verbatim.
    for i in 1..=6 {
        let mut u = Message::user(session_id, format!("earlier question {i}"));
        u.created_at = Utc::now() - chrono::Duration::seconds(100 - i * 10);
        state.db.insert_message(&u).unwrap();
        let mut a = Message::assistant(session_id, format!("earlier answer {i}"));
        a.created_at = Utc::now() - chrono::Duration::seconds(99 - i * 10);
        state.db.insert_message(&a).unwrap();
    }

    let provider = Arc::new(ScriptedProvider::new(vec![
        vec![
            StreamChunk::Content("Initial detailed response about architecture.".to_string()),
            StreamChunk::Done(None),
        ],
        vec![
            StreamChunk::Content(
                "### Active Goals & Current State\nArchitecture established.".to_string(),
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
    let completed = compact_events
        .iter()
        .position(|event| matches!(event, SystemEvent::CompactionCompleted { .. }))
        .expect("manual compaction completion event");
    assert!(started < completed);
    assert!(compact_events.iter().any(|event| matches!(
        event,
        SystemEvent::CompactionCompleted {
            session_id: event_session,
            original_message_count: 14,
            compacted_message_count: 11,
            ..
        } if *event_session == session_id
    )));

    let db_messages = state.db.list_messages(&session_id).expect("messages load");
    assert_eq!(db_messages.len(), 15);
    assert!(
        db_messages
            .iter()
            .any(|m| crate::bot_compactor::is_bot_checkpoint_divider(&m.content)
                && m.content.contains("Architecture established."))
    );

    let cp = state
        .db
        .latest_bot_checkpoint(&session_id)
        .expect("checkpoint query")
        .expect("checkpoint exists");
    assert_eq!(cp.bot_id, None);
    assert!(cp.pending_external_seed);

    let requests = provider.requests();
    assert_eq!(
        requests.len(),
        2,
        "manual compaction must not request a follow-up turn"
    );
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

    // Seed 5 complete user turns after the tool call so the tool call falls
    // into `split.older` and gets summarized.
    for i in 1..=5 {
        let mut u = Message::user(session_id, format!("recent user {i}"));
        u.created_at = Utc::now() + chrono::Duration::milliseconds(100 + i * 10);
        state.db.insert_message(&u).unwrap();
        let mut a = Message::assistant(session_id, format!("recent assistant {i}"));
        a.created_at = Utc::now() + chrono::Duration::milliseconds(105 + i * 10);
        state.db.insert_message(&a).unwrap();
    }

    let provider = Arc::new(ScriptedProvider::new(vec![vec![
        StreamChunk::Content("A concise checkpoint.".into()),
        StreamChunk::Done(None),
    ]]));
    state.provider = Some(provider.clone());

    crate::dispatch_compact::dispatch_compact(state, session_id, None).await;

    let requests = provider.requests();
    let synthesis_user = requests[0]
        .messages
        .iter()
        .find(|message| message.role == Role::User)
        .expect("synthesis request has older-transcript user message");
    assert!(synthesis_user.content.contains("Tool output truncated"));
    assert!(synthesis_user.content.len() <= 64 * 1024);
}

/// `/compact` on an external-engine regular session runs through mahcode's
/// generic split-tail compactor instead of forwarding `/compact` or failing
/// as unsupported: writes a checkpoint divider stamped with `tokens_after`,
/// emits `CompactionStarted`/`CompactionCompleted`, sets
/// `pending_external_seed = true`, clears `session_engine_bindings`, and
/// prepares `<compacted-history>` + `<recent-transcript>` for the next turn.
#[tokio::test]
async fn compact_on_antigravity_session_uses_generic_pipeline_and_seeds_next_turn() {
    let Fixture {
        mut state,
        bus,
        session_id,
        ..
    } = fixture();
    let mut rx = bus.subscribe();
    state
        .db
        .update_session_selected_model(&session_id, Some("antigravity/gemini-4-hydrogen-high"))
        .expect("selected model saved");
    state
        .db
        .bind_engine_conversation(&session_id, "antigravity", "old-agy-conv-id")
        .expect("binding saved");

    // Seed 7 user/assistant turns so older turns are compacted and recent 5 stay verbatim.
    for i in 1..=7 {
        let mut u = Message::user(session_id, format!("user turn {i}"));
        u.created_at = Utc::now() + chrono::Duration::milliseconds(i * 10);
        state.db.insert_message(&u).unwrap();
        let mut a = Message::assistant(session_id, format!("assistant reply {i}"));
        a.created_at = Utc::now() + chrono::Duration::milliseconds(i * 10 + 5);
        state.db.insert_message(&a).unwrap();
    }

    let provider = Arc::new(ScriptedProvider::new(vec![vec![
        StreamChunk::Content("### Active Goals & Current State\nExternal session compacted.".into()),
        StreamChunk::Done(None),
    ]]));
    state.provider = Some(provider.clone());

    crate::dispatch_compact::dispatch_compact(
        state.clone(),
        session_id,
        Some("antigravity/gemini-4-hydrogen-high".into()),
    )
    .await;

    let events = collect_events(&mut rx).await;
    assert!(
        !events.iter().any(|e| matches!(e, SystemEvent::ErrorOccurred { .. })),
        "unexpected error events: {events:?}"
    );
    let started = events
        .iter()
        .position(|e| matches!(e, SystemEvent::CompactionStarted { session_id: sid } if *sid == session_id))
        .expect("CompactionStarted emitted");
    let completed = events
        .iter()
        .position(|e| matches!(e, SystemEvent::CompactionCompleted { session_id: sid, .. } if *sid == session_id))
        .expect("CompactionCompleted emitted");
    assert!(started < completed);

    let cp = state
        .db
        .latest_bot_checkpoint(&session_id)
        .expect("checkpoint lookup")
        .expect("checkpoint persisted");
    assert_eq!(cp.bot_id, None, "regular session checkpoint has null bot_id");
    assert!(cp.pending_external_seed);
    assert!(cp.summary.contains("External session compacted."));

    // Engine binding must be cleared so the next turn re-seeds cleanly.
    let binding = state
        .db
        .engine_binding(&session_id, "antigravity")
        .expect("binding lookup");
    assert!(binding.is_none(), "expected engine binding to be cleared");

    // Divider message carries token_usage stamped to tokens_after.
    let messages = state.db.list_messages(&session_id).unwrap();
    let divider = messages
        .iter()
        .find(|m| crate::bot_compactor::is_bot_checkpoint_divider(&m.content))
        .expect("checkpoint divider persisted");
    assert!(
        divider
            .token_usage
            .as_ref()
            .and_then(|u| u.context_tokens)
            .is_some_and(|t| t > 0)
    );

    // Next external turn seed picks up `<compacted-history>` + `<recent-transcript>`.
    let (seed_cp_id, seed_block) = crate::bot_compactor::build_external_checkpoint_seed(
        &state,
        session_id,
        "follow-up prompt",
    )
    .expect("external seed block built");
    assert_eq!(seed_cp_id, cp.id);
    assert!(seed_block.contains("<compacted-history>"));
    assert!(seed_block.contains("External session compacted."));
    assert!(seed_block.contains("<recent-transcript>"));
    assert!(seed_block.contains("user turn 7"));
}
