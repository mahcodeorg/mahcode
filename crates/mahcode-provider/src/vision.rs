//! Whether a model accepts image input.
//!
//! The answer comes from, in priority order: an explicit user override in
//! the model config, catalog metadata (models.dev `modalities.input`, OpenAI
//! style `capabilities`), and finally [`default_vision_for_model`], a family
//! heuristic that answers `false` for unknown models so screenshots never
//! reach a model that would reject them.

/// Resolve image support from an explicit `override_value`, then
/// `catalog_value`, then the family heuristic for `model_id`.
pub fn resolve_vision(model_id: &str, override_value: Option<bool>, catalog_value: Option<bool>) -> bool {
    override_value
        .or(catalog_value)
        .unwrap_or_else(|| default_vision_for_model(model_id))
}

/// Family heuristic: `true` for model families known to accept images
/// (Claude, GPT-4o/4.1/5.x, o-series, Gemini, Grok 4+/vision, `*-vl`), and
/// `false` for everything else, including unknown identifiers.
pub fn default_vision_for_model(model_id: &str) -> bool {
    let id = model_id.trim().to_ascii_lowercase();
    let id = id.split_once('#').map_or(id.as_str(), |(base, _)| base);
    let mut segments = id.split('/').filter(|segment| !segment.is_empty());
    let Some(slug) = id.rsplit('/').next().filter(|slug| !slug.is_empty()) else {
        return false;
    };
    if segments.any(|segment| matches!(segment, "anthropic" | "claude-code") || segment.starts_with("claude")) {
        return true;
    }
    slug.starts_with("gpt-4o")
        || slug.starts_with("chatgpt-4o")
        || slug.starts_with("gpt-4.1")
        || slug.starts_with("gpt-5")
        || is_vision_o_series(slug)
        || slug.starts_with("gemini")
        || is_vision_grok(slug)
        || slug.contains("-vl")
        || slug.contains("vision")
}

/// OpenAI reasoning models: o1, o3, o4-mini and later accept images; the
/// text-only `o1-mini` / `o3-mini` do not.
fn is_vision_o_series(slug: &str) -> bool {
    let mut chars = slug.chars();
    chars.next() == Some('o')
        && chars.next().is_some_and(|c| c.is_ascii_digit())
        && !slug.starts_with("o1-mini")
        && !slug.starts_with("o3-mini")
}

fn is_vision_grok(slug: &str) -> bool {
    slug.starts_with("grok-4") || slug.starts_with("grok-5")
}
