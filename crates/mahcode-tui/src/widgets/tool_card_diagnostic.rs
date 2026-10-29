//! Wrapping helpers for long tool error diagnostics.

use ratatui::style::Style;
use ratatui::text::{Line, Span};

pub(super) fn render_error_diagnostic(
    output: Option<&str>,
    width: usize,
    error_style: Style,
    muted_style: Style,
    lines: &mut Vec<Line<'static>>,
    expanded: bool,
) {
    lines.push(Line::from(Span::styled("error", error_style)));
    let diagnostic = output.unwrap_or("No diagnostic was provided.");
    let mut wrapped: Vec<String> = diagnostic
        .split_terminator('\n')
        .flat_map(|line| wrap_diagnostic_line(line, width))
        .collect();
    if wrapped.is_empty() {
        wrapped.push("No diagnostic was provided.".to_string());
    }

    let total = wrapped.len();
    let shown = if expanded { total } else { total.min(5) };
    for line in wrapped.drain(..shown) {
        lines.push(Line::from(Span::styled(line, error_style)));
    }
    let affordance = if expanded {
        "... (click to collapse)".to_string()
    } else if total > shown {
        let remaining = total - shown;
        let unit = if remaining == 1 { "line" } else { "lines" };
        format!("... (+{remaining} more {unit}; click to expand)")
    } else {
        "... (click to expand)".to_string()
    };
    lines.push(Line::from(Span::styled(affordance, muted_style)));
}

/// Wraps diagnostic text to a terminal width, breaking long unspaced tokens too.
pub(super) fn wrap_diagnostic_line(line: &str, width: usize) -> Vec<String> {
    let width = width.max(1);
    let mut rows = Vec::new();
    let mut row = String::new();
    let mut row_width = 0usize;

    for word in line.split_whitespace() {
        let word_width = word.chars().count();
        if row_width > 0 && row_width + 1 + word_width > width {
            rows.push(std::mem::take(&mut row));
            row_width = 0;
        }
        if row_width > 0 {
            row.push(' ');
            row_width += 1;
        }
        if word_width <= width {
            row.push_str(word);
            row_width += word_width;
            continue;
        }

        let mut chunk = String::new();
        let mut chunk_width = 0usize;
        for ch in word.chars() {
            if chunk_width == width {
                rows.push(std::mem::take(&mut chunk));
                chunk_width = 0;
            }
            chunk.push(ch);
            chunk_width += 1;
        }
        row = chunk;
        row_width = chunk_width;
    }

    if !row.is_empty() || rows.is_empty() {
        rows.push(row);
    }
    rows
}
