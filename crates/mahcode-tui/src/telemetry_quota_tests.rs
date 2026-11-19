use super::*;

#[test]
fn quota_provider_for_model_detects_supported_providers() {
    assert_eq!(quota_provider_for_model(Some("claude-code/sonnet")), Some("claude"));
    assert_eq!(quota_provider_for_model(Some("antigravity/gemini")), Some("antigravity"));
    assert_eq!(quota_provider_for_model(Some("agy/default")), Some("antigravity"));
    assert_eq!(quota_provider_for_model(Some("opencode-go/glm-5.3")), Some("opencode"));
    assert_eq!(quota_provider_for_model(Some("wirellm/main")), None);
    assert_eq!(quota_provider_for_model(Some("codex/default")), None);
}

#[test]
fn quota_section_lines_renders_bars_and_labels() {
    let display = QuotaDisplay {
        provider_label: "Claude".into(),
        stale: false,
        error: None,
        buckets: vec![
            QuotaBucketDisplay {
                label: "5-hour".into(),
                used_percent: 45,
                reset_in: Some("1h 20m".into()),
            },
            QuotaBucketDisplay {
                label: "Weekly".into(),
                used_percent: 90,
                reset_in: Some("4d 2h".into()),
            },
        ],
    };
    let lines = quota_section_lines(&display, &TuiTheme::dark(), 38);
    let text: Vec<String> = lines.iter().map(|l| l.to_string()).collect();
    let joined = text.join("\n");
    assert!(joined.contains("▼ Quota · Claude"));
    assert!(joined.contains("5-hour: 45% used · 1h 20m"));
    assert!(joined.contains("Weekly: 90% used · 4d 2h"));
    assert!(joined.contains("█"));
    assert!(joined.contains("░"));
}
