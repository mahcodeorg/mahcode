//! Integration tests for `GET /api/sessions/{id}/migration-preview`,
//! `PATCH /api/sessions/{id}` `migration_strategy`, and dispatch strategy
//! handling (`Fresh` and `Summarize` fallback).

use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, RwLock};

use axum::body::{Body, to_bytes};
use axum::http::{Method, Request, StatusCode, header::CONTENT_TYPE};
use chrono::Utc;
use mahcode_core::{Message, MigrationStrategy, Session, SessionId};
use serde_json::{Value, json};
use tempfile::TempDir;
use tower::ServiceExt;

use crate::dispatch_external::{ExternalEngineKind, first_message_with_note};
use crate::engine_test_support::AssumeEnginesInstalled;
use crate::routes::ConfiguredModel;
use crate::{AppState, Database, TranscriptManager, build_router};

use super::MigrationPreviewResponse;

const BODY_LIMIT: usize = 16 * 1024 * 1024;

fn test_models() -> BTreeMap<String, ConfiguredModel> {
    let mut models = BTreeMap::new();
    for (id, name) in [
        ("claude-code/opus", "Opus"),
        ("antigravity/gemini-4-hydrogen-medium", "Gemini 4 Hydrogen (Medium)"),
        ("openai/gpt-4o", "GPT-4o"),
    ] {
        models.insert(
            id.to_string(),
            ConfiguredModel {
                name: Some(name.to_string()),
                context_window_tokens: None,
                vision: None,
            },
        );
    }
    models
}

struct Fixture {
    router: axum::Router,
    state: AppState,
    _temp_dir: TempDir,
}

fn fixture() -> Fixture {
    let db = Arc::new(Database::open_in_memory().expect("in-memory db"));
    let temp_dir = TempDir::new().expect("temp dir");
    let transcript_mgr = Arc::new(TranscriptManager::new(temp_dir.path()));
    let state = AppState {
        db: Arc::clone(&db),
        transcript_mgr,
        active_cancellations: Arc::new(RwLock::new(HashMap::new())),
        child_controls: Default::default(),
        todo_tools: Arc::default(),
        active_steers: Arc::default(),
        active_migrations: Default::default(),
        permission_service: Arc::new(crate::PermissionCoordinator::new()),
        provider: None,
        wirellm_url: None,
        wirellm_key: None,
        models: test_models(),
        discovered_models: Arc::default(),
        default_model: None,
        max_provider_retries: 1,
        event_bus: Default::default(),
        relay: Default::default(),
        web_provider: Arc::new(crate::web_provider::WebProvider::unavailable_for_tests()),
        antigravity_quota: crate::antigravity_quota::AntigravityQuotaCache::new(),
        opencode_quota: crate::opencode_quota::OpenCodeQuotaCache::new(),
        processes: crate::process_registry::ProcessRegistry::in_memory_for_tests(),
        terminals: Arc::new(crate::terminals::TerminalRegistry::in_memory_for_tests()),
    };
    Fixture {
        router: build_router(state.clone()),
        state,
        _temp_dir: temp_dir,
    }
}

fn seed_session(fx: &Fixture, project_id: &str, path: &str) -> SessionId {
    fx.state
        .db
        .insert_project(&crate::ProjectRecord {
            id: project_id.to_string(),
            path: path.to_string(),
            name: "mig".to_string(),
            created_at: Utc::now(),
        })
        .unwrap();
    let session = Session::new("coder", project_id, None);
    let id = session.id;
    fx.state.db.insert_session(&session).unwrap();
    id
}

async fn send(
    router: &axum::Router,
    method: Method,
    uri: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let mut req = Request::builder().method(method).uri(uri);
    let body = match body {
        Some(v) => {
            req = req.header(CONTENT_TYPE, "application/json");
            Body::from(v.to_string())
        }
        None => Body::empty(),
    };
    let res = router
        .clone()
        .oneshot(req.body(body).unwrap())
        .await
        .unwrap();
    let status = res.status();
    let bytes = to_bytes(res.into_body(), BODY_LIMIT).await.unwrap();
    let json = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    (status, json)
}

#[tokio::test]
async fn migration_preview_reports_required_false_for_null_same_and_empty_and_real_counts_otherwise() {
    let _engines = AssumeEnginesInstalled::new();
    let fx = fixture();
    let session_id = seed_session(&fx, "p1", "/tmp/mig-preview");

    // 1. NULL last_engine -> required: false
    let (status, body) = send(
        &fx.router,
        Method::GET,
        &format!(
            "/api/sessions/{session_id}/migration-preview?model=antigravity/gemini-4-hydrogen-medium"
        ),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let preview: MigrationPreviewResponse = serde_json::from_value(body).unwrap();
    assert!(!preview.required);
    assert_eq!(preview.to_key, "antigravity");
    assert_eq!(preview.to, "Antigravity");

    // 2. last_engine set, but no messages -> required: false
    fx.state
        .db
        .set_last_engine(&session_id, "claude_code")
        .unwrap();
    let (status, body) = send(
        &fx.router,
        Method::GET,
        &format!(
            "/api/sessions/{session_id}/migration-preview?model=antigravity/gemini-4-hydrogen-medium"
        ),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let preview: MigrationPreviewResponse = serde_json::from_value(body).unwrap();
    assert!(!preview.required);

    // 3. Add messages, but query same-engine model -> required: false
    fx.state
        .db
        .insert_message(&Message::user(session_id, "hello"))
        .unwrap();
    fx.state
        .db
        .insert_message(&Message::assistant(session_id, "hi there"))
        .unwrap();
    let (status, body) = send(
        &fx.router,
        Method::GET,
        &format!("/api/sessions/{session_id}/migration-preview?model=claude-code/opus"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let preview: MigrationPreviewResponse = serde_json::from_value(body).unwrap();
    assert!(!preview.required);

    // 4. Cross-engine with messages -> required: true with real counts
    fx.state
        .db
        .set_migration_strategy(&session_id, Some(MigrationStrategy::Summarize))
        .unwrap();
    let (status, body) = send(
        &fx.router,
        Method::GET,
        &format!(
            "/api/sessions/{session_id}/migration-preview?model=antigravity/gemini-4-hydrogen-medium"
        ),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let preview: MigrationPreviewResponse = serde_json::from_value(body).unwrap();
    assert!(preview.required);
    assert_eq!(preview.from, "Claude Code");
    assert_eq!(preview.from_key, "claude_code");
    assert_eq!(preview.to, "Antigravity");
    assert_eq!(preview.to_key, "antigravity");
    assert_eq!(preview.messages, 2);
    assert_eq!(preview.carried, 2);
    assert_eq!(preview.omitted, 0);
    assert!(preview.fits);
    assert_eq!(preview.remembered, Some(MigrationStrategy::Summarize));
    assert_eq!(preview.remembered_model, None);
    assert!(!preview.summary_available);

    // 4b. Set preference -> preview reports remembered_model & summary_available: true
    fx.state
        .db
        .set_preference(
            crate::dispatch_handoff::MIGRATION_SUMMARY_MODEL_PREF_KEY,
            "openai/gpt-4o",
        )
        .unwrap();
    let (status, body) = send(
        &fx.router,
        Method::GET,
        &format!(
            "/api/sessions/{session_id}/migration-preview?model=antigravity/gemini-4-hydrogen-medium"
        ),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let preview: MigrationPreviewResponse = serde_json::from_value(body).unwrap();
    assert_eq!(preview.remembered_model.as_deref(), Some("openai/gpt-4o"));
    assert!(preview.summary_available);

    // 5. Unknown model -> 400
    let (status, _) = send(
        &fx.router,
        Method::GET,
        &format!("/api/sessions/{session_id}/migration-preview?model=unknown/model"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn patch_session_stores_migration_strategy() {
    let _engines = AssumeEnginesInstalled::new();
    let fx = fixture();
    let session_id = seed_session(&fx, "p1", "/tmp/mig-patch");

    let (status, body) = send(
        &fx.router,
        Method::PATCH,
        &format!("/api/sessions/{session_id}"),
        Some(json!({
            "selected_model": "openai/gpt-4o",
            "migration_strategy": "fresh",
            "migration_summary_model": "openai/gpt-4o"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["selected_model"], "openai/gpt-4o");
    assert_eq!(body["migration_strategy"], "fresh");
    assert_eq!(body["migration_summary_model"], "openai/gpt-4o");
    assert_eq!(
        fx.state
            .db
            .get_session(&session_id)
            .unwrap()
            .unwrap()
            .migration_summary_model
            .as_deref(),
        Some("openai/gpt-4o")
    );
    assert_eq!(
        fx.state
            .db
            .get_preference(crate::dispatch_handoff::MIGRATION_SUMMARY_MODEL_PREF_KEY)
            .unwrap()
            .as_deref(),
        Some("openai/gpt-4o")
    );

    // External-engine summary model -> 400
    let (status, body) = send(
        &fx.router,
        Method::PATCH,
        &format!("/api/sessions/{session_id}"),
        Some(json!({
            "migration_summary_model": "claude-code/opus"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    // Rejected for being a CLI engine model, not for being unavailable.
    assert!(body.to_string().contains("CLI engine"), "{body}");
    assert_eq!(
        fx.state
            .db
            .get_session(&session_id)
            .unwrap()
            .unwrap()
            .migration_strategy
            .as_deref(),
        Some("fresh")
    );
}

#[tokio::test]
async fn fresh_strategy_omits_transcript_and_summarize_falls_back_to_as_is_on_compaction_failure() {
    let fx = fixture();
    let session_id = seed_session(&fx, "p1", "/tmp/mig-dispatch");
    fx.state
        .db
        .insert_message(&Message::user(session_id, "secret prior question"))
        .unwrap();
    fx.state
        .db
        .insert_message(&Message::assistant(session_id, "secret prior answer"))
        .unwrap();
    fx.state
        .db
        .insert_message(&Message::user(session_id, "new prompt"))
        .unwrap();

    // Fresh: no transcript carried, carried=0, omitted=0
    let fresh = first_message_with_note(
        &fx.state,
        session_id,
        ExternalEngineKind::ClaudeCode,
        "new prompt",
        true,
        MigrationStrategy::Fresh,
    )
    .await;
    assert_eq!(fresh.prompt, "new prompt");
    assert!(!fresh.prompt.contains("secret prior"));
    assert_eq!(fresh.carried, 0);
    assert_eq!(fresh.omitted, 0);
    assert!(fresh.has_prior_context);
    assert_eq!(fresh.strategy, MigrationStrategy::Fresh);

    // Summarize with no native default model configured -> compaction fails -> falls back to AsIs
    let fallback = first_message_with_note(
        &fx.state,
        session_id,
        ExternalEngineKind::ClaudeCode,
        "new prompt",
        true,
        MigrationStrategy::Summarize,
    )
    .await;
    assert_eq!(fallback.strategy, MigrationStrategy::AsIs);
    assert!(fallback.prompt.contains("secret prior question"));
    assert_eq!(fallback.carried, 2);
}

#[tokio::test]
async fn summarize_migration_runs_handoff_while_session_is_running() {
    use async_trait::async_trait;
    use futures_util::stream;
    use mahcode_core::SessionStatus;
    use mahcode_provider::{BoxStreamChunk, CompletionRequest, LlmProvider, ProviderError, StreamChunk};

    struct StatusAssertingProvider {
        db: Arc<Database>,
        session_id: SessionId,
        saw_running: Arc<std::sync::atomic::AtomicBool>,
    }

    #[async_trait]
    impl LlmProvider for StatusAssertingProvider {
        fn provider_name(&self) -> &'static str {
            "status-asserting-stub"
        }

        async fn stream(&self, _req: &CompletionRequest) -> Result<BoxStreamChunk, ProviderError> {
            let status = self.db.get_session(&self.session_id).unwrap().unwrap().status;
            assert_eq!(status, SessionStatus::Running, "session must be Running during summarize handoff");
            self.saw_running.store(true, std::sync::atomic::Ordering::SeqCst);
            Ok(Box::pin(stream::iter(vec![
                Ok(StreamChunk::Content("Summary of prior work.".to_string())),
                Ok(StreamChunk::Done(None)),
            ])))
        }
    }

    let mut fx = fixture();
    let session_id = seed_session(&fx, "p1", "/tmp/mig-running");
    fx.state
        .db
        .insert_message(&Message::user(session_id, "prior question"))
        .unwrap();
    fx.state
        .db
        .insert_message(&Message::assistant(session_id, "prior answer"))
        .unwrap();
    fx.state
        .db
        .insert_message(&Message::user(session_id, "next prompt"))
        .unwrap();
    fx.state
        .db
        .update_session_status(&session_id, SessionStatus::Running)
        .unwrap();
    fx.state
        .db
        .set_migration_summary_model(&session_id, Some("openai/gpt-4o"))
        .unwrap();

    let saw_running = Arc::new(std::sync::atomic::AtomicBool::new(false));
    fx.state.provider = Some(Arc::new(StatusAssertingProvider {
        db: Arc::clone(&fx.state.db),
        session_id,
        saw_running: Arc::clone(&saw_running),
    }));

    let res = first_message_with_note(
        &fx.state,
        session_id,
        ExternalEngineKind::ClaudeCode,
        "next prompt",
        true,
        MigrationStrategy::Summarize,
    )
    .await;
    assert!(saw_running.load(std::sync::atomic::Ordering::SeqCst));
    assert_eq!(res.strategy, MigrationStrategy::Summarize);
    assert!(res.prompt.contains("Summary of prior work."));
    assert_eq!(
        fx.state.db.get_session(&session_id).unwrap().unwrap().status,
        SessionStatus::Running
    );
}

#[tokio::test]
async fn as_is_migration_drops_overflow_without_calling_a_summarizing_model() {
    use async_trait::async_trait;
    use mahcode_provider::{BoxStreamChunk, CompletionRequest, LlmProvider, ProviderError};

    struct PanickingProvider;

    #[async_trait]
    impl LlmProvider for PanickingProvider {
        fn provider_name(&self) -> &'static str {
            "panicking-stub"
        }

        async fn stream(&self, _req: &CompletionRequest) -> Result<BoxStreamChunk, ProviderError> {
            panic!("as_is migration must not invoke a summarizing model");
        }
    }

    let mut fx = fixture();
    let session_id = seed_session(&fx, "p1", "/tmp/mig-as-is");
    // Oversized transcript: forces `portable_context` to truncate.
    for i in 0..12 {
        let filler = "x".repeat(10_000);
        fx.state
            .db
            .insert_message(&Message::user(session_id, format!("q{i} {filler}")))
            .unwrap();
        fx.state
            .db
            .insert_message(&Message::assistant(session_id, format!("a{i} {filler}")))
            .unwrap();
    }
    fx.state
        .db
        .insert_message(&Message::user(session_id, "new prompt"))
        .unwrap();
    // A native summarizer IS resolvable, so only the strategy gate can stop it.
    fx.state.default_model = Some("openai/gpt-4o".to_string());
    fx.state.provider = Some(Arc::new(PanickingProvider));

    let res = first_message_with_note(
        &fx.state,
        session_id,
        ExternalEngineKind::ClaudeCode,
        "new prompt",
        true,
        MigrationStrategy::AsIs,
    )
    .await;

    assert_eq!(res.strategy, MigrationStrategy::AsIs);
    assert!(res.omitted > 0, "transcript should have overflowed");
    assert!(res.prompt.contains(crate::engine_migration::OMITTED));
    assert!(!res.prompt.contains("written by"));
    assert_eq!(res.bridge_model, None);
    assert_eq!(
        res.method,
        crate::engine_bridge_summary::MigrationMethod::Direct
    );
}

#[tokio::test]
async fn native_migration_records_last_engine_immediately_and_clears_preview_requirement() {
    let fx = fixture();
    let session_id = seed_session(&fx, "p1", "/tmp/mig-native-immediate");
    fx.state
        .db
        .set_last_engine(&session_id, "claude_code")
        .unwrap();
    fx.state
        .db
        .insert_message(&Message::user(session_id, "prior turn"))
        .unwrap();
    fx.state
        .db
        .insert_message(&Message::assistant(session_id, "prior reply"))
        .unwrap();

    // Before migration, preview reports migration required.
    let (status, body) = send(
        &fx.router,
        Method::GET,
        &format!("/api/sessions/{session_id}/migration-preview?model=openai/gpt-4o"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let before: MigrationPreviewResponse = serde_json::from_value(body).unwrap();
    assert!(before.required);

    // Run native migration prep (before any turn completes).
    let record = fx.state.db.get_session(&session_id).unwrap().unwrap();
    let mut history = crate::dispatch::load_session_history(&fx.state.db, &session_id).unwrap();
    let cancel_token = crate::engine_migration::prepare_native_migration_or_cancel(
        &fx.state,
        &record,
        &mut history,
        "follow up",
        "openai/gpt-4o",
    )
    .await;
    assert!(cancel_token.is_some());

    // Immediately after migration prep, last_engine is native and preview no
    // longer prompts for migration on follow-ups.
    assert_eq!(
        fx.state
            .db
            .get_session(&session_id)
            .unwrap()
            .unwrap()
            .last_engine
            .as_deref(),
        Some("native")
    );
    let (status, body) = send(
        &fx.router,
        Method::GET,
        &format!("/api/sessions/{session_id}/migration-preview?model=openai/gpt-4o"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let after: MigrationPreviewResponse = serde_json::from_value(body).unwrap();
    assert!(!after.required);
    assert_eq!(after.from_key, "native");
    assert_eq!(after.to_key, "native");
}
