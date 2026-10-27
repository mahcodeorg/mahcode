//! Telemetry side-panel readout.
//!
//! [`telemetry_lines`] builds the telemetry readout rendered inside the
//! right-hand side drawer when [`crate::app::SidePanelMode::Telemetry`] is
//! active, matching OpenCode's telemetry panel:
//!
//! - a bold session-title header,
//! - a `Context` section with total tokens, percent of the context window
//!   used, and an estimated spend,
//! - an `▼ Overseer & MCP` section with one row per overseer/MCP process,
//! - the project directory on the bottom row.

use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};

use crate::app::CONTEXT_TOKEN_LIMIT;
use crate::theme::TuiTheme;
use mahcode_core::TokenUsage;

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

/// Estimated dollars spent on the turn: `(input_tokens * 3 + output_tokens
/// * 15) / 1,000,000`.
pub(crate) fn estimated_spend(usage: &TokenUsage) -> f64 {
    (usage.input_tokens as f64 * 3.0 + usage.output_tokens as f64 * 15.0) / 1_000_000.0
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

/// The overseer/MCP processes shown in the telemetry panel.
const OVERSEER_ROWS: [StatusRow; 4] = [
    StatusRow {
        name: "watcher",
        status: "Active",
        active: true,
    },
    StatusRow {
        name: "onstop",
        status: "Active",
        active: true,
    },
    StatusRow {
        name: "compact",
        status: "Idle",
        active: false,
    },
    StatusRow {
        name: "wirellm-gateway",
        status: "Connected",
        active: true,
    },
];

/// Name column width inside the `▼ Overseer & MCP` section.
const STATUS_NAME_WIDTH: usize = 16;

/// Builds the telemetry side-panel readout.
///
/// ```text
/// Interactive Session          <- bold session title
///                              <- empty row
/// Context                      <- cyan bold section header
/// 187,932 tokens               <- total tokens with thousands separators
/// 64% used                     <- percent of the context window
/// $0.19 spent                  <- estimated spend
///                              <- empty row
/// ▼ Overseer & MCP             <- section header
/// ● watcher          Active    <- green dot / green status
/// ● onstop           Active
/// ● compact          Idle      <- gray dot / gray status
/// ● wirellm-gateway  Connected <- green dot / green status
///                              <- empty row
/// ~/work/mahcode               <- project directory
/// ```
pub(crate) fn telemetry_lines(
    session_title: &str,
    usage: &TokenUsage,
    cwd: &str,
    theme: &TuiTheme,
    width: u16,
) -> Vec<Line<'static>> {
    let _ = width; // reserved for future wrapping/gauges
    let total = usage.total();
    let percent = total
        .saturating_mul(100)
        .checked_div(CONTEXT_TOKEN_LIMIT)
        .unwrap_or(0);
    let spend = estimated_spend(usage);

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

    lines.push(Line::from(Span::styled("Context".to_string(), section_style)));
    lines.push(Line::from(Span::styled(
        format!("{} tokens", format_tokens(total)),
        muted,
    )));
    lines.push(Line::from(Span::styled(format!("{percent}% used"), muted)));
    lines.push(Line::from(Span::styled(format!("${spend:.2} spent"), muted)));
    lines.push(Line::from(""));

    lines.push(Line::from(Span::styled(
        "▼ Overseer & MCP".to_string(),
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
            Span::styled(
                format!("{:<STATUS_NAME_WIDTH$}", row.name),
                muted,
            ),
            Span::styled(row.status.to_string(), Style::default().fg(color)),
        ]));
    }
    lines.push(Line::from(""));

    lines.push(Line::from(Span::styled(shorten_cwd(cwd), muted)));
    lines
}

#[cfg(test)]
#[path = "telemetry_tests.rs"]
mod telemetry_tests;
