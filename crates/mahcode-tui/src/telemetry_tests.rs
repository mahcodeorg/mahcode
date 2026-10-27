//! Unit tests for the telemetry side-panel readout.
//! Tests live in this sibling file per the project's mandatory test-separation
//! rule: never at the bottom of `telemetry.rs`.

use super::*;

fn all_span_text(lines: &[Line<'static>]) -> String {
    lines
        .iter()
        .flat_map(|line| {
            line.spans
                .iter()
                .map(|span| span.content.as_ref().to_string())
        })
        .collect()
}

#[test]
fn format_tokens_inserts_thousands_separators() {
    assert_eq!(format_tokens(0), "0");
    assert_eq!(format_tokens(7), "7");
    assert_eq!(format_tokens(999), "999");
    assert_eq!(format_tokens(1_000), "1,000");
    assert_eq!(format_tokens(8_000), "8,000");
    assert_eq!(format_tokens(128_000), "128,000");
    assert_eq!(format_tokens(1_234_567), "1,234,567");
}

#[test]
fn telemetry_lines_renders_context_window_gauge() {
    let theme = TuiTheme::dark();
    let usage = TokenUsage {
        input_tokens: 5_000,
        output_tokens: 3_000,
        reasoning_tokens: 1_000,
        cache_read_tokens: 400,
        cache_write_tokens: 100,
    };
    let lines = telemetry_lines(&usage, &Some("claude".to_string()), 2, &theme, 80);
    let text = all_span_text(&lines);

    // total() is input + output = 8,000; / 128,000 limit = 6%.
    assert!(text.contains("Context Window"));
    assert!(text.contains("8,000 / 128,000 (6%)"));
    // The gauge bar draws filled cells in the accent color.
    assert!(text.contains('█'));
    assert!(lines.iter().any(|line| {
        line.spans.iter().any(|span| {
            span.style.fg == Some(theme.accent) && span.content.contains('█')
        })
    }));
}

#[test]
fn telemetry_lines_renders_token_breakdown() {
    let theme = TuiTheme::dark();
    let usage = TokenUsage {
        input_tokens: 5_000,
        output_tokens: 3_000,
        reasoning_tokens: 1_000,
        cache_read_tokens: 400,
        cache_write_tokens: 100,
    };
    let lines = telemetry_lines(&usage, &None, 0, &theme, 80);
    let text = all_span_text(&lines);

    assert!(text.contains("Token Breakdown"));
    assert!(text.contains("Input tokens:     5,000"));
    assert!(text.contains("Output tokens:    3,000"));
    assert!(text.contains("Reasoning tokens: 1,000"));
    assert!(text.contains("Cache read:       400"));
    assert!(text.contains("Cache write:      100"));
}

#[test]
fn telemetry_lines_renders_model_provider_and_subagents() {
    let theme = TuiTheme::dark();
    let usage = TokenUsage::default();
    let lines =
        telemetry_lines(&usage, &Some("claude-3-7-sonnet".to_string()), 3, &theme, 80);
    let text = all_span_text(&lines);

    assert!(text.contains("Active Model: claude-3-7-sonnet"));
    assert!(text.contains("Provider: —"));
    assert!(text.contains("Active Subagents: 3"));

    // Zero usage renders a 0% context window and an empty gauge.
    assert!(text.contains("0 / 128,000 (0%)"));
}
