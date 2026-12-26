use chrono::Utc;
use mahcode_agent::utility_queue::Urgency;
use mahcode_core::{Session, SessionStatus, SystemEvent};

use crate::automation_test_support::{PROJECT, harness};
use crate::bot_compactor::CompactionRunGuard;

fn seed_session(state: &crate::AppState, status: SessionStatus, read: bool) -> mahcode_core::SessionId {
    let mut session = Session::new("Code", PROJECT, None);
    session.status = status;
    let id = session.id;
    state.db.insert_session(&session).unwrap();
    // Establish an initial terminal status_changed_at timestamp.
    state.db.update_session_status(&id, status).unwrap();
    if read {
        let later = (Utc::now() + chrono::Duration::seconds(1)).to_rfc3339();
        state
            .db
            .lock()
            .execute(
                "UPDATE sessions SET last_read_at = ?1 WHERE id = ?2",
                rusqlite::params![later, id.0],
            )
            .unwrap();
    } else {
        let earlier = (Utc::now() - chrono::Duration::seconds(60)).to_rfc3339();
        state
            .db
            .lock()
            .execute(
                "UPDATE sessions SET last_read_at = ?1 WHERE id = ?2",
                rusqlite::params![earlier, id.0],
            )
            .unwrap();
    }
    id
}

#[test]
fn preserving_read_helpers_keep_read_and_unread_state_unchanged() {
    let h = harness();
    let read_id = seed_session(&h.state, SessionStatus::Idle, true);
    let unread_id = seed_session(&h.state, SessionStatus::Idle, false);

    let read_before = h.state.db.get_session(&read_id).unwrap().unwrap();
    let unread_before = h.state.db.get_session(&unread_id).unwrap().unwrap();
    assert!(!read_before.unread);
    assert!(unread_before.unread);

    h.state
        .db
        .update_session_status_preserving_read(&read_id, SessionStatus::Running)
        .unwrap();
    h.state
        .db
        .finish_session_run_preserving_read(&read_id, SessionStatus::Idle, "completed")
        .unwrap();

    let read_after = h.state.db.get_session(&read_id).unwrap().unwrap();
    assert_eq!(read_after.status, SessionStatus::Idle);
    assert_eq!(read_after.status_changed_at, read_before.status_changed_at);
    assert!(!read_after.unread);
    assert_eq!(read_after.last_outcome.as_deref(), Some("completed"));

    h.state
        .db
        .update_session_status_preserving_read(&unread_id, SessionStatus::Running)
        .unwrap();
    h.state
        .db
        .finish_session_run_preserving_read(&unread_id, SessionStatus::Idle, "completed")
        .unwrap();

    let unread_after = h.state.db.get_session(&unread_id).unwrap().unwrap();
    assert_eq!(unread_after.status, SessionStatus::Idle);
    assert_eq!(
        unread_after.status_changed_at,
        unread_before.status_changed_at
    );
    assert!(unread_after.unread);
}

#[tokio::test]
async fn compaction_run_guard_preserves_read_state_and_emits_read_changed() {
    let h = harness();
    let read_id = seed_session(&h.state, SessionStatus::Idle, true);
    let unread_id = seed_session(&h.state, SessionStatus::Idle, false);

    let mut events = h.state.event_bus.subscribe();

    // 1. Read session stays read on finish().
    let guard = CompactionRunGuard::start(&h.state, read_id, SessionStatus::Idle, Urgency::waiting());
    guard.finish(4, 2, 100, 40, "summary".into());
    let read_after = h.state.db.get_session(&read_id).unwrap().unwrap();
    assert!(!read_after.unread);

    let mut saw_read_changed_false = false;
    while let Ok(ev) = events.try_recv() {
        if let SystemEvent::SessionReadChanged {
            session_id,
            unread,
            ..
        } = ev
            && session_id == read_id
        {
            assert!(!unread);
            saw_read_changed_false = true;
        }
    }
    assert!(saw_read_changed_false);

    // 2. Unread session stays unread on stopped() and fail().
    let guard =
        CompactionRunGuard::start(&h.state, unread_id, SessionStatus::Idle, Urgency::waiting());
    guard.stopped();
    let unread_after = h.state.db.get_session(&unread_id).unwrap().unwrap();
    assert!(unread_after.unread);

    let mut saw_read_changed_true = false;
    while let Ok(ev) = events.try_recv() {
        if let SystemEvent::SessionReadChanged {
            session_id,
            unread,
            ..
        } = ev
            && session_id == unread_id
        {
            assert!(unread);
            saw_read_changed_true = true;
        }
    }
    assert!(saw_read_changed_true);

    let guard =
        CompactionRunGuard::start(&h.state, read_id, SessionStatus::Idle, Urgency::waiting());
    guard.fail("boom".into());
    assert!(!h.state.db.get_session(&read_id).unwrap().unwrap().unread);
}
