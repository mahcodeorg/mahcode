use crate::event::{EventBus, SystemEvent};
use crate::model::{SessionId, SessionStatus};

fn delta(session_id: SessionId, delta: &str, thinking: bool) -> SystemEvent {
    SystemEvent::SessionSummaryProgress {
        session_id,
        delta: delta.to_string(),
        thinking,
        words: 0,
    }
}

fn started() -> (EventBus, SessionId) {
    let bus = EventBus::default();
    let id = SessionId::new();
    let _ = bus.publish(SystemEvent::CompactionStarted { session_id: id });
    (bus, id)
}

#[test]
fn stages_follow_the_events_and_words_are_counted_across_chunks() {
    let (bus, id) = started();
    let mut rx = bus.subscribe();
    let fresh = bus.summary_progress(&id).expect("running");
    assert!(fresh.compaction_ms.is_some());
    assert!(!fresh.writing && !fresh.thinking && !fresh.queued);

    let _ = bus.publish(SystemEvent::UtilityQueued {
        session_id: id,
        waiting: true,
    });
    assert!(bus.summary_progress(&id).expect("running").queued);

    let _ = bus.publish(delta(id, "hmm", true));
    let thinking = bus.summary_progress(&id).expect("running");
    assert!(thinking.thinking && !thinking.writing && !thinking.queued);
    assert_eq!(thinking.words, 0);

    let _ = bus.publish(delta(id, "one tw", false));
    let _ = bus.publish(delta(id, "o three", false));
    let writing = bus.summary_progress(&id).expect("running");
    assert!(writing.writing);
    assert_eq!(writing.words, 3);

    let stamped: Vec<usize> = std::iter::from_fn(|| rx.try_recv().ok())
        .filter_map(|event| match event {
            SystemEvent::SessionSummaryProgress { words, .. } => Some(words),
            _ => None,
        })
        .collect();
    assert_eq!(stamped, [0, 2, 3]);
}

#[test]
fn a_discarding_retry_starts_the_count_over() {
    let (bus, id) = started();
    let _ = bus.publish(delta(id, "one two", false));
    let _ = bus.publish(SystemEvent::UtilityRetry {
        session_id: id,
        attempt: 1,
        max_retries: 3,
        retry_in_seconds: 2,
        error: "overloaded".into(),
        discard_preview: true,
    });
    let snapshot = bus.summary_progress(&id).expect("running");
    assert_eq!(snapshot.words, 0);
    assert!(!snapshot.writing);
    assert_eq!(snapshot.retry.expect("retry").error, "overloaded");
}

#[test]
fn completion_failure_and_cancel_clear_the_record() {
    let (bus, id) = started();
    let _ = bus.publish(SystemEvent::CompactionCompleted {
        session_id: id,
        original_message_count: 2,
        compacted_message_count: 1,
        tokens_before: 2,
        tokens_after: 1,
        summary: None,
    });
    assert!(bus.summary_progress(&id).is_none());

    let (bus, id) = started();
    let _ = bus.publish(SystemEvent::SessionStatusChanged {
        session_id: id,
        status: SessionStatus::Running,
    });
    assert!(bus.summary_progress(&id).is_some());
    let _ = bus.publish(SystemEvent::SessionStatusChanged {
        session_id: id,
        status: SessionStatus::Idle,
    });
    assert!(bus.summary_progress(&id).is_none());

    let (bus, id) = started();
    drop(bus.compaction_scope(id));
    assert!(bus.summary_progress(&id).is_none());
}

#[test]
fn a_handoff_survives_status_changes_until_it_finishes() {
    let bus = EventBus::default();
    let id = SessionId::new();
    let _ = bus.publish(SystemEvent::SessionHandoffStarted {
        session_id: id,
        model: "m".into(),
        override_current: true,
    });
    let _ = bus.publish(SystemEvent::SessionStatusChanged {
        session_id: id,
        status: SessionStatus::Idle,
    });
    assert!(bus.summary_progress(&id).expect("running").handoff_ms.is_some());
    let _ = bus.publish(SystemEvent::SessionHandoffFinished {
        session_id: id,
        new_session_id: None,
        error: Some("boom".into()),
    });
    assert!(bus.summary_progress(&id).is_none());
}
