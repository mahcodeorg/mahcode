//! Unit tests for `engine_bridge_summary.rs`.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use chrono::Utc;
use futures_util::stream;
use mahcode_agent::system_prompts::BRIDGE_SUMMARY_PROMPT;
use mahcode_agent::utility::UtilityCall;
use mahcode_core::{MessageId, Role, SessionId};
use mahcode_provider::{BoxStreamChunk, CompletionRequest, LlmProvider, ProviderError, StreamChunk};

use super::{
    MigrationMethod, bridge_if_truncated, bridge_if_truncated_with, collect_summary_with_timeout,
    render_dropped_for_summary, resolve_bridge_model, rewrite_with_summary,
};
use crate::db::{MessageRecord, ProjectRecord};
use crate::dispatch_handoff::HANDOFF_MODEL_PREF_KEY;
use crate::engine_migration::{PortableContext, portable_context_from_records};
use crate::routes::{AppState, ConfiguredModel};
use crate::{Database, TranscriptManager};

struct StubProvider {
    requests: Mutex<Vec<CompletionRequest>>,
    outcome: StubOutcome,
}

enum StubOutcome {
    Reply(String),
    Error(&'static str),
    Sleep(Duration),
}

impl StubProvider {
    fn reply(text: impl Into<String>) -> Self {
        Self {
            requests: Mutex::new(Vec::new()),
            outcome: StubOutcome::Reply(text.into()),
        }
    }

    fn error(msg: &'static str) -> Self {
        Self {
            requests: Mutex::new(Vec::new()),
            outcome: StubOutcome::Error(msg),
        }
    }

    fn slow(delay: Duration) -> Self {
        Self {
            requests: Mutex::new(Vec::new()),
            outcome: StubOutcome::Sleep(delay),
        }
    }
}

#[async_trait]
impl LlmProvider for StubProvider {
    fn provider_name(&self) -> &'static str {
        "stub-bridge-test"
    }

    async fn stream(&self, request: &CompletionRequest) -> Result<BoxStreamChunk, ProviderError> {
        self.requests.lock().unwrap().push(request.clone());
        match &self.outcome {
            StubOutcome::Reply(text) => {
                let text = text.clone();
                Ok(Box::pin(stream::iter(vec![
                    Ok(StreamChunk::Content(text)),
                    Ok(StreamChunk::Done(None)),
                ])))
            }
            StubOutcome::Error(msg) => Err(ProviderError::Other((*msg).into())),
            StubOutcome::Sleep(delay) => {
                tokio::time::sleep(*delay).await;
                Ok(Box::pin(stream::iter(vec![
                    Ok(StreamChunk::Content("too late".into())),
                    Ok(StreamChunk::Done(None)),
                ])))
            }
        }
    }
}

fn test_state(
    project_root: &std::path::Path,
    provider: Option<Arc<dyn LlmProvider>>,
    default_model: Option<&str>,
    extra_models: &[(&str, Option<&str>)],
) -> AppState {
    let db = Arc::new(Database::open_in_memory().unwrap());
    let project = ProjectRecord {
        id: "proj-1".into(),
        path: project_root.to_string_lossy().into_owned(),
        name: "demo".into(),
        created_at: Utc::now(),
    };
    db.insert_project(&project).unwrap();
    let transcript_mgr = Arc::new(TranscriptManager::new(project_root.join(".transcripts")));
    let mut models = BTreeMap::new();
    for (id, name) in extra_models {
        models.insert(
            (*id).to_string(),
            ConfiguredModel {
                name: name.map(str::to_string),
                context_window_tokens: None,
                vision: None,
            },
        );
    }
    AppState {
        db,
        transcript_mgr,
        active_cancellations: Arc::default(),
        child_controls: Default::default(),
        todo_tools: Arc::default(),
        active_steers: Arc::default(),
        active_migrations: Default::default(),
        permission_service: Arc::new(crate::PermissionCoordinator::new()),
        provider,
        wirellm_url: None,
        wirellm_key: None,
        models,
        discovered_models: Arc::default(),
        default_model: default_model.map(str::to_string),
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

fn msg(role: Role, content: &str) -> MessageRecord {
    MessageRecord {
        id: MessageId::new(),
        session_id: SessionId::new(),
        role,
        content: content.to_string(),
        thinking: None,
        token_usage: None,
        created_at: Utc::now(),
        tool_calls: Vec::new(),
    }
}

fn truncated_ctx() -> PortableContext {
    let messages = [
        msg(Role::User, "old task"),
        msg(Role::Assistant, "old reply"),
        msg(Role::User, "recent task"),
    ];
    // "User: recent task\n\n" is 19 chars, so cap=20 drops the first two messages.
    portable_context_from_records(&messages, &[], &Default::default(), "current", 20).unwrap()
}

#[tokio::test]
async fn direct_short_circuit_makes_no_provider_call() {
    let dir = tempfile::tempdir().unwrap();
    let provider = Arc::new(StubProvider::reply("should not be called"));
    let state = test_state(
        dir.path(),
        Some(provider.clone()),
        Some("wirellm/main"),
        &[("wirellm/main", Some("Main"))],
    );
    let messages = [msg(Role::User, "hello"), msg(Role::Assistant, "hi")];
    let ctx = portable_context_from_records(&messages, &[], &Default::default(), "next", 10_000).unwrap();
    assert!(!ctx.truncated);

    let calls = Arc::new(AtomicUsize::new(0));
    let calls_ref = Arc::clone(&calls);
    let (out, method) = bridge_if_truncated_with(&state, SessionId::new(), ctx.clone(), |_, _, _| {
        calls_ref.fetch_add(1, Ordering::SeqCst);
        Box::pin(async { Ok("unused".to_string()) })
    })
    .await;

    assert_eq!(method, MigrationMethod::Direct);
    assert_eq!(out, ctx);
    assert_eq!(calls.load(Ordering::SeqCst), 0);
    assert!(provider.requests.lock().unwrap().is_empty());
}

#[test]
fn render_dropped_for_summary_caps_to_newest_entries() {
    let dropped = vec![
        "User: oldest\n\n".to_string(),
        "Assistant: middle\n\n".to_string(),
        "User: newest dropped\n\n".to_string(),
    ];
    // "Assistant: middle\n\n" (19) + "User: newest dropped\n\n" (22) = 41
    let rendered = render_dropped_for_summary(&dropped, 41).unwrap();
    assert!(!rendered.contains("oldest"));
    assert!(rendered.starts_with("[earlier dropped messages omitted]\n\n"));
    assert!(rendered.contains("Assistant: middle\n\nUser: newest dropped\n\n"));

    // Oversized single entry -> None
    assert!(render_dropped_for_summary(&dropped, 5).is_none());
}

#[test]
fn rewrite_with_summary_preserves_header_footer_and_kept_turns() {
    let ctx = truncated_ctx();
    let rewritten =
        rewrite_with_summary(&ctx.text, "Main (wirellm/main)", "Summary body.").unwrap();

    assert!(rewritten.starts_with("[mahcode: this conversation started with another model."));
    assert!(!rewritten.contains("[earlier messages omitted]"));
    assert!(rewritten.contains(
        "[summary of the earlier part of this conversation, written by Main (wirellm/main)]\nSummary body.\n[end of summary]\n\n"
    ));
    assert!(rewritten.contains("User: recent task\n\n"));
    assert!(rewritten.ends_with("[end of prior conversation. Respond to the user's latest message below.]"));
}

#[test]
fn resolve_bridge_model_skips_external_pref_and_falls_back_to_native_default() {
    // Engine models must be skipped for being CLI models, not for being absent.
    let _engines = crate::engine_test_support::AssumeEnginesInstalled::new();
    let dir = tempfile::tempdir().unwrap();
    let state = test_state(
        dir.path(),
        None,
        Some("wirellm/main"),
        &[
            ("wirellm/main", Some("Main")),
            ("wirellm/fast", Some("Fast")),
            ("claude-code/opus", Some("Opus")),
        ],
    );

    // No pref -> default native model
    assert_eq!(resolve_bridge_model(&state, None).as_deref(), Some("wirellm/main"));

    // Native handoff pref (step 3) -> uses handoff pref
    state.db.set_preference(HANDOFF_MODEL_PREF_KEY, "wirellm/fast").unwrap();
    assert_eq!(resolve_bridge_model(&state, None).as_deref(), Some("wirellm/fast"));

    // External handoff pref -> falls back to default native model
    state.db.set_preference(HANDOFF_MODEL_PREF_KEY, "claude-code/opus").unwrap();
    assert_eq!(resolve_bridge_model(&state, None).as_deref(), Some("wirellm/main"));

    // Unavailable handoff pref -> falls back to default native model
    state.db.set_preference(HANDOFF_MODEL_PREF_KEY, "wirellm/missing").unwrap();
    assert_eq!(resolve_bridge_model(&state, None).as_deref(), Some("wirellm/main"));

    // Native migration_summary_model pref (step 2) beats handoff pref (step 3)
    state.db.set_preference(HANDOFF_MODEL_PREF_KEY, "wirellm/fast").unwrap();
    state
        .db
        .set_preference(crate::dispatch_handoff::MIGRATION_SUMMARY_MODEL_PREF_KEY, "wirellm/main")
        .unwrap();
    assert_eq!(resolve_bridge_model(&state, None).as_deref(), Some("wirellm/main"));

    // External or unavailable step 2 falls back to step 3
    state
        .db
        .set_preference(crate::dispatch_handoff::MIGRATION_SUMMARY_MODEL_PREF_KEY, "claude-code/opus")
        .unwrap();
    assert_eq!(resolve_bridge_model(&state, None).as_deref(), Some("wirellm/fast"));
    state
        .db
        .set_preference(crate::dispatch_handoff::MIGRATION_SUMMARY_MODEL_PREF_KEY, "wirellm/missing")
        .unwrap();
    assert_eq!(resolve_bridge_model(&state, None).as_deref(), Some("wirellm/fast"));

    // Per-session migration_summary_model (step 1) beats step 2 and step 3
    let session = mahcode_core::Session::new("coder", "proj-1", None);
    state.db.insert_session(&session).unwrap();
    state
        .db
        .set_preference(crate::dispatch_handoff::MIGRATION_SUMMARY_MODEL_PREF_KEY, "wirellm/main")
        .unwrap();
    state
        .db
        .set_migration_summary_model(&session.id, Some("wirellm/fast"))
        .unwrap();
    let rec = state.db.get_session(&session.id).unwrap().unwrap();
    assert_eq!(resolve_bridge_model(&state, Some(&rec)).as_deref(), Some("wirellm/fast"));

    // External or unavailable step 1 falls back to step 2
    for bad in ["claude-code/opus", "wirellm/missing"] {
        state
            .db
            .set_migration_summary_model(&session.id, Some(bad))
            .unwrap();
        let rec = state.db.get_session(&session.id).unwrap().unwrap();
        assert_eq!(resolve_bridge_model(&state, Some(&rec)).as_deref(), Some("wirellm/main"));
    }

    // External default too -> None
    let external_only = test_state(
        dir.path(),
        None,
        Some("antigravity/gemini"),
        &[("antigravity/gemini", Some("Gemini"))],
    );
    assert!(resolve_bridge_model(&external_only, None).is_none());
}

#[tokio::test]
async fn bridge_if_truncated_rewrites_text_and_sets_bridge_model() {
    let dir = tempfile::tempdir().unwrap();
    let provider = Arc::new(StubProvider::reply("User asked for X; auth.rs updated."));
    let state = test_state(
        dir.path(),
        Some(provider.clone()),
        Some("wirellm/main"),
        &[("wirellm/main", Some("Main"))],
    );
    let ctx = truncated_ctx();
    assert_eq!(ctx.dropped.len(), 2);

    let (out, method) = bridge_if_truncated(&state, SessionId::new(), ctx).await;
    assert_eq!(method, MigrationMethod::Bridged);
    assert_eq!(out.bridge_model.as_deref(), Some("Main (wirellm/main)"));
    assert!(out.text.contains(
        "[summary of the earlier part of this conversation, written by Main (wirellm/main)]\nUser asked for X; auth.rs updated.\n[end of summary]"
    ));
    assert!(!out.text.contains("[earlier messages omitted]"));
    assert!(out.text.contains("User: recent task\n\n"));

    let reqs = provider.requests.lock().unwrap();
    assert_eq!(reqs.len(), 1);
    assert_eq!(reqs[0].model, "main");
    assert_eq!(
        reqs[0].messages[0].content,
        mahcode_agent::summary_guard::with_summary_rules(BRIDGE_SUMMARY_PROMPT)
    );
    assert!(reqs[0].messages[1].content.contains("User: old task"));
    assert!(reqs[0].messages[1].content.contains("Assistant: old reply"));
    assert!(!reqs[0].messages[1].content.contains("recent task"));
}

#[tokio::test]
async fn provider_error_and_timeout_fall_back_to_direct_unchanged() {
    let dir = tempfile::tempdir().unwrap();
    let err_provider = Arc::new(StubProvider::error("boom"));
    let state = test_state(
        dir.path(),
        Some(err_provider),
        Some("wirellm/main"),
        &[("wirellm/main", Some("Main"))],
    );
    let ctx = truncated_ctx();
    let original_text = ctx.text.clone();

    let (out, method) = bridge_if_truncated(&state, SessionId::new(), ctx.clone()).await;
    assert_eq!(method, MigrationMethod::Direct);
    assert_eq!(out.text, original_text);
    assert!(out.bridge_model.is_none());

    // Timeout via collect_summary_with_timeout + injectable bridge_if_truncated_with
    let slow_provider = Arc::new(StubProvider::slow(Duration::from_millis(200)));
    let (out2, method2) = bridge_if_truncated_with(&state, SessionId::new(), ctx, |_, _, req| {
        let call = UtilityCall::from_request(slow_provider.clone(), req)
            .retry(mahcode_agent::RetryPolicy::new(0));
        Box::pin(collect_summary_with_timeout(call, Duration::from_millis(20), |_| {}))
    })
    .await;
    assert_eq!(method2, MigrationMethod::Direct);
    assert_eq!(out2.text, original_text);
    assert!(out2.bridge_model.is_none());
}
