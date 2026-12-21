use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use chrono::Utc;
use futures_util::stream::iter;
use mahcode_core::{EventBus, Session, SessionId, SessionStatus, SystemEvent};
use mahcode_provider::{
    BoxStreamChunk, CompletionRequest, DiscoveredModel, LlmProvider, ProviderError, StreamChunk,
};
use tempfile::TempDir;
use tokio::sync::Notify;

use super::{
    apply_provisional_title_if_placeholder, clean_generated_title, is_placeholder_title,
    smart_provisional_title, spawn_auto_title_task,
};
use crate::db::ProjectRecord;
use crate::{AppState, Database, TranscriptManager};

fn titler_test_state() -> (AppState, EventBus, SessionId, TempDir) {
    let temp_dir = TempDir::new().expect("temp dir creates");
    let db = Arc::new(Database::open_in_memory().expect("db opens"));
    let project = ProjectRecord {
        id: "proj-1".to_string(),
        path: temp_dir.path().to_string_lossy().to_string(),
        name: "test-proj".to_string(),
        created_at: Utc::now(),
    };
    db.insert_project(&project).expect("project inserts");

    let session_id = SessionId::new();
    let now = Utc::now();
    db.insert_session(&Session {
        id: session_id,
        project_id: project.id,
        parent_session_id: None,
        agent: "Code".to_string(),
        title: Some("Interactive Session".to_string()),
        status: SessionStatus::Idle,
        messages: Vec::new(),
        created_at: now,
        updated_at: now,
    })
    .expect("session inserts");

    let event_bus = EventBus::default();
    let state = AppState {
        db,
        transcript_mgr: Arc::new(TranscriptManager::new(temp_dir.path())),
        active_cancellations: Arc::default(),
        child_controls: Default::default(),
        todo_tools: Arc::default(),
        active_steers: Arc::default(),
        active_migrations: Default::default(),
        permission_service: Arc::new(crate::PermissionCoordinator::new()),
        provider: None,
        wirellm_url: None,
        wirellm_key: None,
        models: [(
            "wirellm/main".to_string(),
            crate::routes::ConfiguredModel {
                name: Some("Main".to_string()),
                context_window_tokens: None,
                vision: None,
            },
        )]
        .into_iter()
        .collect(),
        discovered_models: Arc::default(),
        default_model: Some("wirellm/main".to_string()),
        max_provider_retries: 2,
        event_bus: event_bus.clone(),
        relay: Default::default(),
        web_provider: Arc::new(crate::web_provider::WebProvider::unavailable_for_tests()),
        antigravity_quota: crate::antigravity_quota::AntigravityQuotaCache::new(),
        opencode_quota: crate::opencode_quota::OpenCodeQuotaCache::new(),
        processes: crate::process_registry::ProcessRegistry::in_memory_for_tests(),
        terminals: Arc::new(crate::terminals::TerminalRegistry::in_memory_for_tests()),
    };
    (state, event_bus, session_id, temp_dir)
}

#[test]
fn test_smart_provisional_title_strips_fillers_and_capitalizes() {
    let title1 = smart_provisional_title(
        "now that’s probably a wirellm bug right? whh doesn’t the provider show support for reasoning",
    );
    assert_eq!(title1, "Wirellm Bug Right Whh Doesn’t Provider");

    let title2 = smart_provisional_title(
        "let’s fix a bug bugs in mah code, when a selector is clicked,the focus should be on the models",
    );
    assert_eq!(title2, "Bugs In Mah Code When Selector");

    let title3 = smart_provisional_title("can you please add support for dark mode?");
    assert_eq!(title3, "Add Support For Dark Mode");

    let title4 = smart_provisional_title("<USER_REQUEST>\nauto naming the session doesn't work...\n</USER_REQUEST>");
    assert_eq!(title4, "Auto Naming Session Doesn't Work");

    let title5 = smart_provisional_title("   ");
    assert_eq!(title5, "New Session");
}

#[test]
fn clean_generated_title_handles_leading_newlines_quotes_and_prefix() {
    assert_eq!(
        clean_generated_title("\n\n  Title: \"Claude Quota Spike Investigation\"\nExtra line"),
        "Claude Quota Spike Investigation"
    );
    assert_eq!(
        clean_generated_title("'Fix Model Cache Timeout'"),
        "Fix Model Cache Timeout"
    );
    assert!(is_placeholder_title(Some("Interactive Session")));
    assert!(is_placeholder_title(Some("new session")));
    assert!(!is_placeholder_title(Some("Custom Title")));
    assert!(!is_placeholder_title(None));
}

#[tokio::test]
async fn apply_provisional_title_publishes_session_renamed_for_placeholders() {
    let (state, bus, session_id, _tmp) = titler_test_state();
    let mut rx = bus.subscribe();

    let replaced = apply_provisional_title_if_placeholder(
        &state,
        session_id,
        Some("Interactive Session"),
        "please investigate my 5h claude quota spike",
    );
    assert!(replaced);

    let event = tokio::time::timeout(Duration::from_secs(2), rx.recv())
        .await
        .expect("SessionRenamed arrives")
        .expect("event received");
    match event {
        SystemEvent::SessionRenamed {
            session_id: sid,
            title,
        } => {
            assert_eq!(sid, session_id);
            assert_eq!(title, "Investigate My 5h Claude Quota Spike");
        }
        other => panic!("expected SessionRenamed, got {other:?}"),
    }

    let stored = state
        .db
        .get_session(&session_id)
        .expect("db read")
        .expect("session exists");
    assert_eq!(
        stored.title.as_deref(),
        Some("Investigate My 5h Claude Quota Spike")
    );
}

#[tokio::test]
async fn native_auto_title_resolves_discovered_provider_and_strips_prefix_and_effort() {
    use axum::{Json, Router, routing::post};

    let seen_models: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
    let seen_clone = Arc::clone(&seen_models);

    let app = Router::new().route(
        "/v1/chat/completions",
        post(move |Json(body): Json<serde_json::Value>| {
            let seen = Arc::clone(&seen_clone);
            async move {
                if let Some(m) = body.get("model").and_then(|v| v.as_str()) {
                    seen.lock().expect("lock").push(m.to_string());
                }
                let sse = concat!(
                    "data: {\"id\":\"1\",\"choices\":[{\"delta\":{\"content\":\"\\nClaude Quota Audit\"}}]}\n\n",
                    "data: [DONE]\n\n"
                );
                ([("content-type", "text/event-stream")], sse)
            }
        }),
    );

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind");
    let addr = listener.local_addr().expect("addr");
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });

    let (state, bus, session_id, _tmp) = titler_test_state();
    state.discovered_models.write().expect("lock").insert(
        "opencode-go/deepseek-v4.1-flash".to_string(),
        DiscoveredModel {
            id: "opencode-go/deepseek-v4.1-flash".to_string(),
            name: "DeepSeek V4.1 Flash".to_string(),
            base_url: format!("http://{addr}/v1"),
            api_key: Some("test-key".to_string()),
            headers: BTreeMap::new(),
            context_window_tokens: Some(128_000),
            reasoning: true,
            reasoning_efforts: vec!["high".to_string()],
            vision: None,
        },
    );

    let mut rx = bus.subscribe();
    spawn_auto_title_task(
        state.clone(),
        session_id,
        "my 5h claude quota disappeared where did it go".to_string(),
        Some("opencode-go/deepseek-v4.1-flash#high".to_string()),
    );

    let renamed = tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            if let Ok(SystemEvent::SessionRenamed {
                session_id: sid,
                title,
            }) = rx.recv().await
                && sid == session_id
            {
                return title;
            }
        }
    })
    .await
    .expect("LLM SessionRenamed arrives");

    assert_eq!(renamed, "Claude Quota Audit");
    assert_eq!(
        *seen_models.lock().expect("lock"),
        vec!["deepseek-v4.1-flash".to_string()]
    );
}

#[tokio::test]
async fn native_dispatch_updates_title_before_long_turn_completes() {
    struct BlockingTurnProvider {
        turn_started: Arc<Notify>,
        release_turn: Arc<Notify>,
    }

    #[async_trait]
    impl LlmProvider for BlockingTurnProvider {
        fn provider_name(&self) -> &'static str {
            "blocking-turn"
        }

        async fn stream(&self, req: &CompletionRequest) -> Result<BoxStreamChunk, ProviderError> {
            let is_titling = req
                .messages
                .iter()
                .any(|m| m.content.starts_with("Generate a concise 3 to 5 word title"));
            if is_titling {
                return Ok(Box::pin(iter(vec![
                    Ok(StreamChunk::Content("Live Native Title".to_string())),
                    Ok(StreamChunk::Done(None)),
                ])) as BoxStreamChunk);
            }
            self.turn_started.notify_one();
            self.release_turn.notified().await;
            Ok(Box::pin(iter(vec![
                Ok(StreamChunk::Content("done".to_string())),
                Ok(StreamChunk::Done(None)),
            ])) as BoxStreamChunk)
        }
    }

    let (mut state, bus, session_id, _tmp) = titler_test_state();
    let turn_started = Arc::new(Notify::new());
    let release_turn = Arc::new(Notify::new());
    state.provider = Some(Arc::new(BlockingTurnProvider {
        turn_started: Arc::clone(&turn_started),
        release_turn: Arc::clone(&release_turn),
    }));

    let mut rx = bus.subscribe();
    let dispatch_handle = tokio::spawn(crate::dispatch::dispatch_turn(
        state.clone(),
        session_id,
        "my 5h claude quota has been used".to_string(),
        None,
    ));

    // Wait for the native turn to enter provider.stream (and block there).
    tokio::time::timeout(Duration::from_secs(5), turn_started.notified())
        .await
        .expect("native turn started");

    // Both provisional and LLM SessionRenamed events must arrive while the turn
    // is STILL blocked in flight.
    let mut titles = Vec::new();
    let got_llm_title = tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            if let Ok(SystemEvent::SessionRenamed {
                session_id: sid,
                title,
            }) = rx.recv().await
                && sid == session_id
            {
                titles.push(title.clone());
                if title == "Live Native Title" {
                    return true;
                }
            }
        }
    })
    .await
    .unwrap_or(false);

    assert!(
        got_llm_title,
        "expected Live Native Title while turn is still running, saw: {titles:?}"
    );
    assert!(
        titles.len() >= 2,
        "expected provisional rename followed by LLM rename, saw: {titles:?}"
    );

    release_turn.notify_one();
    dispatch_handle.await.expect("dispatch completes");
}

#[tokio::test]
async fn auto_title_does_not_clobber_manual_user_rename() {
    struct DelayedTitleProvider {
        started: Arc<Notify>,
        release: Arc<Notify>,
    }

    #[async_trait]
    impl LlmProvider for DelayedTitleProvider {
        fn provider_name(&self) -> &'static str {
            "delayed-title"
        }

        async fn stream(&self, _req: &CompletionRequest) -> Result<BoxStreamChunk, ProviderError> {
            self.started.notify_one();
            self.release.notified().await;
            Ok(Box::pin(iter(vec![
                Ok(StreamChunk::Content("Auto Generated Title".to_string())),
                Ok(StreamChunk::Done(None)),
            ])) as BoxStreamChunk)
        }
    }

    let (mut state, _bus, session_id, _tmp) = titler_test_state();
    let started = Arc::new(Notify::new());
    let release = Arc::new(Notify::new());
    state.provider = Some(Arc::new(DelayedTitleProvider {
        started: Arc::clone(&started),
        release: Arc::clone(&release),
    }));

    spawn_auto_title_task(
        state.clone(),
        session_id,
        "investigate quota usage".to_string(),
        Some("wirellm/main".to_string()),
    );

    tokio::time::timeout(Duration::from_secs(5), started.notified())
        .await
        .expect("titler started");

    // User manually renames the session while auto-titling is in flight.
    state
        .db
        .update_session_title(&session_id, Some("User Chosen Name".to_string()))
        .expect("manual rename");
    release.notify_one();
    tokio::time::sleep(Duration::from_millis(100)).await;

    let stored = state
        .db
        .get_session(&session_id)
        .expect("db read")
        .expect("session exists");
    assert_eq!(stored.title.as_deref(), Some("User Chosen Name"));
}

#[test]
fn workspace_sessions_start_with_a_title_the_titler_replaces() {
    assert!(is_placeholder_title(Some(
        crate::routes_workspaces::PLACEHOLDER_SESSION_TITLE
    )));
}
