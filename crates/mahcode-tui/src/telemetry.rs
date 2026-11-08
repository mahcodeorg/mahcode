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

/// Wraps an ASCII telemetry value at word boundaries without exceeding the
/// available terminal columns.
pub(crate) fn wrap_at_width(value: &str, max_width: usize) -> Vec<String> {
    let max_width = max_width.max(1);
    let mut lines = Vec::new();
    let mut current = String::new();
    for word in value.split_whitespace() {
        if word.chars().count() > max_width {
            if !current.is_empty() {
                lines.push(std::mem::take(&mut current));
            }
            let mut piece = String::new();
            for character in word.chars() {
                if piece.chars().count() == max_width {
                    lines.push(std::mem::take(&mut piece));
                }
                piece.push(character);
            }
            if !piece.is_empty() {
                current = piece;
            }
        } else if current.is_empty() {
            current.push_str(word);
        } else if current.chars().count() + 1 + word.chars().count() <= max_width {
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

pub(crate) fn telemetry_lines(
    session_title: &str,
    usage: &TokenUsage,
    cwd: &str,
    theme: &TuiTheme,
    width: u16,
    context_info: ContextWindowInfo,
    mcp_rows: &[McpStatusRow],
) -> Vec<Line<'static>> {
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
        lines.push(Line::from(Span::styled(
            "Current prompt context".to_string(),
            section_style,
        )));
        let occupancy = format!(
            "{} / {} tokens ({}.{:01}%)",
            format_tokens(prompt_tokens),
            format_tokens(context_limit),
            percent_tenths / 10,
            percent_tenths % 10
        );
        lines.extend(
            wrap_at_width(&occupancy, usize::from(width))
                .into_iter()
                .map(|line| Line::from(Span::styled(line, muted))),
        );
        lines.push(Line::from(""));
    }

    lines.push(Line::from(Span::styled(
        "Session usage".to_string(),
        section_style,
    )));
    lines.push(Line::from(Span::styled(
        format!("{} cumulative tokens", format_tokens(total)),
        muted,
    )));
    lines.push(Line::from(""));

    // ▼ MCP & Tools
    lines.push(Line::from(Span::styled(
        "▼ MCP & Tools".to_string(),
        section_style,
    )));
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

#[cfg(test)]
#[path = "telemetry_tests.rs"]
mod telemetry_tests;
