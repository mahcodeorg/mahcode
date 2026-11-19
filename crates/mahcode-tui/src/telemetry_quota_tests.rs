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
fn quota_section_lines_renders_groups_bars_and_labels() {
    let display = QuotaDisplay {
        provider_label: "Antigravity".into(),
        stale: false,
        error: None,
        groups: vec![
            QuotaGroupDisplay {
                display_name: "Gemini Models".into(),
                buckets: vec![
                    QuotaBucketDisplay {
                        label: "Weekly".into(),
                        used_percent: 20,
                        reset_in: Some("5d 14h".into()),
                    },
                    QuotaBucketDisplay {
                        label: "5-hour".into(),
                        used_percent: 26,
                        reset_in: Some("3h 38m".into()),
                    },
                ],
            },
            QuotaGroupDisplay {
                display_name: "Claude and GPT Models".into(),
                buckets: vec![QuotaBucketDisplay {
                    label: "Weekly".into(),
                    used_percent: 90,
                    reset_in: Some("5d 15h".into()),
                }],
            },
        ],
    };
    let lines = quota_section_lines(&display, &TuiTheme::dark(), 38);
    let text: Vec<String> = lines.iter().map(|l| l.to_string()).collect();
    let joined = text.join("\n");
    assert!(joined.contains("▼ Quota · Antigravity"));
    assert!(joined.contains("GEMINI MODELS"));
    assert!(joined.contains("CLAUDE AND GPT MODELS"));
    assert!(joined.contains("Weekly: 20% used · 5d 14h"));
    assert!(joined.contains("5-hour: 26% used · 3h 38m"));
    assert!(joined.contains("Weekly: 90% used · 5d 15h"));
    assert!(joined.contains("█"));
    assert!(joined.contains("░"));
}
