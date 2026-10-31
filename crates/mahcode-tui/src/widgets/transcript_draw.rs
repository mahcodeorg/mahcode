//! Cell-safe drawing primitives for transcript lines.

use ratatui::buffer::{Buffer, CellWidth};
use ratatui::style::Style;
use ratatui::text::{Line, Span};

use crate::widgets::strip_terminal_controls;

/// Writes lines at `(x, y)` without exceeding `max_x`, preserving grapheme
/// clusters and their Ratatui display widths.
pub(super) fn draw_lines(
    buf: &mut Buffer,
    x: u16,
    mut y: u16,
    max_x: u16,
    lines: &[Line<'static>],
) {
    for line in lines {
        let mut cx = x;
        let safe_line = Line::from(
            line.spans
                .iter()
                .map(|span| Span::styled(strip_terminal_controls(&span.content), span.style))
                .collect::<Vec<_>>(),
        );
        let mut last_cell_x = None;
        'graphemes: for ratatui::text::StyledGrapheme { symbol, style } in
            safe_line.styled_graphemes(Style::default())
        {
            let width = symbol.cell_width();
            if width == 0 {
                if let Some(last_x) = last_cell_x {
                    let combined = format!("{}{symbol}", buf[(last_x, y)].symbol());
                    buf[(last_x, y)].set_symbol(&combined);
                }
                continue;
            }
            if cx.saturating_add(width) > max_x {
                break 'graphemes;
            }
            let cell = &mut buf[(cx, y)];
            cell.set_symbol(symbol);
            cell.set_style(cell.style().patch(style));
            last_cell_x = Some(cx);
            for extra in 1..width {
                let trailing = &mut buf[(cx + extra, y)];
                trailing.set_symbol("");
                trailing.set_style(trailing.style().patch(style));
            }
            cx = cx.saturating_add(width);
        }
        y = y.saturating_add(1);
    }
}
