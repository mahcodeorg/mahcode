//! Unit tests for [`crate::db_migrations_bots`] and [`crate::db_bots`].

use chrono::Utc;
use mahcode_core::{Session, SessionId, SessionStatus};
use rusqlite::params;

use crate::db::Database;
use crate::db_bots::{
    BotCheckpointRecord, BotPatch, BotRecord, DEFAULT_AUTO_COMPACT_TOKENS,
    DEFAULT_KEEP_RECENT_TURNS,
};
use crate::db_migrations_bots::migrate_bots;
use crate::ProjectRecord;

fn open_test_db() -> Database {
    Database::open_in_memory().expect("open in-memory db")
}

fn seed_project(db: &Database, id: &str) {
    db.insert_project(&ProjectRecord {
        id: id.to_string(),
        path: format!("/tmp/{id}"),
        name: id.to_string(),
        created_at: Utc::now(),
    })
    .expect("insert project");
}

fn seed_session(db: &Database, project_id: &str, owner: Option<SessionId>) -> SessionId {
    let mut session = Session::new("Code", project_id, None);
    session.status = SessionStatus::Idle;
    session.title = Some("bot-session".to_string());
    db.insert_session(&session).expect("insert session");
    if let Some(owner_id) = owner {
        db.set_session_owner(&session.id, Some(&owner_id))
            .expect("set owner");
    }
    session.id
}

fn sample_bot(id: &str, project_id: &str, session_id: SessionId, created_at: i64) -> BotRecord {
    BotRecord {
        id: id.to_string(),
        project_id: project_id.to_string(),
        session_id,
        name: format!("Bot {id}"),
        description: String::new(),
        icon: "bot".to_string(),
        color: "purple".to_string(),
        instructions: "Manage tasks".to_string(),
        compactor_model: None,
        compactor_prompt: None,
        auto_compact_tokens: Some(DEFAULT_AUTO_COMPACT_TOKENS),
        auto_compact_on_idle: false,
        keep_recent_turns: DEFAULT_KEEP_RECENT_TURNS,
        context_enabled: false,
        quota_resume_enabled: false,
        kind: Default::default(),
        permissions: None,
        folder_created: false,
        created_at,
        updated_at: created_at,
    }
}

#[test]
fn migrate_bots_is_idempotent_and_adds_target_bot_id() {
    let db = open_test_db();
    let conn = db.lock();
    migrate_bots(&conn).expect("re-run migrate_bots");

    let has_col = |table: &str, col: &str| -> bool {
        let mut stmt = conn
            .prepare(&format!("PRAGMA table_info({table})"))
            .expect("pragma");
        stmt.query_map([], |row| row.get::<_, String>(1))
            .expect("query")
            .any(|name| name.expect("col") == col)
    };
    assert!(has_col("bots", "session_id"));
    assert!(has_col("bot_checkpoints", "pending_external_seed"));
    assert!(has_col("automations", "target_bot_id"));
}

#[test]
fn migrate_bots_leaves_saved_compaction_settings_alone() {
    let db = open_test_db();
    seed_project(&db, "p1");
    let s1 = seed_session(&db, "p1", None);
    let mut saved = sample_bot("b1", "p1", s1, 100);
    saved.auto_compact_tokens = Some(200_000);
    saved.keep_recent_turns = 5;
    db.insert_bot(&saved).unwrap();
    migrate_bots(&db.lock()).expect("migrate again");

    let bot = db.get_bot("b1").unwrap().expect("row survives");
    assert_eq!(bot.auto_compact_tokens, Some(200_000));
    assert_eq!(bot.keep_recent_turns, 5);
    assert!(!bot.auto_compact_on_idle);
    assert!(!bot.context_enabled);
    assert!(!bot.quota_resume_enabled);
}

#[test]
fn new_bots_table_defaults_behavior_flags_to_enabled() {
    let db = open_test_db();
    seed_project(&db, "p1");
    let s1 = seed_session(&db, "p1", None);
    {
        let conn = db.lock();
        conn.execute(
            "INSERT INTO bots (id, project_id, session_id, name, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, 1, 1)",
            params!["b-default", "p1", s1.0, "Default Bot"],
        )
        .expect("insert with schema defaults");
    }

    let bot = db.get_bot("b-default").unwrap().expect("row exists");
    assert!(bot.auto_compact_on_idle);
    assert!(bot.context_enabled);
    assert!(bot.quota_resume_enabled);
}

#[test]
fn migrate_bots_adds_description_to_old_table_and_keeps_rows() {
    let db = open_test_db();
    seed_project(&db, "p1");
    let s1 = seed_session(&db, "p1", None);
    db.insert_bot(&sample_bot("b1", "p1", s1, 100)).unwrap();
    {
        let conn = db.lock();
        conn.execute("ALTER TABLE bots DROP COLUMN description", [])
            .expect("simulate old table");
        migrate_bots(&conn).expect("upgrade old table");
        migrate_bots(&conn).expect("idempotent");
    }

    let bot = db.get_bot("b1").unwrap().expect("row survives");
    assert_eq!(bot.name, "Bot b1");
    assert_eq!(bot.instructions, "Manage tasks");
    assert_eq!(bot.updated_at, 100);
    assert_eq!(bot.description, "");
}

#[test]
fn bot_crud_and_lookup_by_session() {
    let db = open_test_db();
    seed_project(&db, "p1");
    seed_project(&db, "p2");

    let s1 = seed_session(&db, "p1", None);
    let s2 = seed_session(&db, "p2", None);
    let b1 = sample_bot("b1", "p1", s1, 100);
    let b2 = sample_bot("b2", "p2", s2, 200);

    db.insert_bot(&b1).expect("insert b1");
    db.insert_bot(&b2).expect("insert b2");

    assert_eq!(db.get_bot("b1").unwrap(), Some(b1.clone()));
    assert_eq!(db.get_bot_by_session_id(&s1).unwrap(), Some(b1.clone()));
    assert_eq!(db.get_bot_by_session_id(&SessionId::new()).unwrap(), None);

    assert_eq!(db.list_bots(None).unwrap().len(), 2);
    assert_eq!(db.list_bots(Some("p1")).unwrap(), vec![b1]);
    assert_eq!(db.list_bots(Some("p1")).unwrap().len(), 1);
    assert_eq!(db.list_bots(Some("missing")).unwrap().len(), 0);

    let updated = db
        .update_bot(
            "b1",
            &BotPatch {
                name: Some("Renamed".to_string()),
                description: Some("Ships builds".to_string()),
                instructions: Some("New charter".to_string()),
                compactor_model: Some(Some("native-fast".to_string())),
                auto_compact_tokens: Some(None),
                keep_recent_turns: Some(8),
                ..Default::default()
            },
        )
        .unwrap()
        .expect("updated bot");
    assert_eq!(updated.name, "Renamed");
    assert_eq!(updated.instructions, "New charter");
    assert_eq!(updated.description, "Ships builds");
    assert_eq!(db.get_bot("b1").unwrap(), Some(updated.clone()));
    assert_eq!(updated.compactor_model.as_deref(), Some("native-fast"));
    assert_eq!(updated.auto_compact_tokens, None);
    assert_eq!(updated.keep_recent_turns, 8);
    assert!(updated.updated_at >= 100);

    assert!(db.update_bot("missing", &BotPatch::default()).unwrap().is_none());
    assert!(db.delete_bot("b1").unwrap());
    assert!(!db.delete_bot("b1").unwrap());
    assert_eq!(db.list_bots(Some("p1")).unwrap().len(), 0);
}

#[test]
fn checkpoints_latest_and_clear_pending_external_seed() {
    let db = open_test_db();
    seed_project(&db, "p1");
    let s1 = seed_session(&db, "p1", None);
    let b1 = sample_bot("b1", "p1", s1, 100);
    db.insert_bot(&b1).unwrap();

    assert_eq!(db.latest_bot_checkpoint(&s1).unwrap(), None);

    let cp1 = BotCheckpointRecord {
        id: "cp1".to_string(),
        bot_id: Some("b1".to_string()),
        session_id: s1,
        summary: "older summary".to_string(),
        tail_start_message_id: Some("m1".to_string()),
        divider_message_id: None,
        compactor_model: "model-a".to_string(),
        context_tokens_before: Some(150_000),
        pending_external_seed: false,
        created_at: 1000,
    };
    let cp2 = BotCheckpointRecord {
        id: "cp2".to_string(),
        bot_id: Some("b1".to_string()),
        session_id: s1,
        summary: "newer summary".to_string(),
        tail_start_message_id: Some("m5".to_string()),
        divider_message_id: Some("d1".to_string()),
        compactor_model: "model-b".to_string(),
        context_tokens_before: Some(210_000),
        pending_external_seed: true,
        created_at: 2000,
    };
    db.insert_bot_checkpoint(&cp1).unwrap();
    db.insert_bot_checkpoint(&cp2).unwrap();

    let latest = db.latest_bot_checkpoint(&s1).unwrap().expect("latest");
    assert_eq!(latest.id, "cp2");
    assert!(latest.pending_external_seed);

    db.clear_pending_external_seed("cp2").unwrap();
    let refreshed = db.latest_bot_checkpoint(&s1).unwrap().expect("refreshed");
    assert!(!refreshed.pending_external_seed);
}

#[test]
fn counts_schedules_and_managed_sessions() {
    let db = open_test_db();
    seed_project(&db, "p1");
    let bot_session = seed_session(&db, "p1", None);
    let _worker1 = seed_session(&db, "p1", Some(bot_session));
    let _worker2 = seed_session(&db, "p1", Some(bot_session));
    let _other = seed_session(&db, "p1", None);

    db.insert_bot(&sample_bot("b1", "p1", bot_session, 100))
        .unwrap();

    {
        let conn = db.lock();
        conn.execute(
            "INSERT INTO automations (id, name, project_id, prompt, schedule_json, enabled, overlap, catch_up, target_bot_id, created_at, updated_at) \
             VALUES ('a1', 'ping 1', 'p1', 'check in', '{}', 1, 'skip', 'skip', 'b1', '2026-01-01T00:00:00.000Z', '2026-01-01T00:00:00.000Z')",
            params![],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO automations (id, name, project_id, prompt, schedule_json, enabled, overlap, catch_up, target_bot_id, created_at, updated_at) \
             VALUES ('a2', 'ping 2', 'p1', 'check in', '{}', 1, 'skip', 'skip', 'other', '2026-01-01T00:00:00.000Z', '2026-01-01T00:00:00.000Z')",
            params![],
        )
        .unwrap();
    }

    assert_eq!(db.count_managed_sessions_for_bot(&bot_session).unwrap(), 2);
    assert_eq!(db.count_schedules_for_bot("b1").unwrap(), 1);
    assert_eq!(db.delete_schedules_for_bot("b1").unwrap(), 1);
    assert_eq!(db.count_schedules_for_bot("b1").unwrap(), 0);
}

#[test]
fn old_bots_migrate_as_project_bots_and_keep_everything() {
    let db = open_test_db();
    seed_project(&db, "p1");
    let session = seed_session(&db, "p1", None);
    let bot = sample_bot("b1", "p1", session, 1);
    db.insert_bot(&bot).unwrap();
    {
        let conn = db.lock();
        for (table, column) in [
            ("bots", "kind"),
            ("bots", "permissions"),
            ("bots", "folder_created"),
            ("projects", "kind"),
            ("sessions", "restricted_by_bot_id"),
        ] {
            conn.execute(&format!("ALTER TABLE {table} DROP COLUMN {column}"), []).unwrap();
        }
        migrate_bots(&conn).unwrap();
        migrate_bots(&conn).unwrap();
    }
    assert_eq!(db.get_bot("b1").unwrap(), Some(bot));
    assert_eq!(db.list_projects().unwrap().len(), 1);
}
