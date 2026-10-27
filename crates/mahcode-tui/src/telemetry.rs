//! Telemetry side-panel readout.
//!
//! [`telemetry_lines`] builds the rich telemetry readout rendered inside the
//! right-hand side drawer when [`crate::app::SidePanelMode::Telemetry`] is
//! active: a context-window gauge, a per-category token breakdown, the active
//! model and provider, and the active subagent count.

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

/// Builds the telemetry side-panel readout: a context-window gauge, a token
/// breakdown, the active model and provider, and the subagent count.
pub(crate) fn telemetry_lines(
    usage: &TokenUsage,
    active_model: &Option<String>,
    subagent_count: usize,
    theme: &TuiTheme,
    width: u16,
) -> Vec<Line<'static>> {
    let total = usage.total();
    let percent = total
        .saturating_mul(100)
        .checked_div(CONTEXT_TOKEN_LIMIT)
        .unwrap_or(0);
    let ratio = (total as f64 / CONTEXT_TOKEN_LIMIT as f64).clamp(0.0, 1.0);

    let primary = Style::default()
        .fg(theme.text_primary)
        .add_modifier(Modifier::BOLD);
    let muted = Style::default().fg(theme.text_muted);
    let accent = Style::default().fg(theme.accent);
    let empty = Style::default().fg(theme.border);

    let mut lines: Vec<Line<'static>> = Vec::new();
    lines.push(Line::from(Span::styled("Context Window", primary)));
    lines.push(Line::from(Span::styled(
        format!(
            "{} / {} ({percent}%)",
            format_tokens(total),
            format_tokens(CONTEXT_TOKEN_LIMIT)
        ),
        muted,
    )));
    let bar_width = width.saturating_sub(4) as usize;
    let filled = (bar_width as f64 * ratio) as usize;
    lines.push(Line::from(vec![
        Span::styled("█".repeat(filled), accent),
        Span::styled("░".repeat(bar_width.saturating_sub(filled)), empty),
    ]));
    lines.push(Line::from(""));

    lines.push(Line::from(Span::styled("Token Breakdown", primary)));
    let row = |label: &str, value: u64| {
        Line::from(Span::styled(
            format!("{label:<17} {}", format_tokens(value)),
            muted,
        ))
    };
    lines.push(row("Input tokens:", usage.input_tokens));
    lines.push(row("Output tokens:", usage.output_tokens));
    lines.push(row("Reasoning tokens:", usage.reasoning_tokens));
    lines.push(row("Cache read:", usage.cache_read_tokens));
    lines.push(row("Cache write:", usage.cache_write_tokens));
    lines.push(Line::from(""));

    lines.push(Line::from(Span::styled(
        format!(
            "Active Model: {}",
            active_model.as_deref().unwrap_or("—")
        ),
        muted,
    )));
    lines.push(Line::from(Span::styled("Provider: —", muted)));
    lines.push(Line::from(Span::styled(
        format!("Active Subagents: {subagent_count}"),
        muted,
    )));
    lines
}

#[cfg(test)]
#[path = "telemetry_tests.rs"]
mod telemetry_tests;
