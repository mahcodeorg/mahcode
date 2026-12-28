use mahcode_core::SessionId;

use super::{
    ClientCommand, ServerMessage, WATCH_MAX_SESSIONS, normalize_watch_ids, watched_contains,
};

#[test]
fn normalize_watch_ids_deduplicates_and_caps_at_max() {
    let ids: Vec<SessionId> = (0..12).map(|_| SessionId::new()).collect();
    let input = vec![
        ids[0], ids[1], ids[0], ids[2], ids[3], ids[4], ids[5], ids[6], ids[7], ids[8], ids[9],
    ];
    let normalized = normalize_watch_ids(input);
    assert_eq!(normalized.len(), WATCH_MAX_SESSIONS);
    assert_eq!(normalized[0], ids[0]);
    assert_eq!(normalized[1], ids[1]);
    assert_eq!(normalized[2], ids[2]);
    assert_eq!(normalized[7], ids[7]);
    assert!(!normalized.contains(&ids[8]));
}

#[test]
fn watched_contains_handles_all_empty_and_populated() {
    let a = SessionId::new();
    let b = SessionId::new();
    assert!(!watched_contains(&None, a));
    assert!(!watched_contains(&Some(vec![]), a));
    assert!(watched_contains(&Some(vec![a]), a));
    assert!(!watched_contains(&Some(vec![a]), b));
    assert!(watched_contains(&Some(vec![a, b]), b));
}

#[test]
fn watch_command_and_watching_message_serde_roundtrip() {
    let a = SessionId::new();
    let b = SessionId::new();
    let raw = serde_json::json!({
        "command": "watch",
        "session_ids": [a, b]
    });
    let cmd: ClientCommand = serde_json::from_value(raw).expect("parse watch command");
    match cmd {
        ClientCommand::Watch { session_ids } => assert_eq!(session_ids, vec![a, b]),
        other => panic!("unexpected command: {other:?}"),
    }

    let reply = ServerMessage::Watching {
        session_ids: vec![a, b],
    };
    let json = serde_json::to_value(&reply).expect("serialize watching");
    assert_eq!(json["kind"], "watching");
    assert_eq!(json["session_ids"].as_array().expect("arr").len(), 2);
}

#[test]
fn retarget_only_applies_to_legacy_subscribe() {
    use super::maybe_retarget_single_subscription;
    let a = SessionId::new();
    let b = SessionId::new();
    let mut watched = Some(vec![a]);
    maybe_retarget_single_subscription(&mut watched, false, b);
    assert_eq!(watched, Some(vec![a]));
    maybe_retarget_single_subscription(&mut watched, true, b);
    assert_eq!(watched, Some(vec![b]));
}

#[test]
fn lag_tells_the_client_to_reread_each_watched_session() {
    use super::resync_after_lag;
    let state = crate::ws_tests::test_state().0;
    let watched = SessionId::new();
    let (tx, mut rx) = crate::ws_outbox::channel(crate::ws_outbox::MAX_QUEUED_BYTES);
    let mut children = std::collections::HashSet::new();

    resync_after_lag(&state, &None, &mut children, &tx).unwrap();
    assert!(rx.try_recv().is_err(), "an unfiltered client names no session");

    resync_after_lag(&state, &Some(vec![watched]), &mut children, &tx).unwrap();
    let sent: Vec<serde_json::Value> = std::iter::from_fn(|| rx.try_recv().ok())
        .map(|raw| serde_json::from_str(&raw).unwrap())
        .collect();
    assert!(sent.iter().any(|m| m["kind"] == "event"
        && m["type"] == "session_history_changed"
        && m["session_id"] == serde_json::json!(watched)));
}

#[test]
fn compaction_events_are_global_for_sidebar_indicators() {
    use super::is_global_event;
    use mahcode_core::SystemEvent;
    let session_id = SessionId::new();
    assert!(is_global_event(&SystemEvent::CompactionStarted { session_id }));
    assert!(is_global_event(&SystemEvent::CompactionCompleted {
        session_id,
        original_message_count: 10,
        compacted_message_count: 6,
        tokens_before: 1000,
        tokens_after: 300,
        summary: None,
    }));
}
