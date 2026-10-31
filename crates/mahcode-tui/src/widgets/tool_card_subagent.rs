//! Distinct subagent delegation cards with a bright, fast border animation.

use std::time::{SystemTime, UNIX_EPOCH};

use ratatui::buffer::CellWidth;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};

use crate::theme::TuiTheme;
use crate::widgets::single_line;

use super::ToolCardState;

const SPINNER: [&str; 4] = ["◐", "◓", "◑", "◒"];
const ANIMATION_FRAME_MS: u128 = 12;
const SNAKE_HEAD: usize = 4;
const SNAKE_TAIL: usize = 12;

pub(super) fn render(state: &ToolCardState, theme: &TuiTheme, width: u16) -> Vec<Line<'static>> {
    let elapsed_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis();
    let frame = animation_frame(elapsed_ms);
    render_at_frame(state, theme, width, frame)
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
        let fallback = truncate(&format!("● subagent {}", display_name(state)), width);
        return vec![Line::from(Span::styled(
            fallback,
            Style::default().fg(theme.text_muted),
        ))];
    }

    let unknown = state.subagent_status_unknown();
    let running = !state.completed && !state.is_error && !unknown;
    let status = if state.is_error {
        "×"
    } else if unknown {
        "?"
    } else if running {
        SPINNER[frame % SPINNER.len()]
    } else {
        "✓"
    };
    let name = display_name(state);
    let prompt = state
        .subagent_prompt()
        .map(single_line)
        .filter(|prompt| !prompt.is_empty())
        .unwrap_or_else(|| "Working on the delegated task".to_string());
    let inner_width = width.saturating_sub(2);
    let title = truncate(&format!("{status}  {name}"), inner_width);
    let prompt = truncate(&prompt, inner_width);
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

    let perimeter = inner_width.saturating_mul(2).saturating_add(4);
    let head = frame % perimeter.max(1);
    vec![
        border_row(
            width,
            '┌',
            '┐',
            0,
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
            &prompt,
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
            3,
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
    let name = supplied.unwrap_or_else(|| state.subagent_name());
    let clean = single_line(name);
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
            width.saturating_sub(2) + 2 + (width.saturating_sub(2) - column)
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
    let left_pos = perimeter.saturating_sub(1 + row.saturating_sub(1));
    let right_pos = width.saturating_sub(2) + row.saturating_sub(1);
    let left_color = snake_color(left_pos, perimeter, head, running, border, active, tail);
    let right_color = snake_color(right_pos, perimeter, head, running, border, active, tail);
    let inner_width = width.saturating_sub(2);
    let text = truncate(text, inner_width);
    let padding = inner_width.saturating_sub(usize::from(text.cell_width()));
    Line::from(vec![
        Span::styled("│", Style::default().fg(left_color)),
        Span::styled(text, text_style),
        Span::styled(" ".repeat(padding), text_style),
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
