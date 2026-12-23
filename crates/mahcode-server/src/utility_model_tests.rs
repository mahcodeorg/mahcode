//! Every server-side utility action survives temporary provider failures, can
//! be stopped while waiting, and never runs on a CLI engine model.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use mahcode_core::{Message, Session, SessionId, SessionStatus, SystemEvent};
use mahcode_provider::{BoxStreamChunk, CompletionRequest, LlmProvider, ProviderError, StreamChunk};

use super::{require_api_model, stop_session_calls, utility_call};
use crate::combine_summarizer::{CombineSummarizer, LlmCombineSummarizer};
use crate::db::ProjectRecord;
use crate::routes::{AppState, ConfiguredModel};
use crate::{Database, TranscriptManager};

const MODEL: &str = "wirellm/main";

/// Fails to open once, breaks midway once, then answers. `down` never answers.
struct Flaky {
    calls: AtomicUsize,
    down: bool,
}

#[async_trait]
impl LlmProvider for Flaky {
    fn provider_name(&self) -> &'static str {
        "flaky"
    }

    async fn stream(&self, _: &CompletionRequest) -> Result<BoxStreamChunk, ProviderError> {
        let call = self.calls.fetch_add(1, Ordering::SeqCst);
        if self.down || call == 0 {
            return Err(ProviderError::ApiError {
                status: 503,
                message: "overloaded".into(),
            });
        }
        let chunks = if call == 1 {
            vec![
                Ok(StreamChunk::Content("half".into())),
                Err(ProviderError::Stream("reset".into())),
            ]
        } else {
            vec![
                Ok(StreamChunk::Content("Fixed Login Flow".into())),
                Ok(StreamChunk::Done(None)),
            ]
        };
        Ok(Box::pin(futures_util::stream::iter(chunks)))
    }
}

struct Fixture {
    state: AppState,
    provider: Arc<Flaky>,
    project: ProjectRecord,
    _dir: tempfile::TempDir,
}

impl Fixture {
    fn calls(&self) -> usize {
        self.provider.calls.load(Ordering::SeqCst)
    }

    fn session(&self, turns: usize) -> SessionId {
        let mut session = Session::new("coder", &self.project.id, None);
        session.status = SessionStatus::Idle;
        session.title = Some("New session".into());
        self.state.db.insert_session(&session).unwrap();
        for turn in 0..turns {
            for message in [
                Message::user(session.id, format!("request {turn}")),
                Message::assistant(session.id, format!("reply {turn}")),
            ] {
                self.state.db.insert_message(&message).unwrap();
            }
        }
        session.id
    }
}

fn fixture(down: bool) -> Fixture {
    let dir = tempfile::tempdir().unwrap();
    let db = Arc::new(Database::open(dir.path().join("mahcode.db")).unwrap());
    let project = ProjectRecord {
        id: "proj-utility".into(),
        path: dir.path().to_string_lossy().into_owned(),
        name: "utility".into(),
        created_at: chrono::Utc::now(),
    };
    db.insert_project(&project).unwrap();
    let provider = Arc::new(Flaky {
        calls: AtomicUsize::new(0),
        down,
    });
    let state = AppState {
        db,
        transcript_mgr: Arc::new(TranscriptManager::new(dir.path().join("transcripts"))),
        active_cancellations: Arc::default(),
        child_controls: Default::default(),
        todo_tools: Arc::default(),
        active_steers: Arc::default(),
        active_migrations: Default::default(),
        permission_service: Arc::new(crate::PermissionCoordinator::new()),
        provider: Some(provider.clone()),
        wirellm_url: None,
        wirellm_key: None,
        models: BTreeMap::from([(
            MODEL.to_string(),
            ConfiguredModel {
                name: Some("Main".into()),
                context_window_tokens: None,
                vision: None,
            },
        )]),
        discovered_models: Arc::default(),
        default_model: Some(MODEL.into()),
        max_provider_retries: 10,
        event_bus: Default::default(),
        relay: Default::default(),
        web_provider: Arc::new(crate::web_provider::WebProvider::unavailable_for_tests()),
        antigravity_quota: crate::antigravity_quota::AntigravityQuotaCache::new(),
        opencode_quota: crate::opencode_quota::OpenCodeQuotaCache::new(),
        processes: crate::process_registry::ProcessRegistry::in_memory_for_tests(),
        terminals: Arc::new(crate::terminals::TerminalRegistry::in_memory_for_tests()),
    };
    Fixture {
        state,
        provider,
        project,
        _dir: dir,
    }
}

#[tokio::test(start_paused = true)]
async fn handoff_recovers_and_tells_the_card_to_discard() {
    let fx = fixture(false);
    let session = fx.session(2);
    let mut events = fx.state.event_bus.subscribe();

    let done = crate::dispatch_handoff::handoff_session(
        &fx.state,
        session,
        Some(MODEL.into()),
        false,
        false,
    )
    .await
    .unwrap();
    assert_eq!(done.summary, "Fixed Login Flow");

    let mut retries = Vec::new();
    while let Ok(event) = events.try_recv() {
        match event {
            SystemEvent::UtilityRetry {
                attempt,
                discard_preview,
                ..
            } => retries.push((attempt, discard_preview)),
            SystemEvent::ProviderRetry { .. } => panic!("a utility retry is not a turn retry"),
            _ => {}
        }
    }
    assert_eq!(retries, [(1, false), (2, true)]);
}

#[tokio::test(start_paused = true)]
async fn bot_compaction_recovers() {
    let fx = fixture(false);
    let session = fx.session(30);
    let outcome = crate::bot_compactor::compact_session(&fx.state, session, None)
        .await
        .unwrap();
    assert!(!outcome.noop);
    assert_eq!(outcome.summary.as_deref(), Some("Fixed Login Flow"));
    assert_eq!(fx.calls(), 3);
}

#[tokio::test(start_paused = true)]
async fn a_stop_ends_compaction_and_leaves_no_mark() {
    let fx = fixture(true);
    let session = fx.session(30);
    let state = fx.state.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_secs(4)).await;
        crate::session_stop::stop_session(&state, session)
            .await
            .unwrap();
    });
    let started = tokio::time::Instant::now();
    let error = crate::bot_compactor::compact_session(&fx.state, session, None)
        .await
        .unwrap_err();
    assert!(error.to_string().contains("stopped"), "{error}");
    assert!(started.elapsed() < Duration::from_secs(5));
    assert!(!crate::bot_compactor::is_compacting(&session));
    let record = fx.state.db.get_session(&session).unwrap().unwrap();
    assert_eq!(record.status, SessionStatus::Idle);
}

#[tokio::test(start_paused = true)]
async fn final_failure_clears_the_compaction_mark() {
    let fx = fixture(true);
    let session = fx.session(30);
    crate::bot_compactor::compact_session(&fx.state, session, None)
        .await
        .unwrap_err();
    assert_eq!(fx.calls(), 11);
    assert!(!crate::bot_compactor::is_compacting(&session));
    // Nothing is registered any more, so a later stop is a no-op.
    stop_session_calls(&fx.state, session);
}

#[tokio::test(start_paused = true)]
async fn migration_bridge_summary_recovers() {
    let fx = fixture(false);
    let session = fx.session(0);
    for text in ["old task", "recent task"] {
        fx.state
            .db
            .insert_message(&Message::user(session, text))
            .unwrap();
    }
    let records = fx.state.db.list_messages(&session).unwrap();
    let context =
        crate::engine_migration::portable_context_from_records(&records, &[], &Default::default(), "current", 20)
            .unwrap();
    let (bridged, method) =
        crate::engine_bridge_summary::bridge_if_truncated(&fx.state, session, context).await;
    assert_eq!(method, crate::engine_bridge_summary::MigrationMethod::Bridged);
    assert!(bridged.text.contains("Fixed Login Flow"));
}

#[tokio::test(start_paused = true)]
async fn pull_request_draft_request_recovers() {
    use crate::engine_bridge_summary::{call_for_request, collect_summary_with_timeout};
    let fx = fixture(false);
    let request = CompletionRequest::new("main", vec![Message::user(SessionId::new(), "log")]);
    let call = call_for_request(&fx.state, MODEL, request).unwrap();
    let drafted = collect_summary_with_timeout(call, Duration::from_secs(60), |_| {})
        .await
        .unwrap();
    assert_eq!(drafted, "Fixed Login Flow");
}

/// A client that leaves drops the request future; nothing keeps retrying.
#[tokio::test(start_paused = true)]
async fn dropping_the_request_ends_the_retries() {
    let fx = fixture(true);
    let call = utility_call(&fx.state, MODEL, vec![Message::user(SessionId::new(), "x")]).unwrap();
    let _ = tokio::time::timeout(Duration::from_secs(5), call.run(|_| {})).await;
    tokio::time::sleep(Duration::from_secs(600)).await;
    assert_eq!(fx.calls(), 2);
}

#[tokio::test(start_paused = true)]
async fn auto_title_recovers() {
    let fx = fixture(false);
    let session = fx.session(0);
    let mut events = fx.state.event_bus.subscribe();
    crate::session_titler::spawn_auto_title_task(
        fx.state.clone(),
        session,
        "please fix the login".into(),
        Some(MODEL.into()),
    );
    loop {
        if let SystemEvent::SessionRenamed { title, .. } = events.recv().await.unwrap() {
            assert_eq!(title, "Fixed Login Flow");
            break;
        }
    }
}

#[tokio::test(start_paused = true)]
async fn reflection_call_recovers() {
    let fx = fixture(false);
    let response = crate::reflection::call_reflection_llm(
        &fx.state,
        MODEL,
        SessionId::new(),
        "system",
        "digest",
    )
    .await
    .unwrap();
    assert_eq!(response.text, "Fixed Login Flow");
}

#[tokio::test(start_paused = true)]
async fn combine_summary_recovers() {
    let fx = fixture(false);
    let summary = LlmCombineSummarizer
        .summarize_session(&fx.state, SessionId::new(), MODEL, "A", "2026-01-01", "text")
        .await
        .unwrap();
    assert_eq!(summary, "Fixed Login Flow");
}

#[test]
fn cli_engine_models_never_become_utility_calls() {
    let fx = fixture(false);
    for model in [
        "claude-code/sonnet",
        "claude-cli/opus",
        "codex/gpt-5.6",
        "codex-cli/gpt",
        "antigravity/gemini",
        "agy/gemini#high",
    ] {
        assert!(require_api_model(model, "Test").is_err(), "{model}");
        assert!(utility_call(&fx.state, model, Vec::new()).is_err(), "{model}");
        assert!(crate::routes_bots::validate_compactor_model(Some(model)).is_err());
        assert_eq!(
            crate::session_titler::title_model(&fx.state, Some(model)).as_deref(),
            Some(MODEL),
            "a CLI chat is titled by the default API model"
        );
    }
    let mut cli_only = fx.state.clone();
    cli_only.default_model = Some("claude-code/sonnet".into());
    assert_eq!(crate::combine_runner::resolve_combine_model(&cli_only), None);
    assert_eq!(
        crate::session_titler::title_model(&cli_only, Some("codex/gpt")),
        None
    );
}

#[test]
fn effort_selectors_become_request_settings() {
    let fx = fixture(false);
    let request = |model: &str| {
        utility_call(&fx.state, model, Vec::new())
            .unwrap()
            .request()
            .clone()
    };
    let high = request("opencode-go/deepseek#high");
    assert_eq!(high.model, "deepseek");
    assert_eq!(
        high.thinking.and_then(|t| t.effort).as_deref(),
        Some("high")
    );
    assert_eq!(request("anthropic/claude-sonnet-5-5").model, "claude-sonnet-5-5");
    assert!(request(MODEL).thinking.is_none());
}
