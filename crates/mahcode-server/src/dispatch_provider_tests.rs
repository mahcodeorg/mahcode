use std::sync::Arc;

use mahcode_core::EventBus;

use crate::dispatch_provider::resolve_provider_for_model;
use crate::routes::AppState;
use crate::{Database, TranscriptManager};

fn test_state() -> (AppState, EventBus) {
    let bus = EventBus::new(64);
    let temp_dir = tempfile::tempdir().expect("tempdir");
    let state = AppState {
        db: Arc::new(Database::open_in_memory().expect("in-memory db")),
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
        models: Default::default(),
        discovered_models: Arc::default(),
        default_model: None,
        max_provider_retries: 3,
        event_bus: bus.clone(),
        relay: Default::default(),
        web_provider: Arc::new(crate::web_provider::WebProvider::unavailable_for_tests()),
        antigravity_quota: crate::antigravity_quota::AntigravityQuotaCache::new(),
        opencode_quota: crate::opencode_quota::OpenCodeQuotaCache::new(),
        processes: crate::process_registry::ProcessRegistry::in_memory_for_tests(),
        terminals: std::sync::Arc::new(crate::terminals::TerminalRegistry::in_memory_for_tests()),
    };
    (state, bus)
}

#[test]
fn discovered_gateway_model_resolves_to_openai_provider() {
    let (state, _bus) = test_state();
    let discovered = mahcode_provider::DiscoveredModel {
        id: "opencode-free/deepseek-v4.1-flash-free".to_string(),
        name: "DeepSeek V4.1 Flash Free".to_string(),
        base_url: "http://127.0.0.1:8765/v1".to_string(),
        api_key: None,
        headers: std::collections::BTreeMap::new(),
        context_window_tokens: Some(200_000),
        reasoning: true,
        reasoning_efforts: vec!["low".to_string(), "high".to_string()],
        vision: None,
    };
    state
        .discovered_models
        .write()
        .unwrap()
        .insert(discovered.id.clone(), discovered);

    let provider = resolve_provider_for_model(&state, "opencode-free/deepseek-v4.1-flash-free");
    assert_eq!(provider.provider_name(), "openai");

    let provider_effort = resolve_provider_for_model(&state, "opencode-free/deepseek-v4.1-flash-free#high");
    assert_eq!(provider_effort.provider_name(), "openai");
}

#[test]
fn discovered_model_precedes_state_injected_provider() {
    let (mut state, _bus) = test_state();
    struct DummyProvider;
    #[async_trait::async_trait]
    impl mahcode_provider::LlmProvider for DummyProvider {
        fn provider_name(&self) -> &'static str {
            "dummy"
        }
        async fn stream(
            &self,
            _req: &mahcode_provider::CompletionRequest,
        ) -> Result<mahcode_provider::BoxStreamChunk, mahcode_provider::ProviderError> {
            Err(mahcode_provider::ProviderError::Other("dummy".into()))
        }
    }

    state.provider = Some(Arc::new(DummyProvider));
    let discovered = mahcode_provider::DiscoveredModel {
        id: "opencode-free/beam-free".to_string(),
        name: "Beam Free".to_string(),
        base_url: "http://127.0.0.1:8765/v1".to_string(),
        api_key: None,
        headers: std::collections::BTreeMap::new(),
        context_window_tokens: Some(1_048_576),
        reasoning: false,
        reasoning_efforts: Vec::new(),
        vision: None,
    };
    state
        .discovered_models
        .write()
        .unwrap()
        .insert(discovered.id.clone(), discovered);

    let provider = resolve_provider_for_model(&state, "opencode-free/beam-free");
    assert_eq!(provider.provider_name(), "openai");

    let dummy_provider = resolve_provider_for_model(&state, "some-other-model");
    assert_eq!(dummy_provider.provider_name(), "dummy");
}

#[test]
fn opencode_go_resolves_to_openai_provider_when_discovered() {
    let (state, _bus) = test_state();
    let discovered = mahcode_provider::DiscoveredModel {
        id: "opencode-go/beam-free".to_string(),
        name: "Beam Free (Go)".to_string(),
        base_url: "https://opencode.ai/inference/openai/v1".to_string(),
        api_key: None,
        headers: std::collections::BTreeMap::new(),
        context_window_tokens: None,
        reasoning: false,
        reasoning_efforts: Vec::new(),
        vision: None,
    };
    state
        .discovered_models
        .write()
        .unwrap()
        .insert("opencode-go/beam-free".to_string(), discovered);

    let provider = resolve_provider_for_model(&state, "opencode-go/beam-free");
    // opencode-go must route to the HTTP OpenAI-compatible provider, not opencode-free!
    assert_eq!(provider.provider_name(), "openai");

    // An unknown opencode-go model not in discovered_models falls back to echo/default
    let fallback_provider = resolve_provider_for_model(&state, "opencode-go/unknown-model");
    assert_eq!(fallback_provider.provider_name(), "echo");
}

#[test]
fn parse_model_and_effort_preserves_kilo_free_suffix() {
    use crate::dispatch_provider::parse_model_and_effort;
    assert_eq!(
        parse_model_and_effort("kilo/nvidia/nemotron-3-ultra-550b-a55b:free"),
        (
            "kilo/nvidia/nemotron-3-ultra-550b-a55b:free".to_string(),
            None
        )
    );
    assert_eq!(
        parse_model_and_effort("kilo/nvidia/nemotron-3-ultra-550b-a55b:free#high"),
        (
            "kilo/nvidia/nemotron-3-ultra-550b-a55b:free".to_string(),
            Some("high".to_string())
        )
    );
}
