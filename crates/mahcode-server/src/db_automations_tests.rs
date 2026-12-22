use chrono::{Duration, Utc};
use rusqlite::Connection;

use super::automations::{AutomationRecord, AutomationRunRecord, MAX_RUNS_PER_AUTOMATION};
use super::*;

fn project(db: &Database) -> String {
    db.insert_project(&ProjectRecord {
        id: "p1".into(),
        path: "/tmp/automation-db-test".into(),
        name: "p".into(),
        created_at: Utc::now(),
    })
    .unwrap();
    "p1".into()
}

fn automation(project_id: &str) -> AutomationRecord {
    let now = Utc::now();
    AutomationRecord {
        id: uuid::Uuid::new_v4().to_string(),
        name: "a".into(),
        project_id: project_id.into(),
        prompt: "hi".into(),
        schedule_json: r#"{"type":"interval","every_seconds":3600}"#.into(),
        enabled: true,
        model: None,
        agent: None,
        session_ttl_seconds: Some(600),
        overlap: "skip".into(),
        catch_up: "skip".into(),
        target_bot_id: None,
        next_run_at: Some(now + Duration::minutes(5)),
        created_at: now,
        updated_at: now,
    }
}

fn run(automation_id: &str, offset: i64) -> AutomationRunRecord {
    let at = Utc::now() + Duration::seconds(offset);
    AutomationRunRecord {
        id: uuid::Uuid::new_v4().to_string(),
        automation_id: automation_id.into(),
        session_id: None,
        trigger: "schedule".into(),
        scheduled_for: at,
        started_at: at,
        finished_at: None,
        status: "running".into(),
        error: None,
    }
}

#[test]
fn migration_adds_tables_and_session_column_to_legacy_db() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("legacy.db");
    {
        let conn = Connection::open(&path).unwrap();
        conn.execute_batch(SCHEMA).unwrap();
    }
    let db = Database::open(&path).unwrap();
    let conn = db.lock();
    for table in ["automations", "automation_runs"] {
        let count: i64 = conn
            .query_row("SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name=?1", [table], |r| r.get(0))
            .unwrap();
        assert_eq!(count, 1, "{table}");
    }
    let has_column = conn
        .prepare("PRAGMA table_info(sessions)")
        .unwrap()
        .query_map([], |row| row.get::<_, String>(1))
        .unwrap()
        .any(|name| name.unwrap() == "automation_id");
    assert!(has_column);
    drop(conn);
    drop(db);
    Database::open(&path).expect("migration is idempotent");
}

#[test]
fn crud_due_and_soonest() {
    let db = Database::open_in_memory().unwrap();
    let pid = project(&db);
    let mut a = automation(&pid);
    db.insert_automation(&a).unwrap();
    assert_eq!(db.get_automation(&a.id).unwrap().unwrap().session_ttl_seconds, Some(600));
    assert!(db.due_automations(Utc::now()).unwrap().is_empty());
    assert_eq!(db.due_automations(Utc::now() + Duration::minutes(6)).unwrap().len(), 1);
    assert!(db.soonest_automation_run().unwrap().is_some());
    a.name = "renamed".into();
    a.enabled = false;
    assert!(db.update_automation(&a).unwrap());
    assert_eq!(db.get_automation(&a.id).unwrap().unwrap().name, "renamed");
    assert!(db.due_automations(Utc::now() + Duration::days(1)).unwrap().is_empty());
    assert_eq!(db.list_automations(Some(&pid)).unwrap().len(), 1);
    assert!(db.list_automations(Some("other")).unwrap().is_empty());
    assert!(db.delete_automation(&a.id).unwrap());
    assert!(db.get_automation(&a.id).unwrap().is_none());
}

#[test]
fn runs_are_pruned_and_cascade_with_automation_and_project() {
    let db = Database::open_in_memory().unwrap();
    let pid = project(&db);
    let a = automation(&pid);
    db.insert_automation(&a).unwrap();
    for offset in 0..(MAX_RUNS_PER_AUTOMATION + 5) {
        db.insert_automation_run(&run(&a.id, offset)).unwrap();
    }
    let runs = db.list_automation_runs(&a.id, 1000).unwrap();
    assert_eq!(runs.len() as i64, MAX_RUNS_PER_AUTOMATION);
    assert!(runs[0].started_at > runs[1].started_at, "newest first");
    let first = &runs[0].id;
    assert!(db.finish_automation_run(first, "succeeded", None, Utc::now()).unwrap());
    assert!(!db.finish_automation_run(first, "failed", None, Utc::now()).unwrap(), "only running runs finish");
    db.delete_project(&pid).unwrap();
    assert!(db.get_automation(&a.id).unwrap().is_none());
    assert!(db.list_automation_runs(&a.id, 10).unwrap().is_empty());
}

#[test]
fn session_automation_tag_round_trips() {
    let db = Database::open_in_memory().unwrap();
    let pid = project(&db);
    let session = mahcode_core::Session::new("Code", &pid, None);
    db.insert_session(&session).unwrap();
    assert_eq!(db.get_session(&session.id).unwrap().unwrap().automation_id, None);
    db.set_session_automation(&session.id, "auto-1").unwrap();
    let record = db.get_session(&session.id).unwrap().unwrap();
    assert_eq!(record.automation_id.as_deref(), Some("auto-1"));
    assert_eq!(serde_json::to_value(&record).unwrap()["automation_id"], "auto-1");
}
