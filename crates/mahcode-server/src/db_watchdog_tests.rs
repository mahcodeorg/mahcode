use super::{Database, ProjectRecord, SessionStopSource};
use mahcode_core::{Session, SessionId};

fn fixture() -> (Database, SessionId) {
    let db = Database::open_in_memory().unwrap();
    db.insert_project(&ProjectRecord {
        id: "watchdog-project".into(),
        path: "/tmp/watchdog-project".into(),
        name: "watchdog".into(),
        created_at: chrono::Utc::now(),
    })
    .unwrap();
    let session = Session::new("Code", "watchdog-project", None);
    let id = session.id;
    db.insert_session(&session).unwrap();
    (db, id)
}

#[test]
fn session_watchdog_flag_defaults_off_and_round_trips() {
    let (db, session_id) = fixture();
    assert!(!db.session_watchdog_enabled(&session_id).unwrap(), "absent row means opted out");
    db.set_session_watchdog_enabled(&session_id, true).unwrap();
    assert!(db.session_watchdog_enabled(&session_id).unwrap());
    db.set_session_watchdog_enabled(&session_id, true).unwrap();
    assert!(db.session_watchdog_enabled(&session_id).unwrap());
    db.set_session_watchdog_enabled(&session_id, false).unwrap();
    assert!(!db.session_watchdog_enabled(&session_id).unwrap());
}

#[test]
fn session_watchdog_flag_cascades_on_session_delete() {
    let (db, session_id) = fixture();
    db.set_session_watchdog_enabled(&session_id, true).unwrap();
    db.update_session_status(&session_id, mahcode_core::SessionStatus::Idle).unwrap();
    db.delete_session(&session_id).unwrap();
    let conn = db.lock();
    let rows: i64 = conn
        .query_row("SELECT COUNT(*) FROM session_watchdog", [], |row| row.get(0))
        .unwrap();
    assert_eq!(rows, 0, "deleting a session removes its watchdog opt-in");
}

#[test]
fn manual_stop_latch_survives_until_explicit_clear() {
    let (db, session_id) = fixture();
    assert_eq!(db.stop_latch_source(&session_id).unwrap(), None);
    db.set_stop_latch(&session_id, SessionStopSource::ManualUser)
        .unwrap();
    assert!(db.has_stop_latch(&session_id).unwrap());
    assert_eq!(
        db.stop_latch_source(&session_id).unwrap(),
        Some(SessionStopSource::ManualUser)
    );
    db.clear_stop_latch(&session_id).unwrap();
    assert!(!db.has_stop_latch(&session_id).unwrap());
}

#[test]
fn watchdog_processing_claims_coalesce_and_can_be_cleared() {
    let (db, session_id) = fixture();
    assert!(db.begin_watchdog_processing(&session_id).unwrap());
    assert!(!db.begin_watchdog_processing(&session_id).unwrap());
    assert!(db.watchdog_processing(&session_id).unwrap());
    db.finish_watchdog_processing(&session_id).unwrap();
    assert!(!db.watchdog_processing(&session_id).unwrap());
}

#[test]
fn periodic_processing_can_start_while_stop_handoff_is_reserved() {
    let (db, session_id) = fixture();
    assert!(db.reserve_watchdog_stop(&session_id).unwrap());
    assert!(db.watchdog_processing(&session_id).unwrap());
    assert!(db.begin_watchdog_processing(&session_id).unwrap());
    assert!(!db.promote_watchdog_stop_reservation(&session_id).unwrap());
    db.finish_watchdog_processing(&session_id).unwrap();
    assert!(db.promote_watchdog_stop_reservation(&session_id).unwrap());
    assert!(db.watchdog_processing(&session_id).unwrap());
    db.finish_watchdog_processing(&session_id).unwrap();
    assert!(!db.watchdog_processing(&session_id).unwrap());
}
