//! Unit tests for SQLite combine job persistence and pruning.

use mahcode_core::SessionId;
use uuid::Uuid;

use super::*;

fn temp_db() -> (Database, std::path::PathBuf) {
    let dir = std::env::current_dir()
        .expect("cwd")
        .join(".tmp")
        .join("combine-db-tests");
    std::fs::create_dir_all(&dir).expect("create tmp dir");
    let path = dir.join(format!("{}.db", Uuid::new_v4()));
    let db = Database::open(&path).expect("open db");
    (db, path)
}

fn cleanup(path: &std::path::Path) {
    let _ = std::fs::remove_file(path);
    let _ = std::fs::remove_file(path.with_extension("db-wal"));
    let _ = std::fs::remove_file(path.with_extension("db-shm"));
}

#[test]
fn combine_job_crud_checkpoint_and_prune() {
    let (db, path) = temp_db();
    let job_id = Uuid::new_v4().to_string();
    let s1 = SessionId::new();
    let s2 = SessionId::new();

    let created = db
        .create_combine_job(
            &NewCombineJob {
                id: job_id.clone(),
                project_id: "proj-1".into(),
                workspace_id: Some("ws-1".into()),
                title: Some("Combined work".into()),
                model: Some("anthropic/claude-haiku".into()),
                delete_sources: true,
                save_memory: false,
            },
            &[
                NewCombineJobItem {
                    session_id: s1,
                    position: 0,
                    session_title: "First".into(),
                    session_created_at: "2026-01-01T00:00:00Z".into(),
                },
                NewCombineJobItem {
                    session_id: s2,
                    position: 1,
                    session_title: "Second".into(),
                    session_created_at: "2026-01-02T00:00:00Z".into(),
                },
            ],
        )
        .expect("create job");

    assert_eq!(created.job.status, CombineJobStatus::Summarizing);
    assert_eq!(created.items.len(), 2);
    assert_eq!(created.completed_count(), 0);
    assert_eq!(created.total_count(), 2);

    let active = db.list_active_combine_jobs().expect("list active");
    assert_eq!(active.len(), 1);
    assert_eq!(active[0].job.id, job_id);

    db.update_combine_item_checkpoint(
        &job_id,
        &s1,
        CombineItemStatus::Done,
        Some("Summary 1"),
        1,
        None,
    )
    .expect("checkpoint item 1");
    db.update_combine_item_checkpoint(
        &job_id,
        &s2,
        CombineItemStatus::Failed,
        None,
        3,
        Some("timeout"),
    )
    .expect("checkpoint item 2");
    db.update_combine_job_status(&job_id, CombineJobStatus::Paused, Some("item failed"))
        .expect("pause job");

    let reloaded = db
        .get_combine_job(&job_id)
        .expect("get job")
        .expect("job exists");
    assert_eq!(reloaded.job.status, CombineJobStatus::Paused);
    assert_eq!(reloaded.completed_count(), 1);
    assert_eq!(reloaded.items[0].summary_text.as_deref(), Some("Summary 1"));
    assert_eq!(reloaded.items[1].status, CombineItemStatus::Failed);
    assert_eq!(reloaded.items[1].error.as_deref(), Some("timeout"));

    db.set_combine_job_synthesized_text(&job_id, "Collective briefing")
        .expect("set synth");
    let target_id = SessionId::new();
    db.set_combine_job_target_session(&job_id, &target_id)
        .expect("set target");

    let after_commit = db
        .get_combine_job(&job_id)
        .expect("get")
        .expect("exists");
    assert_eq!(after_commit.job.synthesized_text.as_deref(), Some("Collective briefing"));
    assert_eq!(after_commit.job.target_session_id, Some(target_id));

    db.complete_and_prune_combine_job(&job_id)
        .expect("complete and prune");
    let done = db
        .get_combine_job(&job_id)
        .expect("get done")
        .expect("done exists");
    assert_eq!(done.job.status, CombineJobStatus::Done);
    assert!(done.job.synthesized_text.is_none());
    assert!(done.items.is_empty());
    assert_eq!(done.job.target_session_id, Some(target_id));
    assert!(db.list_active_combine_jobs().expect("active").is_empty());

    cleanup(&path);
}

#[test]
fn delete_combine_job_cascades_items() {
    let (db, path) = temp_db();
    let job_id = Uuid::new_v4().to_string();
    db.create_combine_job(
        &NewCombineJob {
            id: job_id.clone(),
            project_id: "proj-1".into(),
            workspace_id: None,
            title: None,
            model: None,
            delete_sources: false,
            save_memory: true,
        },
        &[NewCombineJobItem {
            session_id: SessionId::new(),
            position: 0,
            session_title: "Only".into(),
            session_created_at: "2026-01-01T00:00:00Z".into(),
        }],
    )
    .expect("create");

    assert!(db.delete_combine_job(&job_id).expect("delete"));
    assert!(!db.delete_combine_job(&job_id).expect("delete again"));
    assert!(db.get_combine_job(&job_id).expect("get").is_none());

    cleanup(&path);
}
