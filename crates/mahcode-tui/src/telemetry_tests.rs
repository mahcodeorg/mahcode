//! Unit tests for the telemetry side-panel readout.
//! Tests live in this sibling file per the project's mandatory test-separation
//! rule: never at the bottom of `telemetry.rs`.

use super::*;

use ratatui::style::{Modifier, Style};
use std::env;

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
    assert_eq!(format_tokens(187_932), "187,932");
    assert_eq!(format_tokens(1_234_567), "1,234,567");
}

#[test]
fn estimated_spend_matches_open_code_formula() {
    // (input * 3 + output * 15) / 1,000,000 dollars.
    let usage = TokenUsage {
        input_tokens: 1_000_000,
        output_tokens: 1_000_000,
        ..Default::default()
    };
    assert!((estimated_spend(&usage) - 18.0).abs() < f64::EPSILON);

    let usage = TokenUsage {
        input_tokens: 64_000,
        output_tokens: 0,
        ..Default::default()
    };
    assert!((estimated_spend(&usage) - 0.192).abs() < f64::EPSILON);

    let usage = TokenUsage::default();
    assert_eq!(estimated_spend(&usage), 0.0);
}

#[test]
fn telemetry_lines_renders_session_title() {
    let theme = TuiTheme::dark();
    let lines = telemetry_lines(
        "Interactive Session",
        &TokenUsage::default(),
        "/Users/nc/work/mahcode",
        &theme,
        80,
        None,
    );
    let text = all_span_text(&lines);

    assert!(text.contains("Interactive Session"));
    // Title: bold text-primary (white).
    assert!(lines.iter().any(|line| {
        line.spans.iter().any(|span| {
            span.content == "Interactive Session"
                && span.style
                    == Style::default()
                        .fg(theme.text_primary)
                        .add_modifier(Modifier::BOLD)
        })
    }));
    // Empty row below the title.
    assert_eq!(lines[1], Line::from(""));
}

#[test]
fn telemetry_lines_renders_context_section() {
    let theme = TuiTheme::dark();
    let usage = TokenUsage {
        input_tokens: 64_000,
        output_tokens: 0,
        ..Default::default()
    };
    // Session usage remains cumulative even when a model context size is known.
    let lines = telemetry_lines(
        "Interactive Session",
        &usage,
        "/tmp/proj",
        &theme,
        80,
        Some("gpt-4o"),
    );
    let text = all_span_text(&lines);

    assert!(text.contains("Session usage"));
    // Session usage header: cyan bold.
    assert!(lines.iter().any(|line| {
        line.spans.iter().any(|span| {
            span.content == "Session usage"
                && span.style
                    == Style::default()
                        .fg(theme.accent)
                        .add_modifier(Modifier::BOLD)
        })
    }));
    assert!(text.contains("64,000 cumulative tokens"));
    assert!(!text.contains("% used"));
    assert!(text.contains("$0.19 spent"));

    // When model context limit cannot be detected, token count is displayed without percentage.
    let lines_unknown = telemetry_lines(
        "Interactive Session",
        &usage,
        "/tmp/proj",
        &theme,
        80,
        Some("custom-unknown-model"),
    );
    let text_unknown = all_span_text(&lines_unknown);
    assert!(text_unknown.contains("64,000 cumulative tokens"));
    assert!(!text_unknown.contains("% used"));
    assert!(text_unknown.contains("$0.19 spent"));
}

#[test]
fn telemetry_lines_renders_zero_usage() {
    let theme = TuiTheme::dark();
    let lines = telemetry_lines(
        "Session",
        &TokenUsage::default(),
        "/tmp/proj",
        &theme,
        80,
        Some("main"),
    );
    let text = all_span_text(&lines);

    assert!(text.contains("0 cumulative tokens"));
    assert!(!text.contains("% used"));
    assert!(text.contains("$0.00 spent"));
}

#[test]
fn telemetry_lines_renders_overseer_and_mcp_sections() {
    let theme = TuiTheme::dark();
    let lines = telemetry_lines(
        "Interactive Session",
        &TokenUsage::default(),
        "/tmp/proj",
        &theme,
        80,
        None,
    );
    let text = all_span_text(&lines);

    // Two distinct sections with an empty line between them.
    assert!(text.contains("▼ Overseer"));
    assert!(text.contains("▼ MCP & Tools"));
    assert!(!text.contains("▼ Overseer & MCP"));

    let overseer_idx = lines
        .iter()
        .position(|line| line.spans.iter().any(|span| span.content == "▼ Overseer"))
        .expect("▼ Overseer section header present");
    let mcp_idx = lines
        .iter()
        .position(|line| {
            line.spans
                .iter()
                .any(|span| span.content == "▼ MCP & Tools")
        })
        .expect("▼ MCP & Tools section header present");
    assert!(overseer_idx < mcp_idx);
    // An empty line separates the sections.
    assert_eq!(lines[overseer_idx + 4], Line::from(""));

    // Each row: colored dot, name padded to STATUS_NAME_WIDTH, colored status.
    let find_row = |name: &str| {
        lines
            .iter()
            .find(|line| line.spans.iter().any(|span| span.content.trim() == name))
    };

    // Overseer processes are idle/gray by default.
    let watcher = find_row("watcher").expect("watcher row present");
    assert!(
        watcher
            .spans
            .iter()
            .any(|span| { span.content == "● " && span.style.fg == Some(theme.text_muted) })
    );
    assert!(watcher.spans.iter().any(|span| {
        span.content.starts_with("watcher") && span.style.fg == Some(theme.text_muted)
    }));
    assert!(
        watcher
            .spans
            .iter()
            .any(|span| { span.content == "Idle" && span.style.fg == Some(theme.text_muted) })
    );

    let onstop = find_row("onstop").expect("onstop row present");
    assert!(
        onstop
            .spans
            .iter()
            .any(|span| { span.content == "Idle" && span.style.fg == Some(theme.text_muted) })
    );

    let compact = find_row("compact").expect("compact row present");
    assert!(
        compact
            .spans
            .iter()
            .any(|span| { span.content == "● " && span.style.fg == Some(theme.text_muted) })
    );
    assert!(
        compact
            .spans
            .iter()
            .any(|span| { span.content == "Idle" && span.style.fg == Some(theme.text_muted) })
    );

    // The gateway lives in the MCP section and is connected/green.
    let gateway = find_row("wirellm-gateway").expect("wirellm-gateway row present");
    assert!(
        gateway
            .spans
            .iter()
            .any(|span| { span.content == "● " && span.style.fg == Some(theme.success) })
    );
    assert!(
        gateway
            .spans
            .iter()
            .any(|span| { span.content == "Connected" && span.style.fg == Some(theme.success) })
    );
    // The gateway row sits in the MCP section, after the separator.
    let gateway_position = lines
        .iter()
        .position(|line| line == gateway)
        .expect("gateway row found");
    assert!(gateway_position > mcp_idx);

    assert!(text.contains("● watcher"));
    assert!(text.contains("● onstop"));
    assert!(text.contains("● compact"));
    assert!(text.contains("● wirellm-gateway"));
    assert!(!text.contains("Active"));
    assert!(text.contains("Idle"));
    assert!(text.contains("Connected"));
}

#[test]
fn telemetry_lines_shortens_home_directory() {
    let theme = TuiTheme::dark();
    let home = env::var("HOME").unwrap_or_default();
    let cwd = if home.is_empty() {
        "/tmp/work/mahcode".to_string()
    } else {
        format!("{home}/work/mahcode")
    };
    let expected = if home.is_empty() {
        "/tmp/work/mahcode".to_string()
    } else {
        "~/work/mahcode".to_string()
    };

    let lines = telemetry_lines("Session", &TokenUsage::default(), &cwd, &theme, 80, None);
    let text = all_span_text(&lines);
    assert!(text.contains(&expected));
}

#[test]
fn telemetry_lines_ends_with_project_directory() {
    let theme = TuiTheme::dark();
    let lines = telemetry_lines(
        "Session",
        &TokenUsage::default(),
        "/tmp/work/mahcode",
        &theme,
        80,
        None,
    );
    assert_eq!(
        lines.last(),
        Some(&Line::from(Span::styled(
            "/tmp/work/mahcode",
            Style::default().fg(theme.text_muted)
        )))
    );
}
