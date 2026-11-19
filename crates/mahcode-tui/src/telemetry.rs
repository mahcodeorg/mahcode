//! Telemetry side-panel readout.
//!
//! [`telemetry_lines`] builds the telemetry readout rendered inside the
//! right-hand side drawer when [`crate::app::SidePanelMode::Telemetry`] is
//! active, matching OpenCode's telemetry panel:
//!
//! - a bold session-title header,
//! - separate current prompt occupancy and cumulative session token totals,
//! - an `▼ MCP & Tools` section (wirellm-gateway — connected),
//! - the project directory on the bottom row.

use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use unicode_segmentation::UnicodeSegmentation;

use crate::theme::TuiTheme;
use mahcode_core::TokenUsage;

/// Fallback context window used only when the provider catalog omits a limit.
pub(crate) const FALLBACK_CONTEXT_WINDOW: u64 = 1_000_000;

/// Formats `value` with thousands separators, e.g. `128,000`.
pub(crate) fn format_tokens(value: u64) -> String {
    let mut out = String::new();
    let mut remaining = value;
    loop {
        let group = remaining % 1000;
        remaining /= 1000;
        if remaining == 0 {
            out.insert_str(0, &group.to_string());
            break;
        }
        out.insert_str(0, &format!("{group:03}"));
        out.insert(0, ',');
    }
    out
}

/// Shortens a current-directory path by replacing the user's home directory
/// with `~`, e.g. `/Users/nc/work/mahcode` → `~/work/mahcode`.
pub(crate) fn shorten_cwd(cwd: &str) -> String {
    if let Ok(home) = std::env::var("HOME") {
        if !home.is_empty() && cwd.starts_with(home.as_str()) {
            return format!("~{}", &cwd[home.len()..]);
        }
    }
    cwd.to_string()
}

/// Wraps a telemetry value by words and graphemes within terminal columns.
pub(crate) fn wrap_at_width(value: &str, max_width: usize) -> Vec<String> {
    let max_width = max_width.max(1);
    let mut lines = Vec::new();
    let mut current = String::new();
    for word in value.split_whitespace() {
        if display_width(word) > max_width {
            let mut remainder = word;
            if !current.is_empty() {
                let capacity = max_width.saturating_sub(display_width(&current) + 1);
                let mut prefix = String::new();
                for grapheme in UnicodeSegmentation::graphemes(word, true) {
                    let mut candidate = prefix.clone();
                    candidate.push_str(grapheme);
                    if display_width(&candidate) > capacity {
                        break;
                    }
                    prefix = candidate;
                }
                if !prefix.is_empty() {
                    current.push(' ');
                    current.push_str(&prefix);
                    lines.push(std::mem::take(&mut current));
                    remainder = &word[prefix.len()..];
                } else {
                    lines.push(std::mem::take(&mut current));
                }
            }
            let mut piece = String::new();
            for grapheme in UnicodeSegmentation::graphemes(remainder, true) {
                let mut candidate = piece.clone();
                candidate.push_str(grapheme);
                if !piece.is_empty() && display_width(&candidate) > max_width {
                    lines.push(std::mem::take(&mut piece));
                }
                piece.push_str(grapheme);
            }
            if !piece.is_empty() {
                current = piece;
            }
        } else if current.is_empty() {
            current.push_str(word);
        } else if display_width(&current) + 1 + display_width(word) <= max_width {
            current.push(' ');
            current.push_str(word);
        } else {
            lines.push(std::mem::take(&mut current));
            current.push_str(word);
        }
    }
    if !current.is_empty() {
        lines.push(current);
    }
    lines
}

fn display_width(value: &str) -> usize {
    Line::from(value).width()
}

/// An MCP server status row for the telemetry panel.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct McpStatusRow {
    pub name: String,
    pub status: String,
    pub active: bool,
}

impl McpStatusRow {
    pub fn new(name: impl Into<String>, status: impl Into<String>, active: bool) -> Self {
        Self {
            name: name.into(),
            status: status.into(),
            active,
        }
    }
}

/// Compacts MCP status text to reduce redundancy in the side panel.
///
/// If the status reports discovered tools (e.g. `connected; discovered 4 tools`),
/// it formats this compactly as `(4 tools)` or `(1 tool)`.
pub(crate) fn compact_mcp_status(status: &str) -> String {
    let lower = status.to_lowercase();
    if let Some(idx) = lower.find("discovered") {
        let after = &lower[idx + "discovered".len()..];
        let mut words = after.split_whitespace();
        if let Some(num_str) = words.next() {
            if let Ok(count) = num_str.parse::<u64>() {
                return if count == 1 {
                    "(1 tool)".to_string()
                } else {
                    format!("({count} tools)")
                };
            }
        }
    }
    status.to_string()
}

/// Formats an MCP status row into one or more rendered lines fitting within `width`.
pub(crate) fn render_mcp_row_lines(
    row: &McpStatusRow,
    theme: &TuiTheme,
    width: u16,
) -> Vec<Line<'static>> {
    let is_connected = row.active || row.status.to_lowercase().contains("connected");
    let is_blocked = row.status.to_lowercase().contains("blocked");
    let color = if is_connected {
        theme.success
    } else if is_blocked {
        theme.warning
    } else {
        theme.text_muted
    };
    let muted = Style::default().fg(theme.text_muted);
    let dot_style = Style::default().fg(color);
    let status_style = Style::default().fg(color);

    let compact_status = compact_mcp_status(&row.status);
    let name = &row.name;
    let max_w = usize::from(width.max(1));

    // Case 1: Empty status (or no compact status needed)
    if compact_status.is_empty() {
        return vec![Line::from(vec![
            Span::styled("● ".to_string(), dot_style),
            Span::styled(name.clone(), muted),
        ])];
    }

    // Try single-line format: "● <name>  <status>"
    // prefix is 2 chars ("● "), separator is 2 spaces ("  ").
    let total_len = 2 + name.chars().count() + 2 + compact_status.chars().count();
    if total_len <= max_w {
        return vec![Line::from(vec![
            Span::styled("● ".to_string(), dot_style),
            Span::styled(name.clone(), muted),
            Span::styled("  ".to_string(), muted),
            Span::styled(compact_status, status_style),
        ])];
    }

    // Single line doesn't fit: split onto multiple lines.
    // Line 1: "● <name>"
    let mut lines = Vec::new();
    lines.push(Line::from(vec![
        Span::styled("● ".to_string(), dot_style),
        Span::styled(name.clone(), muted),
    ]));

    // Line 2 (and subsequent lines for long status text): indented with 2 spaces
    let indent = "  ";
    let indent_w = 2;
    let avail_status_w = max_w.saturating_sub(indent_w).max(1);

    let wrapped_status = wrap_at_width(&compact_status, avail_status_w);
    if wrapped_status.is_empty() {
        lines.push(Line::from(vec![
            Span::styled(indent.to_string(), muted),
            Span::styled(compact_status, status_style),
        ]));
    } else {
        for piece in wrapped_status {
            lines.push(Line::from(vec![
                Span::styled(indent.to_string(), muted),
                Span::styled(piece, status_style),
            ]));
        }
    }

    lines
}

/// Builds the telemetry side-panel readout.
///
/// ```text
/// Interactive Session          <- bold session title
///                              <- empty row
/// Current prompt               <- cyan bold section header
/// 64,000 / 128,000 tokens      <- latest provider input usage / model limit
/// Session usage                <- cyan bold section header
/// 187,932 cumulative tokens    <- cumulative provider-reported session usage
/// ▼ MCP & Tools                <- section header
/// ● wirellm-gateway  Connected <- green dot / green status
///                              <- empty row
/// ~/work/mahcode               <- project directory
/// ```
/// Context window information passed to [`telemetry_lines`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct ContextWindowInfo {
    pub(crate) current_prompt_tokens: Option<u64>,
    pub(crate) model_context_window: Option<u64>,
}

/// Project compaction configuration reported by the daemon for the active session.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct CompactionSettingsInfo {
    pub(crate) model: Option<String>,
    pub(crate) context_limit: Option<u64>,
    pub(crate) session_model_context_window: Option<u64>,
    pub(crate) custom_prompt: bool,
    pub(crate) settings_valid: bool,
}

pub(crate) struct TelemetryPanelData<'a> {
    pub(crate) context_window: ContextWindowInfo,
    pub(crate) compaction_settings: Option<&'a CompactionSettingsInfo>,
    pub(crate) mcp_rows: &'a [McpStatusRow],
    pub(crate) quota: Option<&'a crate::telemetry_quota::QuotaDisplay>,
}

#[cfg(test)]
pub(crate) fn telemetry_lines(
    session_title: &str,
    usage: &TokenUsage,
    cwd: &str,
    theme: &TuiTheme,
    width: u16,
    context_info: ContextWindowInfo,
    mcp_rows: &[McpStatusRow],
) -> Vec<Line<'static>> {
    telemetry_lines_with_compaction(
        session_title,
        usage,
        cwd,
        theme,
        width,
        TelemetryPanelData {
            context_window: context_info,
            compaction_settings: None,
            mcp_rows,
            quota: None,
        },
    )
}

pub(crate) fn telemetry_lines_with_compaction(
    session_title: &str,
    usage: &TokenUsage,
    cwd: &str,
    theme: &TuiTheme,
    width: u16,
    panel_data: TelemetryPanelData<'_>,
) -> Vec<Line<'static>> {
    let TelemetryPanelData {
        context_window: context_info,
        compaction_settings,
        mcp_rows,
        quota,
    } = panel_data;
    let total = usage.total();

    let title_style = Style::default()
        .fg(theme.text_primary)
        .add_modifier(Modifier::BOLD);
    let section_style = Style::default()
        .fg(theme.accent)
        .add_modifier(Modifier::BOLD);
    let muted = Style::default().fg(theme.text_muted);

    let mut lines: Vec<Line<'static>> = Vec::new();
    lines.push(Line::from(Span::styled(
        session_title.to_string(),
        title_style,
    )));
    lines.push(Line::from(""));
    if let Some(prompt_tokens) = context_info.current_prompt_tokens {
        let context_limit = context_info
            .model_context_window
            .filter(|limit| *limit > 0)
            .unwrap_or(FALLBACK_CONTEXT_WINDOW);
        let percent_tenths = u64::try_from(
            (u128::from(prompt_tokens) * 1_000 / u128::from(context_limit))
                .min(u128::from(u64::MAX)),
        )
        .unwrap_or(u64::MAX);
        if width > 34 {
            lines.push(Line::from(Span::styled(
                "Current prompt context",
                section_style,
            )));
        }
        let occupancy = if width <= 34 {
            format!(
                "Prompt: {}/{} ({}.{:01}%)",
                format_tokens(prompt_tokens),
                format_tokens(context_limit),
                percent_tenths / 10,
                percent_tenths % 10
            )
        } else {
            format!(
                "{} / {} tokens ({}.{:01}%)",
                format_tokens(prompt_tokens),
                format_tokens(context_limit),
                percent_tenths / 10,
                percent_tenths % 10
            )
        };
        lines.extend(
            wrap_at_width(&occupancy, usize::from(width))
                .into_iter()
                .map(|line| Line::from(Span::styled(line, muted))),
        );
    }

    let detailed_usage = format!("Session: {} cumulative tokens", format_tokens(total));
    let exact_usage = format!("Session: {} tokens", format_tokens(total));
    let usage = if display_width(&detailed_usage) <= usize::from(width) {
        detailed_usage
    } else if display_width(&exact_usage) <= usize::from(width) {
        exact_usage
    } else {
        format!("Session: {}", format_tokens(total))
    };
    lines.push(Line::from(Span::styled(usage, muted)));

    if let Some(quota) = quota {
        lines.push(Line::from(""));
        lines.extend(crate::telemetry_quota::quota_section_lines(
            quota, theme, width,
        ));
    }

    lines.push(Line::from(""));
    let compaction_header = if width <= 34 {
        "▼ Project compaction"
    } else {
        "▼ Project compaction settings"
    };
    lines.extend(
        wrap_at_width(compaction_header, usize::from(width.max(1)))
            .into_iter()
            .map(|line| Line::from(Span::styled(line, section_style))),
    );
    let session_model_context_window = match compaction_settings {
        Some(settings) => settings.session_model_context_window,
        None => context_info.model_context_window,
    };
    render_compaction_settings(
        &mut lines,
        compaction_settings,
        session_model_context_window,
        width,
        muted,
    );
    // ▼ MCP & Tools
    lines.push(Line::from(""));
    let mcp_header = if width <= 34 {
        "▼ MCP"
    } else {
        "▼ MCP & Tools"
    };
    lines.push(Line::from(Span::styled(mcp_header, section_style)));
    let empty_row = [McpStatusRow {
        name: "(no servers)".to_string(),
        status: "None".to_string(),
        active: false,
    }];
    let display_rows = if mcp_rows.is_empty() {
        &empty_row[..]
    } else {
        mcp_rows
    };
    for row in display_rows {
        lines.extend(render_mcp_row_lines(row, theme, width));
    }
    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(shorten_cwd(cwd), muted)));
    lines
}

fn render_compaction_settings(
    lines: &mut Vec<Line<'static>>,
    settings: Option<&CompactionSettingsInfo>,
    session_model_context_window: Option<u64>,
    width: u16,
    muted: Style,
) {
    let default_settings;
    let settings = match settings {
        Some(settings) => settings,
        None => {
            default_settings = CompactionSettingsInfo {
                session_model_context_window,
                settings_valid: true,
                ..CompactionSettingsInfo::default()
            };
            &default_settings
        }
    };
    if !settings.settings_valid {
        push_wrapped_setting(
            lines,
            "Status",
            "Unavailable (.mc/compact.md)",
            width,
            muted,
        );
        return;
    }

    let format_limit = |value| if width <= 34 {
        format_tokens(value)
    } else {
        format!("{} tokens", format_tokens(value))
    };
    match (settings.context_limit, session_model_context_window.filter(|window| *window > 0)) {
        (Some(configured), Some(window)) => {
            let effective = configured.min(window);
            if width <= 34 {
                push_wrapped_setting(
                    lines,
                    "Limit",
                    &format!("{}; cap {}", format_tokens(configured), format_tokens(window)),
                    width,
                    muted,
                );
                push_wrapped_setting(lines, "Effective", &format_tokens(effective), width, muted);
            } else {
                push_wrapped_setting(lines, "Configured", &format_limit(configured), width, muted);
                push_wrapped_setting(lines, "Model cap", &format_limit(window), width, muted);
                push_wrapped_setting(lines, "Effective", &format_limit(effective), width, muted);
            }
        }
        (Some(configured), None) => {
            if width <= 34 {
                push_wrapped_setting(
                    lines,
                    "Limit",
                    &format!("{}; cap unknown", format_tokens(configured)),
                    width,
                    muted,
                );
                push_wrapped_setting(lines, "Effective", &format_tokens(configured), width, muted);
            } else {
                push_wrapped_setting(lines, "Configured", &format_limit(configured), width, muted);
                push_wrapped_setting(lines, "Model cap", "unavailable", width, muted);
                push_wrapped_setting(lines, "Effective", &format_limit(configured), width, muted);
            }
        }
        (None, Some(window)) => {
            let effective = u64::try_from(u128::from(window) * 80 / 100).unwrap_or(u64::MAX);
            if width <= 34 {
                push_wrapped_setting(lines, "Cap", &format_tokens(window), width, muted);
                push_wrapped_setting(
                    lines,
                    "Effective 80%",
                    &format_tokens(effective),
                    width,
                    muted,
                );
            } else {
                push_wrapped_setting(lines, "Model cap", &format_limit(window), width, muted);
                push_wrapped_setting(
                    lines,
                    "Effective (80%)",
                    &format_limit(effective),
                    width,
                    muted,
                );
            }
        }
        (None, None) => push_wrapped_setting(
            lines,
            "Effective",
            "unavailable (model window unknown)",
            width,
            muted,
        ),
    }
    let model = settings.model.as_deref().unwrap_or("active session model");
    push_wrapped_setting(lines, "Model", model, width, muted);
    push_wrapped_setting(
        lines,
        "Instructions",
        if settings.custom_prompt {
            "custom"
        } else {
            "built-in"
        },
        width,
        muted,
    );
}

fn push_wrapped_setting(
    lines: &mut Vec<Line<'static>>,
    label: &str,
    value: &str,
    width: u16,
    style: Style,
) {
    let entry = format!("{label}: {value}");
    lines.extend(
        wrap_at_width(&entry, usize::from(width.max(1)))
            .into_iter()
            .map(|line| Line::from(Span::styled(line, style))),
    );
}

#[cfg(test)]
#[path = "telemetry_tests.rs"]
mod telemetry_tests;
