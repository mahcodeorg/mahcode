//! Per-model image input capability for the daemon's model catalog.
//!
//! Priority: `vision = true|false` on the model's `[models."<id>"]` config
//! entry, then catalog metadata (discovered model, models.dev registry), then
//! the provider family heuristic, which answers `false` for unknown models.

use crate::routes::{AppState, strip_model_effort_suffix};

impl AppState {
    /// Whether `id` (with or without an effort suffix) accepts image input.
    pub fn model_supports_images(&self, id: &str) -> bool {
        let base_id = strip_model_effort_suffix(id);
        let override_value = self
            .models
            .get(id)
            .or_else(|| self.models.get(base_id))
            .and_then(|model| model.vision);
        let catalog_value = self
            .discovered_model(id)
            .and_then(|model| model.vision)
            .or_else(|| {
                mahcode_provider::model_registry::lookup_model_metadata(base_id)
                    .and_then(|meta| meta.vision)
            });
        mahcode_provider::resolve_vision(base_id, override_value, catalog_value)
    }
}

/// Resolver handed to subagent tools so each child model gets its own answer.
pub(crate) fn vision_resolver(state: &AppState) -> impl Fn(&str) -> bool + Send + Sync + 'static {
    let state = state.clone();
    move |model_id| state.model_supports_images(model_id)
}
