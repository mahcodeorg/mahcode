//! Unit tests for the telemetry side-panel readout.
//! Tests live in this sibling file per the project's mandatory test-separation
//! rule: never at the bottom of `telemetry.rs`.

use super::*;

use ratatui::Terminal;
use ratatui::backend::TestBackend;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::Text;
use ratatui::widgets::{Paragraph, Widget};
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

fn panel_data<'a>(
    context_window: ContextWindowInfo,
    compaction_settings: Option<&'a CompactionSettingsInfo>,
) -> TelemetryPanelData<'a> {
    TelemetryPanelData {
        context_window,
        compaction_settings,
        mcp_rows: &[],
        quota: None,
    }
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
    // Blank separator line follows the title before the context section.
    assert!(lines[1].spans.is_empty());
    assert!(lines[2].spans[0].content.starts_with("Session:"));
}

#[test]
fn telemetry_lines_renders_context_section() {
    let theme = TuiTheme::dark();
    let usage = TokenUsage {
        cost_nanos: 0,
        list_cost_nanos: 0,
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

    assert!(text.contains("Session:"));
    // Session usage header: cyan bold.
    assert!(lines.iter().any(|line| {
        line.spans.iter().any(|span| {
            span.content.as_ref().starts_with("Session:")
                && span.style == Style::default().fg(theme.text_muted)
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
                .any(|span| span.content.starts_with("Prompt:") || span.content == "Current prompt context")
        })
        .unwrap();
    let usage_start = lines
        .iter()
        .position(|line| {
            line.spans
                .iter()
                .any(|span| span.content.as_ref().starts_with("Session:"))
        })
        .unwrap();
    let occupancy_lines = &lines[context_start..usage_start];
    let rendered = occupancy_lines
        .iter()
        .map(|line| {
            line.spans
                .iter()
                .map(|span| span.content.as_ref())
                .collect::<String>()
        })
        .collect::<Vec<_>>();

    assert!(
        rendered
            .iter()
            .all(|line| Line::from(line.as_str()).width() <= 28)
    );
    assert!(rendered.iter().any(|line| line.contains("2,141,629")));
    assert!(rendered.iter().any(|line| line.contains("1,000,000")));
    assert!(rendered.iter().any(|line| line.contains("214.1%")));
}

#[test]
fn prompt_heading_is_not_repeated_at_medium_drawer_widths() {
    for width in [35, 42, 55] {
        let lines = telemetry_lines(
            "Session",
            &TokenUsage::default(),
            "/tmp/project",
            &TuiTheme::dark(),
            width,
            ContextWindowInfo {
                current_prompt_tokens: Some(26_495),
                model_context_window: Some(1_000_000),
            },
            &[],
        );
        let prompt_start = lines
            .iter()
            .position(|line| {
                line.spans
                    .iter()
                    .any(|span| span.content == "Current prompt context")
            })
            .expect("prompt heading exists");
        let prompt_value = lines[prompt_start + 1..]
            .iter()
            .take_while(|line| {
                !line
                    .spans
                    .iter()
                    .any(|span| span.content.as_ref().starts_with("Session:"))
            })
            .map(|line| {
                line.spans
                    .iter()
                    .map(|span| span.content.as_ref())
                    .collect::<String>()
            })
            .collect::<String>();
        assert!(prompt_value.contains("26,495 / 1,000,000 tokens"));
        assert!(!prompt_value.contains("Current prompt context"));
    }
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
fn session_usage_uses_exact_value_and_fits_actual_35_cell_width() {
    let lines = telemetry_lines(
        "Session",
        &TokenUsage {
            cost_nanos: 0,
            list_cost_nanos: 0,
            input_tokens: 10_000_000,
            ..Default::default()
        },
        "/tmp/proj",
        &TuiTheme::dark(),
        35,
        ContextWindowInfo::default(),
        &[],
    );
    let usage = lines
        .iter()
        .find(|line| {
            line.spans
                .iter()
                .any(|span| span.content.as_ref().starts_with("Session:"))
        })
        .expect("session usage line");
    let text = usage
        .spans
        .iter()
        .map(|span| span.content.as_ref())
        .collect::<String>();

    assert_eq!(text, "Session: 10,000,000 tokens");
    assert!(usage.width() <= 35);
}

#[test]
fn telemetry_lines_renders_mcp_section_without_overseer_rows() {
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

    assert!(text.contains("▼ MCP & Tools"));
    assert!(!text.contains("Overseer"));
    assert!(!text.contains("watcher"));
    assert!(!text.contains("onstop"));
    assert!(text.contains("Project compaction"));

    // The gateway lives in the MCP section and is connected/green.
    let gateway = lines
        .iter()
        .find(|line| {
            line.spans
                .iter()
                .any(|span| span.content.trim() == "wirellm-gateway")
        })
        .expect("wirellm-gateway row present");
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
    assert!(text.contains("● wirellm-gateway"));
    assert!(!text.contains("Idle"));
    assert!(text.contains("Connected"));
}

#[test]
fn compaction_settings_render_configured_values_without_exposing_prompt_text() {
    let lines = telemetry_lines_with_compaction(
        "Session",
        &TokenUsage::default(),
        "/tmp/project",
        &TuiTheme::dark(),
        48,
        panel_data(
            ContextWindowInfo {
                current_prompt_tokens: None,
                model_context_window: Some(128_000),
            },
            Some(&CompactionSettingsInfo {
                model: Some("provider/compact-model".into()),
                context_limit: Some(30_000),
                session_model_context_window: Some(128_000),
                custom_prompt: true,
                settings_valid: true,
            }),
        ),
    );
    let text = all_span_text(&lines);

    assert!(text.contains("Project compaction"));
    assert!(text.contains("Configured: 30,000 tokens"));
    assert!(text.contains("Model cap: 128,000 tokens"));
    assert!(text.contains("Effective: 30,000 tokens"));
    assert!(text.contains("Model: provider/compact-model"));
    assert!(text.contains("Instructions: custom"));
    assert!(!text.contains("Keep only the durable"));
}

#[test]
fn compaction_settings_render_default_threshold_from_session_model_context() {
    let settings = CompactionSettingsInfo {
        model: None,
        context_limit: None,
        session_model_context_window: Some(128_000),
        custom_prompt: false,
        settings_valid: true,
    };
    let lines = telemetry_lines_with_compaction(
        "Session",
        &TokenUsage::default(),
        "/tmp/project",
        &TuiTheme::dark(),
        80,
        panel_data(ContextWindowInfo::default(), Some(&settings)),
    );
    let text = all_span_text(&lines);
    assert!(text.contains("Model cap: 128,000 tokens"));
    assert!(text.contains("Effective (80%): 102,400 tokens"));
    assert!(text.contains("Model: active session model"));
    assert!(text.contains("Instructions: built-in"));

    let unknown_window_settings = CompactionSettingsInfo {
        session_model_context_window: None,
        ..settings.clone()
    };
    let lines_unknown = telemetry_lines_with_compaction(
        "Session",
        &TokenUsage::default(),
        "/tmp/project",
        &TuiTheme::dark(),
        80,
        panel_data(
            ContextWindowInfo {
                current_prompt_tokens: None,
                model_context_window: Some(128_000),
            },
            Some(&unknown_window_settings),
        ),
    );
    assert!(all_span_text(&lines_unknown).contains("model window unknown"));
}

#[test]
fn invalid_compaction_settings_do_not_appear_as_defaults() {
    let lines = telemetry_lines_with_compaction(
        "Session",
        &TokenUsage::default(),
        "/tmp/project",
        &TuiTheme::dark(),
        80,
        panel_data(
            ContextWindowInfo {
                current_prompt_tokens: None,
                model_context_window: Some(128_000),
            },
            Some(&CompactionSettingsInfo {
                settings_valid: false,
                ..CompactionSettingsInfo::default()
            }),
        ),
    );
    let text = all_span_text(&lines);
    assert!(text.contains("Unavailable (.mc/compact.md)"));
    assert!(!text.contains("Threshold: 80%"));
    assert!(!text.contains("active session model"));
}

#[test]
fn compaction_settings_wrap_long_model_ids_within_narrow_drawer() {
    let lines = telemetry_lines_with_compaction(
        "Session",
        &TokenUsage::default(),
        "/tmp/project",
        &TuiTheme::dark(),
        24,
        panel_data(
            ContextWindowInfo::default(),
            Some(&CompactionSettingsInfo {
                model: Some("provider/very-long-compaction-model-id".into()),
                context_limit: Some(12_000),
                session_model_context_window: None,
                custom_prompt: false,
                settings_valid: true,
            }),
        ),
    );
    let compaction_start = lines
        .iter()
        .position(|line| {
            line.spans
                .iter()
                .map(|span| span.content.as_ref())
                .collect::<String>()
                .contains("▼ Project")
        })
        .unwrap();
    let mcp_start = lines
        .iter()
        .position(|line| line.spans.iter().any(|span| span.content.starts_with("● ")))
        .unwrap();
    let compaction_lines = &lines[compaction_start..mcp_start];
    assert!(compaction_lines.iter().all(|line| line.width() <= 24));
    let text = all_span_text(compaction_lines);
    assert!(text.contains("very-long-compaction-model-id"));
}

#[test]
fn configured_threshold_is_capped_by_the_active_model_window() {
    let lines = telemetry_lines_with_compaction(
        "Session",
        &TokenUsage::default(),
        "/tmp/project",
        &TuiTheme::dark(),
        28,
        panel_data(
            ContextWindowInfo::default(),
            Some(&CompactionSettingsInfo {
                context_limit: Some(200_000),
                session_model_context_window: Some(128_000),
                settings_valid: true,
                ..Default::default()
            }),
        ),
    );
    let text = all_span_text(&lines);
    assert!(text.contains("Limit: 200,000; cap 128,000"));
    assert!(text.contains("Effective: 128,000"));
}

#[test]
fn configured_model_wrapping_uses_terminal_cells_for_wide_and_combining_text() {
    let model = "供应商/模型e\u{301}❤️-very-long-id";
    let lines = telemetry_lines_with_compaction(
        "Session",
        &TokenUsage::default(),
        "/tmp/project",
        &TuiTheme::dark(),
        12,
        panel_data(
            ContextWindowInfo::default(),
            Some(&CompactionSettingsInfo {
                model: Some(model.into()),
                context_limit: Some(12_000),
                custom_prompt: false,
                settings_valid: true,
                ..Default::default()
            }),
        ),
    );
    let start = lines
        .iter()
        .position(|line| {
            line.spans
                .iter()
                .any(|span| span.content.contains("Model:"))
        })
        .unwrap();
    let model_lines = lines[start..]
        .iter()
        .take_while(|line| {
            !line
                .spans
                .iter()
                .any(|span| span.content.contains("Instructions"))
        })
        .collect::<Vec<_>>();
    assert!(
        model_lines.iter().all(|line| line.width() <= 12),
        "{model_lines:?}"
    );
    assert!(model_lines.iter().any(|line| {
        line.spans
            .iter()
            .any(|span| span.content.contains("❤️"))
    }));
    let rendered_model = model_lines
        .iter()
        .flat_map(|line| line.spans.iter().map(|span| span.content.as_ref()))
        .collect::<String>();
    assert!(rendered_model.contains("供应商/模型e\u{301}❤️-very-long-id"));

    let backend = TestBackend::new(12, lines.len() as u16);
    let mut terminal = Terminal::new(backend).unwrap();
    terminal
        .draw(|frame| {
            Paragraph::new(Text::from(lines.clone()))
                .render(Rect::new(0, 0, 12, lines.len() as u16), frame.buffer_mut());
        })
        .unwrap();
    let rendered_cells = terminal
        .backend()
        .buffer()
        .content()
        .iter()
        .map(|cell| cell.symbol())
        .collect::<String>()
        .chars()
        .filter(|character| !character.is_whitespace())
        .collect::<String>();
    let expected_cells = format!("Model:{model}");
    assert!(rendered_cells.contains(&expected_cells));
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
        .find(|line| {
            line.spans
                .iter()
                .any(|span| span.content.trim() == "(no servers)")
        })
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
        .find(|line| {
            line.spans
                .iter()
                .any(|span| span.content.trim() == "untrusted-srv")
        })
        .expect("untrusted-srv row found");
    assert!(
        blocked_row
            .spans
            .iter()
            .any(|span| span.content == "● " && span.style.fg == Some(theme.warning))
    );
    assert!(blocked_row.spans.iter().any(
        |span| span.content == "blocked until trusted" && span.style.fg == Some(theme.warning)
    ));

    // Disabled server renders in muted gray.
    let disabled_row = blocked_lines
        .iter()
        .find(|line| {
            line.spans
                .iter()
                .any(|span| span.content.trim() == "disabled-srv")
        })
        .expect("disabled-srv row found");
    assert!(
        disabled_row
            .spans
            .iter()
            .any(|span| span.content == "● " && span.style.fg == Some(theme.text_muted))
    );
}

#[test]
fn compact_mcp_status_simplifies_discovered_tools_counts() {
    assert_eq!(
        compact_mcp_status("connected; discovered 37 tools"),
        "(37 tools)"
    );
    assert_eq!(
        compact_mcp_status("connected; discovered 1 tool"),
        "(1 tool)"
    );
    assert_eq!(
        compact_mcp_status("connected; discovered 4 tools"),
        "(4 tools)"
    );
    assert_eq!(compact_mcp_status("Connected"), "Connected");
    assert_eq!(
        compact_mcp_status("blocked until this project is trusted"),
        "blocked until this project is trusted"
    );
    assert_eq!(
        compact_mcp_status("unavailable: failed to connect"),
        "unavailable: failed to connect"
    );
}

#[test]
fn telemetry_lines_formats_compact_mcp_status_and_wraps_long_names() {
    let theme = TuiTheme::dark();
    let rows = vec![
        McpStatusRow::new(
            "opencode-browser-plugin",
            "connected; discovered 4 tools",
            true,
        ),
        McpStatusRow::new("servers", "blocked until this project is trusted", false),
    ];

    // Narrow drawer (width = 30):
    // "opencode-browser-plugin" (23 chars) + "  " (2) + "(4 tools)" (9) = 34 > 30.
    // It should wrap:
    // line 1: "● opencode-browser-plugin"
    // line 2: "  (4 tools)"
    let lines_narrow = telemetry_lines(
        "Session",
        &TokenUsage::default(),
        "/tmp/proj",
        &theme,
        30,
        ContextWindowInfo::default(),
        &rows,
    );

    let opencode_line1 = lines_narrow
        .iter()
        .find(|line| {
            line.spans
                .iter()
                .any(|s| s.content == "opencode-browser-plugin")
        })
        .expect("opencode name line present");
    assert_eq!(opencode_line1.spans[0].content, "● ");
    assert_eq!(opencode_line1.spans[0].style.fg, Some(theme.success));
    assert_eq!(opencode_line1.spans[1].content, "opencode-browser-plugin");

    let opencode_line2 = lines_narrow
        .iter()
        .find(|line| line.spans.iter().any(|s| s.content == "(4 tools)"))
        .expect("compact status line present");
    assert_eq!(opencode_line2.spans[0].content, "  ");
    assert_eq!(opencode_line2.spans[1].content, "(4 tools)");
    assert_eq!(opencode_line2.spans[1].style.fg, Some(theme.success));

    // Blocked server wraps description across lines if it exceeds width:
    let servers_row_idx = lines_narrow
        .iter()
        .position(|line| line.spans.iter().any(|s| s.content == "servers"))
        .expect("servers row present");
    assert_eq!(lines_narrow[servers_row_idx].spans[0].content, "● ");
    assert_eq!(
        lines_narrow[servers_row_idx].spans[0].style.fg,
        Some(theme.warning)
    );

    // Blocked description is wrapped indented and yellow
    let blocked_piece = lines_narrow[servers_row_idx + 1..]
        .iter()
        .find(|line| line.spans.iter().any(|s| s.content.contains("blocked")))
        .expect("blocked description present");
    assert_eq!(blocked_piece.spans[0].content, "  ");
    assert_eq!(blocked_piece.spans[1].style.fg, Some(theme.warning));

    // Wide drawer (width = 80): fits on single line with spacing
    let lines_wide = telemetry_lines(
        "Session",
        &TokenUsage::default(),
        "/tmp/proj",
        &theme,
        80,
        ContextWindowInfo::default(),
        &rows,
    );
    let single_line = lines_wide
        .iter()
        .find(|line| {
            line.spans
                .iter()
                .any(|s| s.content == "opencode-browser-plugin")
        })
        .expect("opencode row present");
    assert_eq!(single_line.spans.len(), 4);
    assert_eq!(single_line.spans[0].content, "● ");
    assert_eq!(single_line.spans[1].content, "opencode-browser-plugin");
    assert_eq!(single_line.spans[2].content, "  ");
    assert_eq!(single_line.spans[3].content, "(4 tools)");
}
