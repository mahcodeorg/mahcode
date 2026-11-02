//! Telemetry side-panel readout.
//!
//! [`telemetry_lines`] builds the telemetry readout rendered inside the
//! right-hand side drawer when [`crate::app::SidePanelMode::Telemetry`] is
//! active, matching OpenCode's telemetry panel:
//!
//! - a bold session-title header,
//! - separate current prompt occupancy and cumulative session token totals,
//! - an `▼ Overseer` section (watcher, onstop, compact — all idle by
//!   default),
//! - an `▼ MCP & Tools` section (wirellm-gateway — connected),
//! - an empty line between the two sections,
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

/// One overseer/MCP status row rendered in the telemetry panel.
struct StatusRow {
    /// Process or service name, e.g. `watcher`.
    name: &'static str,
    /// Status text, e.g. `Active` or `Connected`.
    status: &'static str,
    /// `true` draws the dot and status text in green; `false` in gray.
    active: bool,
}

/// The overseer processes shown in the `▼ Overseer` section — all idle by
/// default.
const OVERSEER_ROWS: [StatusRow; 3] = [
    StatusRow {
        name: "watcher",
        status: "Idle",
        active: false,
    },
    StatusRow {
        name: "onstop",
        status: "Idle",
        active: false,
    },
    StatusRow {
        name: "compact",
        status: "Idle",
        active: false,
    },
];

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

/// Name column width inside the telemetry status sections.
const STATUS_NAME_WIDTH: usize = 16;

/// Builds the telemetry side-panel readout.
///
/// ```text
/// Interactive Session          <- bold session title
///                              <- empty row
/// Current prompt               <- cyan bold section header
/// 64,000 / 128,000 tokens      <- latest provider input usage / model limit
/// Session usage                <- cyan bold section header
/// 187,932 cumulative tokens    <- cumulative provider-reported session usage
///                              <- empty row
/// ▼ Overseer                   <- section header
/// ● watcher          Idle      <- gray dot / gray status (idle by default)
/// ● onstop           Idle
/// ● compact          Idle
///                              <- empty row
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

    // ▼ Overseer — watcher, onstop, compact (idle by default).
    lines.push(Line::from(Span::styled(
        "▼ Overseer".to_string(),
        section_style,
    )));
    for row in OVERSEER_ROWS {
        let color = if row.active {
            theme.success
        } else {
            theme.text_muted
        };
        lines.push(Line::from(vec![
            Span::styled("● ".to_string(), Style::default().fg(color)),
            Span::styled(format!("{:<STATUS_NAME_WIDTH$}", row.name), muted),
            Span::styled(row.status.to_string(), Style::default().fg(color)),
        ]));
    }

    // Empty line between the two sections.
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
        let is_connected = row.active || row.status.to_lowercase().contains("connected");
        let is_blocked = row.status.to_lowercase().contains("blocked");
        let color = if is_connected {
            theme.success
        } else if is_blocked {
            theme.warning
        } else {
            theme.text_muted
        };
        lines.push(Line::from(vec![
            Span::styled("● ".to_string(), Style::default().fg(color)),
            Span::styled(format!("{:<STATUS_NAME_WIDTH$}", row.name), muted),
            Span::styled(row.status.clone(), Style::default().fg(color)),
        ]));
    }
    lines.push(Line::from(""));

    lines.push(Line::from(Span::styled(shorten_cwd(cwd), muted)));
    lines
}

#[cfg(test)]
#[path = "telemetry_tests.rs"]
mod telemetry_tests;
