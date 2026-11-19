//! Tests for the Codex CLI model catalog.

use super::*;

#[test]
fn lists_visible_models_with_efforts() {
    let cache = r#"{"models":[
        {"slug":"gpt-6-luna","display_name":"GPT-6-Luna","visibility":"list","context_window":272000,
         "supported_reasoning_levels":[{"effort":"low"},{"effort":"high"}]},
        {"slug":"codex-auto-review","display_name":"Codex Auto Review","visibility":"hide","context_window":272000},
        {"slug":"plain","visibility":"list"}
    ]}"#;
    let models = models_from_cache(cache);
    let ids: Vec<&str> = models.iter().map(|m| m.id.as_str()).collect();
    assert_eq!(ids, ["codex/default", "codex/gpt-6-luna", "codex/plain"]);
    assert!(models.iter().all(|m| m.base_url == "cli://codex"));

    let luna = &models[1];
    assert_eq!(luna.name, "Codex · GPT-6-Luna");
    assert_eq!(luna.context_window_tokens, Some(272_000));
    assert_eq!(luna.reasoning_efforts, ["low", "high"]);
    assert!(luna.reasoning);
    assert!(!models[2].reasoning, "no levels means no effort selector");
}

#[test]
fn missing_or_corrupt_cache_keeps_default() {
    for cache in ["", "not json", r#"{"models":null}"#] {
        let models = models_from_cache(cache);
        assert_eq!(models.len(), 1);
        assert_eq!(models[0].id, "codex/default");
    }
}
