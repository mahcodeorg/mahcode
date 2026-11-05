//! Markdown table collection and width-aware terminal rendering.

use pulldown_cmark::{Event, Parser, Tag, TagEnd};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};

use super::{Inline, RenderState};

/// Collects one table from Markdown events and renders it within the TUI width.
pub(super) fn render_table(
    state: &mut RenderState<'_>,
    events: &mut std::iter::Peekable<Parser<'_>>,
) {
    let mut header: Option<Vec<Vec<Inline>>> = None;
    let mut rows: Vec<Vec<Vec<Inline>>> = Vec::new();
    let mut current_row: Option<Vec<Vec<Inline>>> = None;
    let mut in_head = false;

    while let Some(event) = events.next() {
        match event {
            Event::Start(Tag::TableHead) => {
                in_head = true;
                current_row = Some(Vec::new());
            }
            Event::End(TagEnd::TableHead) => {
                in_head = false;
                if let Some(row) = current_row.take() {
                    header = Some(row);
                }
            }
            Event::Start(Tag::TableRow) => current_row = Some(Vec::new()),
            Event::Start(Tag::TableCell) => {
                let mut cell_inlines = Vec::new();
                state.render_inlines(events, TagEnd::TableCell, &mut cell_inlines);
                current_row
                    .as_mut()
                    .expect("table cell outside of a row")
                    .push(cell_inlines);
            }
            Event::End(TagEnd::TableRow) => {
                let row = current_row.take().expect("table row end without a row");
                if in_head {
                    header = Some(row);
                } else {
                    rows.push(row);
                }
            }
            Event::End(TagEnd::Table) => break,
            _ => {}
        }
    }

    let Some(header) = header else { return };
    let cell_width = |cell: &[Inline]| -> usize {
        // Measure the complete cell as a string so joined emoji and combining
        // marks keep their width even when styling splits a grapheme cluster.
        let content = cell
            .iter()
            .map(|inline| inline.text.as_str())
            .collect::<String>();
        Span::raw(content).width()
    };
    let ncols = header
        .len()
        .max(rows.iter().map(Vec::len).max().unwrap_or(0));
    let mut widths: Vec<usize> = header.iter().map(|cell| cell_width(cell)).collect();
    widths.resize(ncols, 0);
    for row in &rows {
        for (index, cell) in row.iter().enumerate() {
            let width = cell_width(cell);
            if let Some(column) = widths.get_mut(index) {
                *column = (*column).max(width);
            } else {
                widths.push(width);
            }
        }
    }

    let border_style = Style::default().fg(Color::Rgb(82, 82, 91));
    let cell_pad_style = Style::default().fg(state.theme.text_primary);
    let line_prefix = state.block_indent_spans();
    let prefix_width = line_prefix.iter().map(Span::width).sum::<usize>();
    let available = state.width.saturating_sub(prefix_width);

    // Account for the rails and cell padding after quote/list indentation.
    let fixed_width = ncols.saturating_mul(3).saturating_add(1);
    let total_width = widths.iter().sum::<usize>().saturating_add(fixed_width);
    if total_width > available {
        render_vertical_rows(
            state,
            &header,
            &rows,
            ncols,
            available,
            &line_prefix,
            border_style,
        );
        return;
    }

    render_bordered_table(
        state,
        &header,
        &rows,
        &widths,
        &line_prefix,
        border_style,
        cell_pad_style,
    );
}

fn render_vertical_rows(
    state: &mut RenderState<'_>,
    header: &[Vec<Inline>],
    rows: &[Vec<Vec<Inline>>],
    ncols: usize,
    available: usize,
    line_prefix: &[Span<'static>],
    border_style: Style,
) {
    let compact_cell_text = |cell: &[Inline]| {
        cell.iter()
            .map(|inline| inline.text.as_str())
            .collect::<String>()
    };
    let framed = available >= 6;
    let content_width = if framed {
        available.saturating_sub(4)
    } else {
        available
    };
    let cell_pad_style = Style::default().fg(state.theme.text_primary);
    let data_rows: Vec<Option<&Vec<Vec<Inline>>>> = if rows.is_empty() {
        vec![None]
    } else {
        rows.iter().map(Some).collect()
    };

    for (row_index, row) in data_rows.iter().enumerate() {
        if row_index > 0 {
            state.text.lines.push(Line::from(line_prefix.to_vec()));
        }
        if framed {
            push_card_border(state, line_prefix, available, '┌', '┐', border_style);
        }
        for column in 0..ncols {
            let header_text = header
                .get(column)
                .map(|cell| compact_cell_text(cell))
                .filter(|text| !text.is_empty())
                .unwrap_or_else(|| format!("Column {}", column + 1));
            let value = row
                .and_then(|row| row.get(column))
                .map(|cell| compact_cell_text(cell))
                .unwrap_or_default();
            let field = if row.is_some() {
                format!("{header_text}: {value}")
            } else {
                format!("{header_text}:")
            };
            for wrapped in wrap_field(&field, content_width) {
                let mut spans = line_prefix.to_vec();
                if framed {
                    spans.push(Span::styled("│ ", border_style));
                }
                let wrapped_width = Span::raw(wrapped.as_str()).width();
                spans.push(Span::raw(wrapped));
                if framed {
                    let padding = content_width.saturating_sub(wrapped_width);
                    if padding > 0 {
                        spans.push(Span::styled(" ".repeat(padding), cell_pad_style));
                    }
                    spans.push(Span::styled(" │", border_style));
                }
                state.text.lines.push(Line::from(spans));
            }
        }
        if framed {
            push_card_border(state, line_prefix, available, '└', '┘', border_style);
        }
    }
}

fn push_card_border(
    state: &mut RenderState<'_>,
    line_prefix: &[Span<'static>],
    available: usize,
    left: char,
    right: char,
    border_style: Style,
) {
    let border = format!("{left}{}{right}", "─".repeat(available - 2));
    state.text.lines.push(Line::from(
        line_prefix
            .iter()
            .cloned()
            .chain(std::iter::once(Span::styled(border, border_style)))
            .collect::<Vec<_>>(),
    ));
}

fn wrap_field(field: &str, width: usize) -> Vec<String> {
    let mut lines = Vec::new();
    let mut current = String::new();
    let mut used = 0usize;
    for ch in field.chars() {
        let char_width = Span::raw(ch.to_string()).width();
        if used > 0 && used + char_width > width {
            lines.push(std::mem::take(&mut current));
            used = 0;
        }
        if char_width <= width {
            current.push(ch);
            used += char_width;
        }
    }
    if !current.is_empty() || lines.is_empty() {
        lines.push(current);
    }
    lines
}

fn render_bordered_table(
    state: &mut RenderState<'_>,
    header: &[Vec<Inline>],
    rows: &[Vec<Vec<Inline>>],
    widths: &[usize],
    line_prefix: &[Span<'static>],
    border_style: Style,
    cell_pad_style: Style,
) {
    let hrule = |left: char, mid: char, right: char| -> Line<'static> {
        let mut line = String::from(left);
        for (index, width) in widths.iter().enumerate() {
            if index > 0 {
                line.push(mid);
            }
            line.push_str(&"─".repeat(width + 2));
        }
        line.push(right);
        Line::from(
            line_prefix
                .iter()
                .cloned()
                .chain(std::iter::once(Span::styled(line, border_style)))
                .collect::<Vec<_>>(),
        )
    };
    let row_line = |row: &[Vec<Inline>], is_header: bool| -> Line<'static> {
        let mut spans = line_prefix.to_vec();
        spans.push(Span::styled("│ ", border_style));
        for (index, col_width) in widths.iter().copied().enumerate() {
            if index > 0 {
                spans.push(Span::styled(" │ ", border_style));
            }
            let mut used = 0usize;
            if let Some(cell) = row.get(index) {
                for inline in cell {
                    if used >= col_width {
                        break;
                    }
                    let inline_width = Span::raw(inline.text.as_str()).width();
                    if inline_width <= col_width - used {
                        if !inline.text.is_empty() {
                            spans.push(Span::styled(
                                inline.text.clone(),
                                inline_style(inline.style, is_header),
                            ));
                            used += inline_width;
                        }
                        continue;
                    }
                    let mut piece = String::new();
                    for ch in inline.text.chars() {
                        let char_width = Span::raw(ch.to_string()).width();
                        if used + char_width > col_width {
                            break;
                        }
                        piece.push(ch);
                        used += char_width;
                    }
                    if !piece.is_empty() {
                        spans.push(Span::styled(piece, inline_style(inline.style, is_header)));
                    }
                }
            }
            let pad = col_width.saturating_sub(used);
            if pad > 0 {
                spans.push(Span::styled(" ".repeat(pad), cell_pad_style));
            }
        }
        spans.push(Span::styled(" │", border_style));
        Line::from(spans)
    };

    state.text.lines.push(hrule('┌', '┬', '┐'));
    state.text.lines.push(row_line(header, true));
    state.text.lines.push(hrule('├', '┼', '┤'));
    for row in rows {
        state.text.lines.push(row_line(row, false));
    }
    state.text.lines.push(hrule('└', '┴', '┘'));
}

fn inline_style(style: Style, is_header: bool) -> Style {
    if is_header {
        style.add_modifier(Modifier::BOLD)
    } else {
        style
    }
}
