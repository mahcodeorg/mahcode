use super::*;

fn entry(slug: &str, index: Option<f64>) -> ModelStatEntry {
    ModelStatEntry {
        slug: slug.to_owned(),
        name: slug.to_owned(),
        intelligence_index: index,
        ..Default::default()
    }
}

#[test]
fn normalizes_provider_prefixes_dots_and_effort_suffixes() {
    assert_eq!(
        normalize_slug("anthropic/claude-opus-4.6"),
        "claude-opus-4-6"
    );
    assert_eq!(
        normalize_slug("openrouter/anthropic/claude-sonnet-4.5:free"),
        "claude-sonnet-4-5"
    );
    assert_eq!(
        normalize_slug("claude-code/claude-opus-4-6#high"),
        "claude-opus-4-6"
    );
    assert_eq!(normalize_slug("openai/gpt-5.3-codex"), "gpt-5-3-codex");
}

#[test]
fn matches_effort_variant_when_present_else_falls_back_to_base() {
    let stats = vec![
        entry("claude-opus-4-6", Some(50.0)),
        entry("claude-opus-4-6-high", Some(54.0)),
        entry("gpt-5-3-codex", Some(48.0)),
        entry("gpt-5-3-codex-xhigh", Some(56.0)),
    ];

    let high = match_model_stat("claude-code/claude-opus-4.6", Some(Effort::High), &stats).unwrap();
    assert_eq!(high.slug, "claude-opus-4-6-high");

    let med = match_model_stat("anthropic/claude-opus-4.6", Some(Effort::Medium), &stats).unwrap();
    assert_eq!(med.slug, "claude-opus-4-6");

    let xhigh = match_model_stat("openai/gpt-5.3-codex", Some(Effort::Max), &stats).unwrap();
    assert_eq!(xhigh.slug, "gpt-5-3-codex-xhigh");

    assert!(match_model_stat("unknown/model-x", None, &stats).is_none());
}

#[test]
fn patch_debug_never_leaks_api_key() {
    let patch = ModelStatsSettingsPatch {
        api_key: Some("super-secret-aa-key".to_owned()),
        enabled: Some(true),
        refresh_interval: Some("6h".to_owned()),
    };
    let dbg = format!("{patch:?}");
    assert!(!dbg.contains("super-secret-aa-key"));
    assert!(dbg.contains("[REDACTED]"));
}
