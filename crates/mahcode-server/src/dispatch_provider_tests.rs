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
        permission_service: Arc::new(crate::PermissionCoordinator::new()),
        provider: None,
        wirellm_url: None,
        wirellm_key: None,
        models: Default::default(),
        discovered_models: Arc::default(),
        default_model: None,
        max_provider_retries: 3,
        event_bus: bus.clone(),
        web_provider: Arc::new(crate::web_provider::WebProvider::unavailable_for_tests()),
    };
    (state, bus)
}

#[test]
fn antigravity_model_resolves_to_antigravity_provider() {
    let (state, _bus) = test_state();
    let provider = resolve_provider_for_model(&state, "antigravity/gemini-4-argon-low");
    assert_eq!(provider.provider_name(), "antigravity");

    let provider2 = resolve_provider_for_model(&state, "antigravity/claude-sonnet-5-5-high");
    assert_eq!(provider2.provider_name(), "antigravity");
}

#[test]
fn antigravity_prefix_precedes_state_injected_provider() {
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

    let provider = resolve_provider_for_model(&state, "antigravity/claude-opus-5-5-medium");
    assert_eq!(provider.provider_name(), "antigravity");

    let dummy_provider = resolve_provider_for_model(&state, "some-other-model");
    assert_eq!(dummy_provider.provider_name(), "dummy");
}
