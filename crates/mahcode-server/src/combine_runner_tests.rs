//! Deterministic unit tests for the resumable combine runner pipeline.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

use async_trait::async_trait;
use chrono::Utc;
use mahcode_core::{Message, Session, SessionId, SessionStatus};
use tokio::sync::Mutex;
use uuid::Uuid;

use super::*;
use crate::combine_state::{CancelToken, active_combine};
use crate::db_combine::{NewCombineJob, NewCombineJobItem};
use crate::{Database, ProjectRecord, TranscriptManager};

struct TestFixture {
    state: AppState,
    db_path: std::path::PathBuf,
    transcripts_dir: std::path::PathBuf,
    project: ProjectRecord,
}

impl TestFixture {
    fn new() -> Self {
        let base = std::env::current_dir()
            .expect("cwd")
            .join(".tmp")
            .join("combine-runner-tests")
            .join(Uuid::new_v4().to_string());
        std::fs::create_dir_all(&base).expect("create dir");
        let db_path = base.join("test.db");
        let transcripts_dir = base.join("transcripts");
        let db = Arc::new(Database::open(&db_path).expect("open db"));
        let project = ProjectRecord {
            id: format!("proj-{}", Uuid::new_v4()),
            path: base.to_string_lossy().to_string(),
            name: "combine-test".into(),
            created_at: Utc::now(),
        };
        db.insert_project(&project).expect("insert project");
        let event_bus = mahcode_core::EventBus::default();
        let processes = crate::process_registry::ProcessRegistry::new(
            Arc::clone(&db),
            event_bus.clone(),
            base.join("processes"),
        );
        let terminals = Arc::new(crate::terminals::TerminalRegistry::with_db(
            None,
            Arc::clone(&db),
        ));
        let state = AppState {
            db,
            transcript_mgr: Arc::new(TranscriptManager::new(&transcripts_dir)),
            active_cancellations: Arc::default(),
            child_controls: Default::default(),
            todo_tools: Arc::default(),
            active_steers: Arc::default(),
            active_migrations: Arc::default(),
            permission_service: Arc::new(crate::PermissionCoordinator::new()),
            provider: None,
            models: Default::default(),
            discovered_models: Arc::default(),
            default_model: Some("test/utility-model".into()),
            max_provider_retries: 1,
            wirellm_url: None,
            wirellm_key: None,
            event_bus,
            relay: Default::default(),
            web_provider: Arc::new(crate::web_provider::WebProvider::disabled("test")),
            antigravity_quota: crate::antigravity_quota::AntigravityQuotaCache::new(),
            opencode_quota: crate::opencode_quota::OpenCodeQuotaCache::new(),
            processes,
            terminals,
        };
        Self {
            state,
            db_path,
            transcripts_dir,
            project,
        }
    }

    fn create_session(&self, title: &str, body: &str) -> SessionId {
        let mut s = Session::new("coder", &self.project.id, None);
        s.status = SessionStatus::Idle;
        s.title = Some(title.to_string());
        self.state.db.insert_session(&s).expect("insert session");
        self.state
            .db
            .insert_message(&Message::user(s.id, body))
            .expect("insert msg");
        self.state
            .db
            .insert_message(&Message::assistant(s.id, format!("Done: {body}")))
            .expect("insert reply");
        s.id
    }
}

impl Drop for TestFixture {
    fn drop(&mut self) {
        if let Some(parent) = self.db_path.parent() {
            let _ = std::fs::remove_dir_all(parent);
        }
        let _ = &self.transcripts_dir;
    }
}

struct FakeSummarizer {
    fail_session: Option<SessionId>,
    should_fail: AtomicBool,
    fail_memory: bool,
    /// Report the failure as a model call that already used up its retries.
    retries_used_up: bool,
    summarize_calls: Mutex<Vec<SessionId>>,
    synth_calls: AtomicUsize,
    memory_calls: AtomicUsize,
}

impl FakeSummarizer {
    fn new() -> Self {
        Self {
            fail_session: None,
            should_fail: AtomicBool::new(false),
            fail_memory: false,
            retries_used_up: false,
            summarize_calls: Mutex::new(Vec::new()),
            synth_calls: AtomicUsize::new(0),
            memory_calls: AtomicUsize::new(0),
        }
    }
}

#[async_trait]
impl CombineSummarizer for FakeSummarizer {
    async fn summarize_session(
        &self,
        _state: &AppState,
        session_id: SessionId,
        _model: &str,
        title: &str,
        _created_at: &str,
        _transcript: &str,
    ) -> Result<String, ServerError> {
        self.summarize_calls.lock().await.push(session_id);
        if self.fail_session == Some(session_id) && self.should_fail.load(Ordering::SeqCst) {
            return Err(if self.retries_used_up {
                ServerError::UtilityModel("provider down".into())
            } else {
                ServerError::BadRequest("transient failure".into())
            });
        }
        Ok(format!("Summary of {title}"))
    }

    async fn synthesize_collective(
        &self,
        _state: &AppState,
        _reference_session_id: SessionId,
        _model: &str,
        ordered_summaries: &[(String, String, String)],
        _feedback: Option<&str>,
    ) -> Result<String, ServerError> {
        self.synth_calls.fetch_add(1, Ordering::SeqCst);
        let parts: Vec<String> = ordered_summaries
            .iter()
            .map(|(t, _, s)| format!("- {t}: {s}"))
            .collect();
        Ok(format!("Collective Knowledge:\n{}", parts.join("\n")))
    }

    async fn extract_and_save_memory(
        &self,
        _state: &AppState,
        _project_id: &str,
        _model: &str,
        _reference_session_id: SessionId,
        _synthesized_text: &str,
    ) -> Result<(), ServerError> {
        self.memory_calls.fetch_add(1, Ordering::SeqCst);
        if self.fail_memory {
            return Err(ServerError::BadRequest("memory unavailable".into()));
        }
        Ok(())
    }
}

#[tokio::test]
async fn full_pipeline_deletes_sources_and_prunes_job() {
    let fx = TestFixture::new();
    let s1 = fx.create_session("Alpha", "Built auth");
    let s2 = fx.create_session("Beta", "Built billing");
    let job_id = Uuid::new_v4().to_string();

    fx.state
        .db
        .create_combine_job(
            &NewCombineJob {
                id: job_id.clone(),
                project_id: fx.project.id.clone(),
                workspace_id: None,
                title: Some("Alpha + Beta".into()),
                model: Some("test/utility-model".into()),
                delete_sources: true,
                save_memory: true,
            },
            &[
                NewCombineJobItem {
                    session_id: s1,
                    position: 0,
                    session_title: "Alpha".into(),
                    session_created_at: "2026-01-01T00:00:00Z".into(),
                },
                NewCombineJobItem {
                    session_id: s2,
                    position: 1,
                    session_title: "Beta".into(),
                    session_created_at: "2026-01-02T00:00:00Z".into(),
                },
            ],
        )
        .expect("create job");

    let mut fake = FakeSummarizer::new();
    fake.fail_memory = true; // Must not block commit!
    let fake = Arc::new(fake);

    let done = run_combine_job_with_backoff(
        fx.state.clone(),
        job_id.clone(),
        fake.clone(),
        CancelToken::new(),
        Duration::ZERO,
    )
    .await
    .expect("run ok")
    .expect("job present");

    assert_eq!(done.job.status, CombineJobStatus::Done);
    assert!(done.items.is_empty());
    assert!(done.job.synthesized_text.is_none());
    let target_id = done.job.target_session_id.expect("target session created");
    assert_eq!(fake.memory_calls.load(Ordering::SeqCst), 1);

    // Sources deleted and unlocked.
    assert!(fx.state.db.get_session(&s1).unwrap().is_none());
    assert!(fx.state.db.get_session(&s2).unwrap().is_none());
    assert!(active_combine(&s1).is_none());
    assert!(active_combine(&s2).is_none());

    // Target session exists with seeded briefing.
    let target = fx.state.db.get_session(&target_id).unwrap().unwrap();
    assert_eq!(target.title.as_deref(), Some("Alpha + Beta"));
    let msgs = fx.state.db.list_messages(&target_id).unwrap();
    assert_eq!(msgs.len(), 2);
    assert!(msgs[1].content.contains("Collective Knowledge"));
}

#[tokio::test]
async fn resume_skips_completed_items_and_archives_when_requested() {
    let fx = TestFixture::new();
    let s1 = fx.create_session("One", "First task");
    let s2 = fx.create_session("Two", "Second task");
    let job_id = Uuid::new_v4().to_string();

    fx.state
        .db
        .create_combine_job(
            &NewCombineJob {
                id: job_id.clone(),
                project_id: fx.project.id.clone(),
                workspace_id: None,
                title: None,
                model: Some("test/utility-model".into()),
                delete_sources: false,
                save_memory: false,
            },
            &[
                NewCombineJobItem {
                    session_id: s1,
                    position: 0,
                    session_title: "One".into(),
                    session_created_at: "2026-01-01T00:00:00Z".into(),
                },
                NewCombineJobItem {
                    session_id: s2,
                    position: 1,
                    session_title: "Two".into(),
                    session_created_at: "2026-01-02T00:00:00Z".into(),
                },
            ],
        )
        .expect("create job");

    let mut fake = FakeSummarizer::new();
    fake.fail_session = Some(s2);
    fake.should_fail = AtomicBool::new(true);
    let fake = Arc::new(fake);

    // First run pauses with s1 checkpointed as Done and s2 Failed.
    let paused = run_combine_job_with_backoff(
        fx.state.clone(),
        job_id.clone(),
        fake.clone(),
        CancelToken::new(),
        Duration::ZERO,
    )
    .await
    .expect("first run")
    .expect("job");
    assert_eq!(paused.job.status, CombineJobStatus::Paused);
    assert_eq!(paused.completed_count(), 1);
    assert!(active_combine(&s1).is_some());
    assert!(active_combine(&s2).is_some());

    // Clear history of calls, allow s2 to succeed, and resume.
    fake.summarize_calls.lock().await.clear();
    fake.should_fail.store(false, Ordering::SeqCst);

    let done = run_combine_job_with_backoff(
        fx.state.clone(),
        job_id,
        fake.clone(),
        CancelToken::new(),
        Duration::ZERO,
    )
    .await
    .expect("resume run")
    .expect("job");

    assert_eq!(done.job.status, CombineJobStatus::Done);
    let calls = fake.summarize_calls.lock().await;
    assert_eq!(*calls, vec![s2], "completed item s1 must be skipped on resume");

    // Archive mode keeps sources with archived_at set.
    let rec1 = fx.state.db.get_session(&s1).unwrap().unwrap();
    let rec2 = fx.state.db.get_session(&s2).unwrap().unwrap();
    assert!(rec1.archived_at.is_some());
    assert!(rec2.archived_at.is_some());
    assert!(active_combine(&s1).is_none());
    assert!(active_combine(&s2).is_none());
}

#[tokio::test]
async fn a_model_failure_that_used_up_its_retries_is_not_restarted() {
    let fx = TestFixture::new();
    let s1 = fx.create_session("Alpha", "Built auth");
    let s2 = fx.create_session("Beta", "Built billing");
    let job_id = Uuid::new_v4().to_string();
    let item = |position, session_id, title: &str| crate::db_combine::NewCombineJobItem {
        position,
        session_id,
        session_title: title.into(),
        session_created_at: Utc::now().to_rfc3339(),
    };
    fx.state
        .db
        .create_combine_job(
            &NewCombineJob {
                id: job_id.clone(),
                project_id: fx.project.id.clone(),
                workspace_id: None,
                title: None,
                model: Some("test/utility-model".into()),
                delete_sources: false,
                save_memory: false,
            },
            &[item(0, s1, "Alpha"), item(1, s2, "Beta")],
        )
        .expect("create job");
    let mut fake = FakeSummarizer::new();
    fake.fail_session = Some(s1);
    fake.should_fail = AtomicBool::new(true);
    fake.retries_used_up = true;
    let fake = Arc::new(fake);

    let paused = run_combine_job(
        fx.state.clone(),
        job_id,
        fake.clone(),
        CancelToken::new(),
    )
    .await
    .expect("job runs")
    .expect("job exists");

    assert_eq!(paused.job.status, CombineJobStatus::Paused);
    let calls = fake.summarize_calls.lock().await;
    assert_eq!(calls.iter().filter(|id| **id == s1).count(), 1);
}
