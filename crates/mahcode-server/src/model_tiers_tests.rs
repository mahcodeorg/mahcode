use super::*;

fn model(id: &str, status: &str) -> ModelInfo {
    ModelInfo {
        id: id.into(),
        provider: id.split_once('/').map_or("", |(p, _)| p).into(),
        name: id.into(),
        status: status.into(),
        is_active: false,
        context_window_tokens: None,
        reasoning: false,
        reasoning_efforts: Vec::new(),
        vision: false,
        secondary: false,
    }
}

fn secondary_ids(ids: &[&str]) -> Vec<String> {
    let mut models: Vec<ModelInfo> = ids.iter().map(|id| model(id, "discovered")).collect();
    mark_secondary(&mut models);
    models
        .into_iter()
        .filter(|m| m.secondary)
        .map(|m| m.id)
        .collect()
}

#[test]
fn claude_code_aliases_primary_pinned_secondary() {
    let got = secondary_ids(&[
        "claude-code/default",
        "claude-code/opus",
        "claude-code/sonnet:high",
        "claude-code/fable#max",
        "claude-code/haiku",
        "claude-code/claude-opus-4-8",
        "claude-code/claude-opus-5-5:high",
    ]);
    assert_eq!(
        got,
        vec!["claude-code/claude-opus-4-8", "claude-code/claude-opus-5-5:high"]
    );
}

#[test]
fn configured_never_secondary() {
    let mut models = vec![
        model("claude-code/claude-opus-4-8", "configured"),
        model("x/glm-5.1-flash", "configured"),
        model("x/glm-5.3-flash", "discovered"),
    ];
    mark_secondary(&mut models);
    assert!(models.iter().all(|m| !m.secondary));
}

#[test]
fn latest_version_wins_within_family() {
    let got = secondary_ids(&[
        "opencode-go/claude-haiku-4-5",
        "opencode-go/claude-haiku-5-5",
        "x/glm-5.1-flash",
        "x/glm-5.3-flash",
        "x/glm-5-flash",
        "x/gpt-4",
        "x/gpt-4.1",
    ]);
    assert_eq!(
        got,
        vec!["opencode-go/claude-haiku-4-5", "x/glm-5.1-flash", "x/glm-5-flash", "x/gpt-4"]
    );
}

#[test]
fn date_snapshot_ignored() {
    let got = secondary_ids(&["x/claude-sonnet-4-5-20250929", "x/claude-sonnet-4-5"]);
    assert!(got.is_empty());
    let got = secondary_ids(&["x/claude-sonnet-4-5-20250929", "x/claude-sonnet-4-6"]);
    assert_eq!(got, vec!["x/claude-sonnet-4-5-20250929"]);
}

#[test]
fn differing_family_tokens_are_separate() {
    let got = secondary_ids(&[
        "x/gpt-5.1-codex",
        "x/gpt-5.2",
        "antigravity/gemini-3-pro-high",
        "antigravity/gemini-2-pro-low",
        "x/gpt-4o",
    ]);
    assert!(got.is_empty());
}

#[test]
fn no_version_is_primary() {
    let got = secondary_ids(&["wirellm/main", "x/kimi", "x/kimi-2"]);
    assert!(got.is_empty());
}

#[test]
fn effort_suffix_stripped_for_generic() {
    let got = secondary_ids(&["x/glm-5.1:high", "x/glm-5.3#low"]);
    assert_eq!(got, vec!["x/glm-5.1:high"]);
}

#[test]
fn providers_judged_separately() {
    let got = secondary_ids(&["a/glm-4.6", "b/glm-5.1", "b/glm-4.6"]);
    assert_eq!(got, vec!["b/glm-4.6"]);
}
