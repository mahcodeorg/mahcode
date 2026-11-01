//! Compact, animated transcript cards for delegated subagent work.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use ratatui::buffer::CellWidth;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};

use crate::theme::TuiTheme;

use super::ToolCardState;

#[cfg(test)]
#[path = "tool_card_subagent_tests.rs"]
mod tests;

const SPINNER: [&str; 4] = ["◐", "◓", "◑", "◒"];
const ANIMATION_FRAME_MS: u128 = 12;
const SNAKE_HEAD: usize = 4;
const SNAKE_TAIL: usize = 12;

pub(super) fn render(state: &ToolCardState, theme: &TuiTheme, width: u16) -> Vec<Line<'static>> {
    let elapsed_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis();
    render_at_frame(state, theme, width, animation_frame(elapsed_ms))
}

pub(super) fn animation_frame(elapsed_ms: u128) -> usize {
    (elapsed_ms / ANIMATION_FRAME_MS) as usize
}

pub(super) fn render_at_frame(
    state: &ToolCardState,
    theme: &TuiTheme,
    width: u16,
    frame: usize,
) -> Vec<Line<'static>> {
    let width = usize::from(width);
    if width < 8 {
        let fallback = truncate(&format!("● {}", display_name(state)), width);
        return vec![Line::from(Span::styled(
            fallback,
            Style::default().fg(theme.text_muted),
        ))];
    }

    let unknown = state.subagent_status_unknown();
    let running = !state.completed && !state.is_error && !unknown;
    let marker = if state.is_error {
        "×"
    } else if unknown {
        "?"
    } else if running {
        SPINNER[frame % SPINNER.len()]
    } else {
        "✓"
    };
    let name = display_name(state);
    let title = truncate(&format!("{marker}  {name}"), width.saturating_sub(4));
    let status = if state.is_error {
        "Failed"
    } else if unknown {
        "Status unknown"
    } else if running {
        "Running"
    } else {
        "Completed"
    };
    let duration = state
        .subagent_duration()
        .map(format_elapsed)
        .unwrap_or_else(|| "time unavailable".to_string());
    let model = state.subagent_model().unwrap_or("model unavailable");
    let details = truncate(
        &format!("{status} · {duration} · {model}"),
        width.saturating_sub(4),
    );

    let border_color = if state.is_error {
        theme.danger
    } else {
        theme.border
    };
    let active_color = if state.is_error {
        theme.danger
    } else if unknown {
        theme.text_muted
    } else {
        theme.accent
    };
    let tail_color = theme.success_muted;
    let surface = Style::default().bg(theme.surface);
    let title_style = if state.is_error {
        surface.fg(theme.danger).add_modifier(Modifier::BOLD)
    } else if unknown {
        surface.fg(theme.text_muted).add_modifier(Modifier::BOLD)
    } else if running {
        surface.fg(theme.text_primary).add_modifier(Modifier::BOLD)
    } else {
        surface.fg(theme.success).add_modifier(Modifier::BOLD)
    };
    let detail_style = surface.fg(theme.text_muted);

    let height: usize = 4;
    let inner_width = width.saturating_sub(2);
    let perimeter = inner_width
        .saturating_mul(2)
        .saturating_add(height.saturating_sub(2).saturating_mul(2));
    let head = frame % perimeter.max(1);
    vec![
        border_row(
            width,
            '┌',
            '┐',
            0,
            height,
            perimeter,
            head,
            running,
            border_color,
            active_color,
            tail_color,
        ),
        content_row(
            width,
            &title,
            title_style,
            1,
            perimeter,
            head,
            running,
            border_color,
            active_color,
            tail_color,
        ),
        content_row(
            width,
            &details,
            detail_style,
            2,
            perimeter,
            head,
            running,
            border_color,
            active_color,
            tail_color,
        ),
        border_row(
            width,
            '└',
            '┘',
            height - 1,
            height,
            perimeter,
            head,
            running,
            border_color,
            active_color,
            tail_color,
        ),
    ]
}

fn display_name(state: &ToolCardState) -> String {
    let supplied = state
        .arguments
        .get("title")
        .or_else(|| state.arguments.get("display_name"))
        .and_then(serde_json::Value::as_str)
        .filter(|title| !title.trim().is_empty());
    let clean = crate::widgets::single_line(supplied.unwrap_or_else(|| state.subagent_name()));
    clean
        .split(|ch: char| ch == '-' || ch == '_' || ch.is_whitespace())
        .filter(|word| !word.is_empty())
        .map(capitalize)
        .collect::<Vec<_>>()
        .join(" ")
}

fn capitalize(word: &str) -> String {
    let mut chars = word.chars();
    let Some(first) = chars.next() else {
        return String::new();
    };
    first.to_uppercase().chain(chars).collect()
}

fn format_elapsed(duration: Duration) -> String {
    let total_seconds = duration.as_secs();
    if total_seconds >= 3_600 {
        let hours = total_seconds / 3_600;
        let minutes = (total_seconds % 3_600) / 60;
        if minutes == 0 {
            format!("{hours}h")
        } else {
            format!("{hours}h {minutes}m")
        }
    } else if total_seconds >= 60 {
        format!("{}m {}s", total_seconds / 60, total_seconds % 60)
    } else {
        format!("{}s", total_seconds.max(1))
    }
}

fn truncate(text: &str, width: usize) -> String {
    if usize::from(text.cell_width()) <= width {
        text.to_string()
    } else if width == 0 {
        String::new()
    } else if width == 1 {
        "…".to_string()
    } else {
        let max_content_width = width - 1;
        let mut content = String::new();
        let mut used_width = 0;
        for grapheme in Line::from(text.to_string()).styled_graphemes(Style::default()) {
            let grapheme_width = usize::from(grapheme.symbol.cell_width());
            if used_width + grapheme_width > max_content_width {
                break;
            }
            content.push_str(grapheme.symbol);
            used_width += grapheme_width;
        }
        content.push('…');
        content
    }
}

#[allow(clippy::too_many_arguments)]
fn border_row(
    width: usize,
    left: char,
    right: char,
    row: usize,
    height: usize,
    perimeter: usize,
    head: usize,
    running: bool,
    border: ratatui::style::Color,
    active: ratatui::style::Color,
    tail: ratatui::style::Color,
) -> Line<'static> {
    let mut spans = vec![Span::styled(left.to_string(), Style::default().fg(border))];
    for column in 1..width.saturating_sub(1) {
        let pos = if row == 0 {
            column - 1
        } else {
            width.saturating_sub(2) + height.saturating_sub(2) + (width.saturating_sub(2) - column)
        };
        let color = snake_color(pos, perimeter, head, running, border, active, tail);
        spans.push(Span::styled("─".to_string(), Style::default().fg(color)));
    }
    spans.push(Span::styled(right.to_string(), Style::default().fg(border)));
    Line::from(spans)
}

#[allow(clippy::too_many_arguments)]
fn content_row(
    width: usize,
    text: &str,
    text_style: Style,
    row: usize,
    perimeter: usize,
    head: usize,
    running: bool,
    border: ratatui::style::Color,
    active: ratatui::style::Color,
    tail: ratatui::style::Color,
) -> Line<'static> {
    let left_pos = perimeter.saturating_sub(row);
    let right_pos = width.saturating_sub(2) + row.saturating_sub(1);
    let left_color = snake_color(left_pos, perimeter, head, running, border, active, tail);
    let right_color = snake_color(right_pos, perimeter, head, running, border, active, tail);
    let text_width = width.saturating_sub(4);
    let text = truncate(text, text_width);
    let padding = text_width.saturating_sub(usize::from(text.cell_width()));
    Line::from(vec![
        Span::styled("│", Style::default().fg(left_color)),
        Span::styled(" ".to_string(), text_style),
        Span::styled(text, text_style),
        Span::styled(" ".repeat(padding + 1), text_style),
        Span::styled("│", Style::default().fg(right_color)),
    ])
}

fn snake_color(
    pos: usize,
    perimeter: usize,
    head: usize,
    running: bool,
    border: ratatui::style::Color,
    active: ratatui::style::Color,
    tail: ratatui::style::Color,
) -> ratatui::style::Color {
    if !running {
        return border;
    }
    let distance = (head + perimeter - pos) % perimeter.max(1);
    if distance <= SNAKE_HEAD {
        active
    } else if distance <= SNAKE_TAIL {
        tail
    } else {
        border
    }
}
