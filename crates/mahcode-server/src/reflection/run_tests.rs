use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use tokio::sync::{Mutex as AsyncMutex, Notify};

use async_trait::async_trait;
use chrono::{Duration, Utc};
use futures_util::stream::iter;
use mahcode_core::{Message, Session, TokenUsage};
use mahcode_provider::{BoxStreamChunk, CompletionRequest, LlmProvider, ProviderError, StreamChunk};
use tempfile::TempDir;

use crate::db::Database;
use crate::db_memories::{MemoryFilter, ReflectionRunStatus, ReflectionTrigger};
use crate::memory_settings::ReflectionSettings;
use crate::reflection::run_reflection;
use crate::{AppState, ProjectRecord, TranscriptManager};

enum ScriptedTurn {
    Chunks(Vec<StreamChunk>),
    Error(String),
    Gate {
        entered: Arc<Notify>,
        release: Arc<Notify>,
        chunks: Vec<StreamChunk>,
    },
}

static TEST_SERIAL: AsyncMutex<()> = AsyncMutex::const_new(());

#[derive(Clone)]
struct ScriptedReflectionProvider {
    turns: Arc<Mutex<VecDeque<ScriptedTurn>>>,
    requests: Arc<Mutex<Vec<CompletionRequest>>>,
}

impl ScriptedReflectionProvider {
    fn new(turns: Vec<ScriptedTurn>) -> Self {
        Self {
            turns: Arc::new(Mutex::new(VecDeque::from(turns))),
            requests: Arc::new(Mutex::new(Vec::new())),
        }
    }
}

#[async_trait]
impl LlmProvider for ScriptedReflectionProvider {
    fn provider_name(&self) -> &'static str {
        "scripted-reflection"
    }

    async fn stream(&self, req: &CompletionRequest) -> Result<BoxStreamChunk, ProviderError> {
        self.requests.lock().expect("requests lock").push(req.clone());
        let turn = self
            .turns
            .lock()
            .expect("turns lock")
            .pop_front()
            .expect("unexpected extra LLM call");
        match turn {
            ScriptedTurn::Chunks(chunks) => {
                Ok(Box::pin(iter(chunks.into_iter().map(Ok))) as BoxStreamChunk)
            }
            ScriptedTurn::Error(msg) => Err(ProviderError::Other(msg)),
            ScriptedTurn::Gate {
                entered,
                release,
                chunks,
            } => {
                entered.notify_one();
                release.notified().await;
                Ok(Box::pin(iter(chunks.into_iter().map(Ok))) as BoxStreamChunk)
            }
        }
    }
}

fn make_state(db: Database, dir: &TempDir, provider: Arc<dyn LlmProvider>) -> AppState {
    AppState {
        db: Arc::new(db),
        transcript_mgr: Arc::new(TranscriptManager::new(dir.path().join("transcripts"))),
        active_cancellations: Arc::default(),
        child_controls: Default::default(),
        todo_tools: Arc::default(),
        active_steers: Arc::default(),
        active_migrations: Default::default(),
        permission_service: Arc::new(crate::PermissionCoordinator::new()),
        provider: Some(provider),
        wirellm_url: None,
        wirellm_key: None,
        models: Default::default(),
        discovered_models: Arc::default(),
        default_model: Some("test/test-model".into()),
        max_provider_retries: 0,
        event_bus: Default::default(),
        relay: Default::default(),
        web_provider: Arc::new(crate::web_provider::WebProvider::unavailable_for_tests()),
        antigravity_quota: crate::antigravity_quota::AntigravityQuotaCache::new(),
        opencode_quota: crate::opencode_quota::OpenCodeQuotaCache::new(),
        processes: crate::process_registry::ProcessRegistry::in_memory_for_tests(),
        terminals: Arc::new(crate::terminals::TerminalRegistry::in_memory_for_tests()),
    }
}

fn seed_idle_session(db: &Database, project_id: &str, text: &str, age_mins: i64) -> Session {
    let sess = Session::new("coder", project_id, None);
    db.insert_session(&sess).unwrap();
    let mut msg = Message::user(sess.id, text);
    msg.created_at = Utc::now() - Duration::minutes(age_mins);
    db.insert_message(&msg).unwrap();
    sess
}

fn json_turn(json: &str, in_tok: u64, out_tok: u64) -> ScriptedTurn {
    ScriptedTurn::Chunks(vec![
        StreamChunk::Content(json.to_string()),
        StreamChunk::Usage(TokenUsage {
            input_tokens: in_tok,
            output_tokens: out_tok,
            ..Default::default()
        }),
        StreamChunk::Done(None),
    ])
}

#[tokio::test]
async fn run_reflection_requires_configured_model() {
    let dir = TempDir::new().unwrap();
    let db = Database::open_in_memory().unwrap();
    let state = make_state(db, &dir, Arc::new(ScriptedReflectionProvider::new(vec![])));
    let err = run_reflection(&state, ReflectionTrigger::Manual)
        .await
        .unwrap_err();
    assert!(err.to_string().contains("model"));
}

#[tokio::test]
async fn run_reflection_skips_trivial_and_isolates_session_failure() {
    let _serial = TEST_SERIAL.lock().await;
    let dir = TempDir::new().unwrap();
    let db = Database::open_in_memory().unwrap();
    db.insert_project(&ProjectRecord {
        id: "p1".into(),
        path: "/tmp/refl-proj".into(),
        name: "refl-proj".into(),
        created_at: Utc::now(),
    })
    .unwrap();
    ReflectionSettings {
        enabled: true,
        model: Some("test/refl-model".into()),
        min_idle_minutes: 30,
        ..Default::default()
    }
    .save(&db)
    .unwrap();

    // 1. Trivial session (<200 chars) -> skipped LLM, still marked reflected
    let _s_trivial = seed_idle_session(&db, "p1", "hi", 120);
    // 2. Failing session (90 mins ago -> newest, processed before 100 mins ago)
    let s_fail = seed_idle_session(&db, "p1", &"long failing session ".repeat(15), 90);
    // 3. Good session (100 mins ago -> processed after s_fail)
    let _s_good = seed_idle_session(&db, "p1", &"always run cargo clippy before push ".repeat(10), 100);

    let provider = ScriptedReflectionProvider::new(vec![
        // s_fail extract fails
        ScriptedTurn::Error("upstream 500".into()),
        // s_good extract succeeds
        json_turn(
            r#"{"candidates":[{"scope":"global","kind":"workflow","content":"Always run cargo clippy before push.","confidence":0.9,"evidence":"user stated"}]}"#,
            120,
            40,
        ),
        // global merge succeeds
        json_turn(
            r#"{"ops":[{"op":"add","candidate":0,"content":"Always run cargo clippy before push."}]}"#,
            80,
            20,
        ),
    ]);
    let state = make_state(db, &dir, Arc::new(provider));
    let run = run_reflection(&state, ReflectionTrigger::Manual)
        .await
        .unwrap();

    assert_eq!(run.status, ReflectionRunStatus::Succeeded);
    assert_eq!(run.sessions_seen, 2); // trivial + good
    assert_eq!(run.added, 1);
    assert_eq!(run.input_tokens, Some(200));
    assert_eq!(run.output_tokens, Some(60));
    assert!(run.error.as_deref().unwrap().contains("upstream 500"));

    let memories = state
        .db
        .list_memories(&MemoryFilter {
            limit: 10,
            ..Default::default()
        })
        .unwrap();
    assert_eq!(memories.len(), 1);

    // Only s_fail remains pending reflection
    let remaining = state
        .db
        .sessions_pending_reflection(Utc::now() - Duration::minutes(30), 10)
        .unwrap();
    assert_eq!(remaining.len(), 1);
    assert_eq!(remaining[0].session_id, s_fail.id);
}

#[tokio::test]
async fn run_reflection_guards_against_concurrent_runs() {
    let _serial = TEST_SERIAL.lock().await;
    let dir = TempDir::new().unwrap();
    let db = Database::open_in_memory().unwrap();
    db.insert_project(&ProjectRecord {
        id: "p1".into(),
        path: "/tmp/refl-conc".into(),
        name: "refl-conc".into(),
        created_at: Utc::now(),
    })
    .unwrap();
    ReflectionSettings {
        enabled: true,
        model: Some("test/refl-model".into()),
        min_idle_minutes: 30,
        ..Default::default()
    }
    .save(&db)
    .unwrap();
    seed_idle_session(&db, "p1", &"long session content ".repeat(15), 90);

    let entered = Arc::new(Notify::new());
    let release = Arc::new(Notify::new());
    let provider = ScriptedReflectionProvider::new(vec![ScriptedTurn::Gate {
        entered: Arc::clone(&entered),
        release: Arc::clone(&release),
        chunks: vec![
            StreamChunk::Content(r#"{"candidates":[]}"#.into()),
            StreamChunk::Done(None),
        ],
    }]);
    let state = Arc::new(make_state(db, &dir, Arc::new(provider)));

    let s1 = Arc::clone(&state);
    let h1 = tokio::spawn(async move { run_reflection(&s1, ReflectionTrigger::Schedule).await });
    entered.notified().await;

    let err = run_reflection(&state, ReflectionTrigger::Manual)
        .await
        .unwrap_err();
    assert!(err.to_string().contains("already in progress"));

    release.notify_one();
    let res1 = h1.await.unwrap().unwrap();
    assert_eq!(res1.status, ReflectionRunStatus::Succeeded);
}

#[tokio::test]
async fn merge_scope_group_chunks_at_40_and_reloads_existing_between_batches() {
    use crate::db_memories::{MemoryKind, MemoryScope};
    use crate::reflection::extract::MemoryCandidate;
    use crate::reflection::merge::{SessionCandidate, merge_scope_group};

    let dir = TempDir::new().unwrap();
    let db = Database::open_in_memory().unwrap();
    let provider = ScriptedReflectionProvider::new(vec![
        json_turn(
            r#"{"ops":[{"op":"add","candidate":0,"content":"batch1-memory"}]}"#,
            10,
            5,
        ),
        json_turn(r#"{"ops":[{"op":"drop","candidate":0}]}"#, 12, 6),
    ]);
    let reqs = Arc::clone(&provider.requests);
    let state = make_state(db, &dir, Arc::new(provider));

    let sid = mahcode_core::SessionId::new();
    let cands: Vec<SessionCandidate> = (0..45)
        .map(|i| SessionCandidate {
            session_id: sid,
            candidate: MemoryCandidate {
                scope: MemoryScope::Global,
                kind: MemoryKind::Other,
                content: format!("cand-{i}"),
                confidence: 0.7,
                evidence: "ev".into(),
            },
        })
        .collect();

    let stats = merge_scope_group(&state, "test/m", MemoryScope::Global, None, &cands, false)
        .await
        .unwrap();
    assert_eq!(stats.added, 1);
    assert_eq!(stats.input_tokens, Some(22));
    assert_eq!(stats.output_tokens, Some(11));

    let captured = reqs.lock().unwrap();
    assert_eq!(captured.len(), 2);
    assert!(captured[1].messages[1].content.contains("batch1-memory"));
}

#[tokio::test]
async fn run_reflection_never_sends_a_private_chat() {
    let _serial = TEST_SERIAL.lock().await;
    let dir = TempDir::new().unwrap();
    let db = Database::open_in_memory().unwrap();
    db.insert_project(&ProjectRecord {
        id: "p1".into(),
        path: "/tmp/refl-private".into(),
        name: "refl-private".into(),
        created_at: Utc::now(),
    })
    .unwrap();
    ReflectionSettings {
        enabled: true,
        model: Some("test/refl-model".into()),
        min_idle_minutes: 30,
        ..Default::default()
    }
    .save(&db)
    .unwrap();
    let secret = seed_idle_session(&db, "p1", &"private bot text ".repeat(20), 90);
    db.keep_private(&secret.id).unwrap();

    // No scripted turns: any provider call would fail the run.
    let provider = ScriptedReflectionProvider::new(Vec::new());
    let state = make_state(db, &dir, Arc::new(provider));
    let run = run_reflection(&state, ReflectionTrigger::Manual)
        .await
        .unwrap();
    assert_eq!(run.status, ReflectionRunStatus::Succeeded);
    assert_eq!(run.sessions_seen, 0);
    let remaining = state
        .db
        .sessions_pending_reflection(Utc::now() - Duration::minutes(30), 10)
        .unwrap();
    assert!(remaining.is_empty());
}

#[tokio::test]
async fn memories_of_private_chats_are_not_in_a_general_merge_prompt() {
    use crate::db_memories::{
        MemoryKind, MemoryScope, MemorySource, MemoryStatus, NewMemory,
    };
    use crate::reflection::extract::MemoryCandidate;
    use crate::reflection::merge::{SessionCandidate, merge_scope_group};

    let dir = TempDir::new().unwrap();
    let db = Database::open_in_memory().unwrap();
    let private = mahcode_core::SessionId::new();
    db.note_memory_origin("unused", &private).unwrap();
    let provider = ScriptedReflectionProvider::new(vec![
        json_turn(r#"{"ops":[]}"#, 1, 1),
        json_turn(r#"{"ops":[]}"#, 1, 1),
    ]);
    let reqs = Arc::clone(&provider.requests);
    let state = make_state(db, &dir, Arc::new(provider));
    state
        .db
        .insert_project(&ProjectRecord {
            id: "p1".into(),
            path: "/tmp/refl-merge".into(),
            name: "refl-merge".into(),
            created_at: Utc::now(),
        })
        .unwrap();
    let secret = seed_idle_session(&state.db, "p1", "hello", 90);
    state.db.keep_private(&secret.id).unwrap();
    for (content, origin) in [("open-fact", None), ("private-fact", Some(secret.id))] {
        let memory = state
            .db
            .insert_memory(NewMemory {
                scope: MemoryScope::Global,
                project_id: None,
                kind: MemoryKind::Other,
                content: content.into(),
                evidence_json: "[]".into(),
                confidence: 0.8,
                status: MemoryStatus::Active,
                source: MemorySource::Agent,
            })
            .unwrap();
        if let Some(origin) = origin {
            state.db.note_memory_origin(&memory.id, &origin).unwrap();
        }
    }
    let cands = [SessionCandidate {
        session_id: mahcode_core::SessionId::new(),
        candidate: MemoryCandidate {
            scope: MemoryScope::Global,
            kind: MemoryKind::Other,
            content: "new".into(),
            confidence: 0.7,
            evidence: "ev".into(),
        },
    }];

    for allow_private in [false, true] {
        merge_scope_group(&state, "test/m", MemoryScope::Global, None, &cands, allow_private)
            .await
            .unwrap();
    }
    let captured = reqs.lock().unwrap();
    let general = &captured[0].messages[1].content;
    assert!(general.contains("open-fact"));
    assert!(!general.contains("private-fact"), "{general}");
    assert!(captured[1].messages[1].content.contains("private-fact"));
}
