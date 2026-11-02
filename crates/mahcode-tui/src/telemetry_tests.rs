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
fn telemetry_lines_renders_session_title() {
    let theme = TuiTheme::dark();
    let lines = telemetry_lines(
        "Interactive Session",
        &TokenUsage::default(),
        "/Users/nc/work/mahcode",
        &theme,
        80,
        ContextWindowInfo::default(),
        &[],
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
    // Cumulative session usage is separate from current prompt occupancy.
    let lines = telemetry_lines(
        "Interactive Session",
        &usage,
        "/tmp/proj",
        &theme,
        80,
        ContextWindowInfo {
            current_prompt_tokens: Some(64_000),
            model_context_window: Some(128_000),
        },
        &[],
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
    assert!(text.contains("Current prompt context"));
    assert!(text.contains("64,000 / 128,000 tokens (50.0%)"));
    assert!(!text.contains("spent"));

    // If provider metadata omits the limit, occupancy uses the 1M fallback.
    let lines_unknown = telemetry_lines(
        "Interactive Session",
        &usage,
        "/tmp/proj",
        &theme,
        80,
        ContextWindowInfo {
            current_prompt_tokens: Some(64_000),
            model_context_window: None,
        },
        &[],
    );
    let text_unknown = all_span_text(&lines_unknown);
    assert!(text_unknown.contains("64,000 cumulative tokens"));
    assert!(text_unknown.contains("64,000 / 1,000,000 tokens (6.4%)"));
    assert!(!text_unknown.contains("spent"));
}

#[test]
fn telemetry_context_occupancy_wraps_within_a_28_column_drawer() {
    let lines = telemetry_lines(
        "Session",
        &TokenUsage::default(),
        "/tmp/proj",
        &TuiTheme::dark(),
        28,
        ContextWindowInfo {
            current_prompt_tokens: Some(2_141_629),
            model_context_window: None,
        },
        &[],
    );
    let context_start = lines
        .iter()
        .position(|line| {
            line.spans
                .iter()
                .any(|span| span.content == "Current prompt context")
        })
        .unwrap();
    let usage_start = lines
        .iter()
        .position(|line| {
            line.spans
                .iter()
                .any(|span| span.content == "Session usage")
        })
        .unwrap();
    let occupancy_lines = &lines[context_start + 1..usage_start];
    let rendered = occupancy_lines
        .iter()
        .map(|line| {
            line.spans
                .iter()
                .map(|span| span.content.as_ref())
                .collect::<String>()
        })
        .collect::<Vec<_>>();

    assert!(rendered.iter().all(|line| line.chars().count() <= 28));
    assert!(rendered.iter().any(|line| line.contains("2,141,629")));
    assert!(rendered.iter().any(|line| line.contains("1,000,000")));
    assert!(rendered.iter().any(|line| line.contains("214.1%")));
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
        ContextWindowInfo {
            current_prompt_tokens: Some(0),
            model_context_window: None,
        },
        &[],
    );
    let text = all_span_text(&lines);

    assert!(text.contains("0 cumulative tokens"));
    assert!(text.contains("0 / 1,000,000 tokens (0.0%)"));
    assert!(!text.contains("spent"));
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
        ContextWindowInfo::default(),
        &[McpStatusRow::new("wirellm-gateway", "Connected", true)],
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

    let lines = telemetry_lines(
        "Session",
        &TokenUsage::default(),
        &cwd,
        &theme,
        80,
        ContextWindowInfo::default(),
        &[],
    );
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
        ContextWindowInfo::default(),
        &[],
    );
    assert_eq!(
        lines.last(),
        Some(&Line::from(Span::styled(
            "/tmp/work/mahcode",
            Style::default().fg(theme.text_muted)
        )))
    );
}

#[test]
fn telemetry_lines_renders_empty_and_blocked_mcp_rows() {
    let theme = TuiTheme::dark();

    // When empty, renders (no servers) with None in gray.
    let empty_lines = telemetry_lines(
        "Session",
        &TokenUsage::default(),
        "/tmp/proj",
        &theme,
        80,
        ContextWindowInfo::default(),
        &[],
    );
    let empty_text = all_span_text(&empty_lines);
    assert!(empty_text.contains("(no servers)"));
    assert!(empty_text.contains("None"));
    let empty_row = empty_lines
        .iter()
        .find(|line| line.spans.iter().any(|span| span.content.trim() == "(no servers)"))
        .expect("(no servers) row found");
    assert!(
        empty_row
            .spans
            .iter()
            .any(|span| span.content == "● " && span.style.fg == Some(theme.text_muted))
    );

    // Blocked server renders in warning color (yellow).
    let blocked_lines = telemetry_lines(
        "Session",
        &TokenUsage::default(),
        "/tmp/proj",
        &theme,
        80,
        ContextWindowInfo::default(),
        &[
            McpStatusRow::new("untrusted-srv", "blocked until trusted", false),
            McpStatusRow::new("disabled-srv", "disabled", false),
        ],
    );
    let blocked_row = blocked_lines
        .iter()
        .find(|line| line.spans.iter().any(|span| span.content.trim() == "untrusted-srv"))
        .expect("untrusted-srv row found");
    assert!(
        blocked_row
            .spans
            .iter()
            .any(|span| span.content == "● " && span.style.fg == Some(theme.warning))
    );
    assert!(
        blocked_row
            .spans
            .iter()
            .any(|span| span.content == "blocked until trusted" && span.style.fg == Some(theme.warning))
    );

    // Disabled server renders in muted gray.
    let disabled_row = blocked_lines
        .iter()
        .find(|line| line.spans.iter().any(|span| span.content.trim() == "disabled-srv"))
        .expect("disabled-srv row found");
    assert!(
        disabled_row
            .spans
            .iter()
            .any(|span| span.content == "● " && span.style.fg == Some(theme.text_muted))
    );
}
