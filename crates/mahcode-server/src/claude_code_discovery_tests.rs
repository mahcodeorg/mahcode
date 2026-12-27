use super::*;

fn entry(value: &str, resolved: &str, display: &str, efforts: &[&str]) -> ClaudeModelEntry {
    ClaudeModelEntry {
        value: value.into(),
        resolved_model: Some(resolved.into()),
        display_name: display.into(),
        description: None,
        supports_effort: !efforts.is_empty(),
        supported_effort_levels: efforts.iter().map(|e| e.to_string()).collect(),
    }
}

#[test]
fn fallback_catalog_lists_aliases_then_pinned() {
    let models = claude_code_models();
    let ids: Vec<&str> = models.iter().map(|m| m.id.as_str()).collect();
    assert_eq!(
        &ids[..5],
        ["claude-code/default", "claude-code/opus", "claude-code/sonnet", "claude-code/fable", "claude-code/haiku"]
    );
    assert!(ids.contains(&"claude-code/claude-haiku-4-5-20251001"));
    assert!(!ids.contains(&"claude-code/claude-opus-5-5"));
    let unique: std::collections::BTreeSet<_> = ids.iter().collect();
    assert_eq!(unique.len(), ids.len(), "duplicate catalog ids");
    assert!(models.iter().all(|m| m.base_url == "cli://claude"));
    assert!(models.iter().skip(1).all(|m| m.reasoning_efforts.len() == 5));
    assert!(models[0].reasoning_efforts.is_empty());
}

#[test]
fn live_entries_map_ids_names_and_efforts() {
    let entries = vec![
        entry("default", "claude-opus-5-5", "Default (recommended)", &["low", "max"]),
        entry("opus", "claude-opus-5-5", "Opus 5.5", &["low", "max"]),
        entry("claude-haiku-4-5-20251001", "claude-haiku-4-5-20251001", "Haiku 4.5", &[]),
    ];
    let models = claude_code_models_from(&entries);
    assert_eq!(models[0].id, "claude-code/default");
    assert_eq!(models[0].name, "Claude Code · Default (Opus 5.5)");
    assert_eq!(models[1].name, "Claude Code · Opus 5.5");
    assert!(models[1].reasoning);
    assert_eq!(models[1].reasoning_efforts, ["low", "max"]);
    assert_eq!(models[2].id, "claude-code/claude-haiku-4-5-20251001");
    assert!(!models[2].reasoning);
    assert!(models[2].reasoning_efforts.is_empty());
    assert_eq!(models[2].context_window_tokens, Some(200_000));
}

#[test]
fn default_without_matching_alias_uses_plain_name() {
    let entries = vec![entry("default", "claude-x", "Default", &[])];
    assert_eq!(claude_code_models_from(&entries)[0].name, "Claude Code (Default)");
}

#[test]
fn live_entries_append_older_pinned_versions() {
    let entries = vec![
        entry("opus", "claude-opus-5-5", "Opus 5.5", &["low", "max"]),
        entry("claude-opus-4-8", "claude-opus-4-8", "Opus 4.8", &["low"]),
    ];
    let models = claude_code_models_from(&entries);
    let ids: Vec<&str> = models.iter().map(|m| m.id.as_str()).collect();
    assert_eq!(ids[..2], ["claude-code/opus", "claude-code/claude-opus-4-8"]);
    assert!(ids.contains(&"claude-code/claude-opus-4-7"));
    assert!(ids.contains(&"claude-code/claude-opus-5"));
    let unique: std::collections::BTreeSet<_> = ids.iter().collect();
    assert_eq!(unique.len(), ids.len(), "duplicate catalog ids");
    // Live efforts win over the pinned fallback for entries the CLI reports.
    assert_eq!(models[1].reasoning_efforts, ["low"]);
}

#[test]
fn live_entries_pick_versioned_name_from_description_when_display_name_is_bare() {
    let mut default_entry = entry("default", "claude-sonnet-5-6", "Default (recommended)", &["low"]);
    default_entry.description = Some("Sonnet 5.6 · Most efficient for simpler tasks".into());
    let mut sonnet = entry("sonnet", "claude-sonnet-5-6", "Sonnet", &["low"]);
    sonnet.description = Some("Sonnet 5.6 · Most efficient for simpler tasks".into());
    let mut opus = entry("opus", "claude-opus-5-6", "Opus", &["low", "max"]);
    opus.description = Some("Opus 5.6 · For complex work and everyday tasks".into());

    let models = claude_code_models_from(&[default_entry, sonnet, opus]);
    assert_eq!(models[0].name, "Claude Code · Default (Sonnet 5.6)");
    assert_eq!(models[1].name, "Claude Code · Sonnet 5.6");
    assert_eq!(models[2].name, "Claude Code · Opus 5.6");
}
