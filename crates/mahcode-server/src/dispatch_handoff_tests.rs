use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use chrono::Utc;
use futures_util::stream;
use mahcode_agent::system_prompts::DEFAULT_HANDOFF_PROMPT;
use mahcode_core::{Message, Session, SessionStatus};
use mahcode_provider::{BoxStreamChunk, CompletionRequest, LlmProvider, ProviderError, StreamChunk};

use super::{
    HANDOFF_MODEL_PREF_KEY, HandoffStreamEvent, handoff_request_model, handoff_session,
    handoff_session_stream,
};
use crate::db::ProjectRecord;
use crate::routes::AppState;
use crate::{Database, ServerError, TranscriptManager};

struct CapturingHandoffProvider {
    requests: Mutex<Vec<CompletionRequest>>,
    reply: String,
}

impl CapturingHandoffProvider {
    fn new(reply: impl Into<String>) -> Self {
        Self {
            requests: Mutex::new(Vec::new()),
            reply: reply.into(),
        }
    }
}

#[async_trait]
impl LlmProvider for CapturingHandoffProvider {
    fn provider_name(&self) -> &'static str {
        "capturing-handoff-test"
    }

    async fn stream(&self, request: &CompletionRequest) -> Result<BoxStreamChunk, ProviderError> {
        self.requests.lock().unwrap().push(request.clone());
        let reply = self.reply.clone();
        Ok(Box::pin(stream::iter(vec![
            Ok(StreamChunk::Content(reply)),
            Ok(StreamChunk::Done(None)),
        ])))
    }
}

fn test_state(
    project_root: &std::path::Path,
    provider: Arc<dyn LlmProvider>,
) -> (AppState, ProjectRecord) {
    let db = Arc::new(Database::open_in_memory().unwrap());
    let project = ProjectRecord {
        id: "proj-1".into(),
        path: project_root.to_string_lossy().into_owned(),
        name: "demo".into(),
        created_at: Utc::now(),
    };
    db.insert_project(&project).unwrap();
    let transcript_dir = project_root.join(".transcripts");
    let transcript_mgr = Arc::new(TranscriptManager::new(&transcript_dir));
    let mut models = BTreeMap::new();
    models.insert(
        "wirellm/main".into(),
        crate::routes::ConfiguredModel {
            name: Some("Main".into()),
            context_window_tokens: None,
            vision: None,
        },
    );
    let state = AppState {
        db: Arc::clone(&db),
        transcript_mgr,
        active_cancellations: Arc::default(),
        child_controls: Default::default(),
        todo_tools: Arc::default(),
        active_steers: Arc::default(),
        active_migrations: Default::default(),
        permission_service: Arc::new(crate::PermissionCoordinator::new()),
        provider: Some(provider),
        wirellm_url: None,
        wirellm_key: None,
        models,
        discovered_models: Arc::default(),
        default_model: Some("wirellm/main".into()),
        max_provider_retries: 0,
        event_bus: Default::default(),
        relay: Default::default(),
        web_provider: Arc::new(crate::web_provider::WebProvider::unavailable_for_tests()),
        antigravity_quota: crate::antigravity_quota::AntigravityQuotaCache::new(),
        opencode_quota: crate::opencode_quota::OpenCodeQuotaCache::new(),
        processes: crate::process_registry::ProcessRegistry::in_memory_for_tests(),
        terminals: std::sync::Arc::new(crate::terminals::TerminalRegistry::in_memory_for_tests()),
    };
    (state, project)
}

#[tokio::test]
async fn handoff_from_claude_session_uses_native_provider_and_caches_model() {
    let dir = tempfile::tempdir().unwrap();
    let project_root = dir.path().join("proj");
    std::fs::create_dir_all(&project_root).unwrap();
    let provider = Arc::new(CapturingHandoffProvider::new("## Handoff Summary\nReady to continue."));
    let (state, project) = test_state(&project_root, provider.clone());

    let mut source = Session::new("claude-code", &project.id, None);
    source.status = SessionStatus::Idle;
    source.title = Some("Fix Auth".into());
    state.db.insert_session(&source).unwrap();
    state
        .db
        .update_session_selected_model(&source.id, Some("claude-code/sonnet"))
        .unwrap();
    state
        .db
        .insert_message(&Message::user(source.id, "Please fix login"))
        .unwrap();
    state
        .db
        .insert_message(&Message::assistant(source.id, "Updated auth.rs"))
        .unwrap();

    let result = handoff_session(&state, source.id, Some("wirellm/main".into()), false, false)
        .await
        .unwrap();

    assert_eq!(result.session.project_id, project.id);
    assert_eq!(result.session.title.as_deref(), Some("Handoff: Fix Auth"));
    assert_eq!(result.model, "wirellm/main");
    assert_eq!(result.summary, "## Handoff Summary\nReady to continue.");

    let cached = state.db.get_preference(HANDOFF_MODEL_PREF_KEY).unwrap();
    assert_eq!(cached.as_deref(), Some("wirellm/main"));

    let new_messages = state.db.list_messages(&result.session.id).unwrap();
    assert_eq!(new_messages.len(), 2);
    assert_eq!(new_messages[1].content, "## Handoff Summary\nReady to continue.");

    let captured = provider.requests.lock().unwrap();
    assert_eq!(captured.len(), 1);
    assert!(captured[0].messages[0].content.contains(DEFAULT_HANDOFF_PROMPT));
}

#[tokio::test]
async fn handoff_uses_custom_mc_handoff_md_when_present() {
    let dir = tempfile::tempdir().unwrap();
    let project_root = dir.path().join("proj");
    std::fs::create_dir_all(project_root.join(".mc")).unwrap();
    std::fs::write(
        project_root.join(".mc/handoff.md"),
        "Custom project handoff instructions.",
    )
    .unwrap();
    let provider = Arc::new(CapturingHandoffProvider::new("Custom handoff output"));
    let (state, project) = test_state(&project_root, provider.clone());

    let source = Session::new("antigravity", &project.id, None);
    state.db.insert_session(&source).unwrap();
    state
        .db
        .insert_message(&Message::user(source.id, "Investigate bug"))
        .unwrap();

    let result = handoff_session(&state, source.id, Some("wirellm/main".into()), false, false)
        .await
        .unwrap();
    assert_eq!(result.summary, "Custom handoff output");

    let captured = provider.requests.lock().unwrap();
    assert!(captured[0].messages[0]
        .content
        .contains("Custom project handoff instructions."));
}

#[tokio::test]
async fn handoff_rejects_external_cli_models_and_empty_sessions() {
    let dir = tempfile::tempdir().unwrap();
    let project_root = dir.path().join("proj");
    std::fs::create_dir_all(&project_root).unwrap();
    let provider = Arc::new(CapturingHandoffProvider::new("unused"));
    let (state, project) = test_state(&project_root, provider);

    let source = Session::new("coder", &project.id, None);
    state.db.insert_session(&source).unwrap();

    let err = handoff_session(&state, source.id, Some("claude-code/sonnet".into()), false, false)
        .await
        .unwrap_err();
    assert!(matches!(err, ServerError::BadRequest(_)));

    let err = handoff_session(&state, source.id, Some("wirellm/main".into()), false, false)
        .await
        .unwrap_err();
    assert!(matches!(err, ServerError::BadRequest(_)));
}

#[tokio::test]
async fn handoff_session_stream_emits_status_deltas_and_done() {
    let dir = tempfile::tempdir().unwrap();
    let project_root = dir.path().join("proj");
    std::fs::create_dir_all(&project_root).unwrap();
    let provider = Arc::new(CapturingHandoffProvider::new("Streamed handoff summary"));
    let (state, project) = test_state(&project_root, provider);

    let source = Session::new("claude-code", &project.id, None);
    state.db.insert_session(&source).unwrap();
    state
        .db
        .insert_message(&Message::user(source.id, "Hello"))
        .unwrap();

    let response = handoff_session_stream(state, source.id, Some("wirellm/main".into()), false)
        .await
        .unwrap();
    let body = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .unwrap();
    let text = String::from_utf8(body.to_vec()).unwrap();
    let events: Vec<HandoffStreamEvent> = text
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();

    assert!(matches!(&events[0], HandoffStreamEvent::Status { stage, .. } if stage == "streaming"));
    assert!(events
        .iter()
        .any(|e| matches!(e, HandoffStreamEvent::Delta { delta } if delta == "Streamed handoff summary")));
    assert!(matches!(events.last(), Some(HandoffStreamEvent::Done(_))));
}

#[tokio::test]
async fn handoff_override_current_resets_external_engine_and_preserves_session_and_model() {
    let dir = tempfile::tempdir().unwrap();
    let project_root = dir.path().join("proj");
    std::fs::create_dir_all(&project_root).unwrap();

    for (agent, selected_model, engine_key, external_id) in [
        ("antigravity", "antigravity/hydrogen", "antigravity", "conv-123"),
        ("claude-code", "claude-code/sonnet", "claude_code", "ses-456"),
        ("codex", "codex/gpt-5", "codex", "thr-789"),
    ] {
        let provider = Arc::new(CapturingHandoffProvider::new("Fresh handoff context"));
        let (state, project) = test_state(&project_root, provider);

        let mut source = Session::new(agent, &project.id, None);
        source.status = SessionStatus::Idle;
        source.title = Some("Active Work".into());
        state.db.insert_session(&source).unwrap();
        state
            .db
            .update_session_selected_model(&source.id, Some(selected_model))
            .unwrap();
        state
            .db
            .bind_engine_conversation(&source.id, engine_key, external_id)
            .unwrap();
        state
            .db
            .establish_engine_identity(&source.id, engine_key, selected_model)
            .unwrap();
        state
            .db
            .insert_message(&Message::user(source.id, "Old prompt"))
            .unwrap();
        state
            .db
            .insert_message(&Message::assistant(source.id, "Old reply"))
            .unwrap();

        let result = handoff_session(&state, source.id, Some("wirellm/main".into()), true, false)
            .await
            .unwrap();

        assert_eq!(result.session.id, source.id);
        assert_eq!(
            result.session.selected_model.as_deref(),
            Some(selected_model),
            "override must preserve the original session model"
        );
        assert_eq!(result.session.title.as_deref(), Some("Active Work"));
        assert!(result.session.external_model.is_none());
        assert!(result.session.external_synced_at.is_none());

        assert!(
            state
                .db
                .engine_binding(&source.id, engine_key)
                .unwrap()
                .is_none(),
            "handoff must clear engine bindings"
        );

        let persisted = state.db.get_session(&source.id).unwrap().unwrap();
        let new_inference_id = persisted.inference_session_id.unwrap();
        assert!(
            new_inference_id.starts_with("ses_"),
            "external prefix should be cleared so next turn starts a new external session, got {new_inference_id}"
        );
        assert_ne!(new_inference_id, external_id);

        let messages = state.db.list_messages(&source.id).unwrap();
        assert_eq!(messages.len(), 2);
        assert_eq!(messages[1].content, "Fresh handoff context");
    }
}

#[tokio::test]
async fn handoff_override_current_clears_uuid_title_and_rejects_running_session() {
    let dir = tempfile::tempdir().unwrap();
    let project_root = dir.path().join("proj");
    std::fs::create_dir_all(&project_root).unwrap();
    let provider = Arc::new(CapturingHandoffProvider::new("Summary"));
    let (state, project) = test_state(&project_root, provider);

    let mut running = Session::new("coder", &project.id, None);
    running.status = SessionStatus::Running;
    state.db.insert_session(&running).unwrap();
    state
        .db
        .insert_message(&Message::user(running.id, "In flight"))
        .unwrap();

    let err = handoff_session(&state, running.id, Some("wirellm/main".into()), true, false)
        .await
        .unwrap_err();
    assert!(matches!(err, ServerError::BadRequest(ref msg) if msg.contains("while a turn is running")));

    // `allow_running: true` (migration path) succeeds while the session is Running.
    let mig_res = handoff_session(&state, running.id, Some("wirellm/main".into()), true, true)
        .await
        .unwrap();
    assert_eq!(mig_res.session.id, running.id);
    assert_eq!(mig_res.session.status, SessionStatus::Running);

    // Once idle, a UUID title (legacy external resume fallback) is cleared on override.
    state
        .db
        .update_session_status(&running.id, SessionStatus::Idle)
        .unwrap();
    state
        .db
        .update_session_title(
            &running.id,
            Some("11111111-2222-3333-4444-555555555555".to_string()),
        )
        .unwrap();
    let result = handoff_session(&state, running.id, Some("wirellm/main".into()), true, false)
        .await
        .unwrap();
    assert_eq!(result.session.id, running.id);
    assert!(result.session.title.is_none());
}

#[test]
fn handoff_request_model_strips_effort_suffix_and_provider_prefix() {
    let (base, api, effort) = handoff_request_model("opencode-go/deepseek-v4.1-flash#high");
    assert_eq!(base, "opencode-go/deepseek-v4.1-flash");
    assert_eq!(api, "deepseek-v4.1-flash");
    assert_eq!(effort.as_deref(), Some("high"));

    let (base, api, effort) = handoff_request_model("anthropic/claude-sonnet-5-5");
    assert_eq!(base, "anthropic/claude-sonnet-5-5");
    assert_eq!(api, "claude-sonnet-5-5");
    assert_eq!(effort, None);
}
