//! Cell-aware source wrapping for edit and write tool cards.

use ratatui::buffer::CellWidth;
use ratatui::style::Style;
use ratatui::text::{Line, Span};

#[derive(Clone, Copy)]
pub(super) struct SplitStyles {
    pub panel: Style,
    pub context_number: Style,
    pub context_text: Style,
    pub removed_number: Style,
    pub removed_text: Style,
    pub added_number: Style,
    pub added_text: Style,
}

/// Wraps source text without collapsing spaces, indentation, tabs, or graphemes.
pub(super) fn wrap_source_line(text: &str, width: usize) -> Vec<String> {
    let width = width.max(1);
    let mut rows = vec![String::new()];
    let mut used = 0usize;
    let mut source_column = 0usize;
    let segments = text.split('\t').collect::<Vec<_>>();
    for (segment_index, segment) in segments.iter().enumerate() {
        for grapheme in Line::from(segment.to_string()).styled_graphemes(Style::default()) {
            let mut symbol = grapheme.symbol.to_string();
            let mut cell_width = usize::from(symbol.cell_width());
            if cell_width > width {
                symbol = "�".to_string();
                cell_width = usize::from(symbol.cell_width());
            }
            if cell_width > 0 && used + cell_width > width {
                rows.push(String::new());
                used = 0;
            }
            rows.last_mut().unwrap().push_str(&symbol);
            used += cell_width;
            source_column += cell_width;
        }
        if segment_index + 1 < segments.len() {
            let spaces = 4 - source_column % 4;
            for _ in 0..spaces {
                if used == width {
                    rows.push(String::new());
                    used = 0;
                }
                rows.last_mut().unwrap().push(' ');
                used += 1;
                source_column += 1;
            }
        }
    }
    rows
}

pub(super) fn wrap_split_entry(
    entry: Option<&(u32, char, String)>,
    width: usize,
    right_side: bool,
    styles: SplitStyles,
) -> Vec<Vec<Span<'static>>> {
    let Some((number, kind, text)) = entry else {
        return vec![vec![Span::styled(" ".repeat(width), styles.panel)]];
    };
    let (gutter, marker, gutter_style, body_style) = match (*kind, right_side) {
        ('-', false) => (
            format!("  {number:>2} "),
            Some('-'),
            styles.removed_number,
            styles.removed_text,
        ),
        ('+', true) => (
            format!(" {number:>2} "),
            Some('+'),
            styles.added_number,
            styles.added_text,
        ),
        (_, false) => (
            format!("  {number:>2}   "),
            None,
            styles.context_number,
            styles.context_text,
        ),
        (_, true) => (
            format!(" {number:>2}   "),
            None,
            styles.context_number,
            styles.context_text,
        ),
    };
    let gutter_width = usize::from(gutter.cell_width());
    let available = width.saturating_sub(gutter_width);
    let marker_width = if marker.is_some() { 2 } else { 0 };
    wrap_source_line(text, available.saturating_sub(marker_width))
        .into_iter()
        .enumerate()
        .map(|(index, chunk)| {
            let line_gutter = if index == 0 {
                gutter.clone()
            } else {
                " ".repeat(gutter_width)
            };
            let body = match (marker, index) {
                (Some(marker), 0) => format!("{marker} {chunk}"),
                (Some(_), _) => format!("  {chunk}"),
                (None, _) => chunk,
            };
            let padding = available.saturating_sub(usize::from(body.cell_width()));
            vec![
                Span::styled(line_gutter, gutter_style),
                Span::styled(format!("{body}{}", " ".repeat(padding)), body_style),
            ]
        })
        .collect()
}
