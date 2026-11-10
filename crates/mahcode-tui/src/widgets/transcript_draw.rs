//! Cell-safe drawing primitives and widget rendering for transcript lines.

use std::sync::atomic::Ordering;

use ratatui::buffer::{Buffer, CellWidth};
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Widget;

use super::{
    QUEUED_CARD_BG, TranscriptWidget, USER_CARD_BG, USER_CARD_BORDER, USER_CARD_RIGHT_PAD,
    USER_CARD_TEXT_INSET,
};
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

/// Bounding box for rendering one transcript group inside the viewport.
struct GroupRect {
    /// Left column of the rendering area.
    x: u16,
    /// Top row of the rendering area.
    y: u16,
    /// Exclusive right column.
    right: u16,
    /// Exclusive bottom row of the viewport.
    view_bottom: u16,
}

impl<'a> TranscriptWidget<'a> {
    /// Renders one group of lines into the buffer inside `rect`. User-message
    /// groups are drawn inside a dark card with a magenta left border;
    /// everything else starts at the shared transcript text inset. `start` is
    /// the index of the first visible line after viewport scrolling.
    fn render_group(
        &self,
        buf: &mut Buffer,
        lines: &[Line<'static>],
        rect: GroupRect,
        is_user: bool,
        is_queued: bool,
        start: u16,
    ) {
        if is_user {
            self.render_user_card(buf, lines, rect, is_queued, start);
        } else {
            draw_lines(
                buf,
                rect.x.saturating_add(USER_CARD_TEXT_INSET),
                rect.y,
                rect.right.saturating_sub(USER_CARD_RIGHT_PAD),
                lines,
            );
        }
    }

    /// Renders a padded user card with a magenta rail and shared text inset.
    /// `start` is the index of the first visible line after scrolling; the
    /// leading blank line is skipped when the card's padding was scrolled past.
    fn render_user_card(
        &self,
        buf: &mut Buffer,
        lines: &[Line<'static>],
        rect: GroupRect,
        is_queued: bool,
        start: u16,
    ) {
        let background = if is_queued {
            QUEUED_CARD_BG
        } else {
            USER_CARD_BG
        };
        let rail = if is_queued {
            self.theme.accent
        } else {
            USER_CARD_BORDER
        };
        let bottom = rect
            .y
            .saturating_add(lines.len() as u16)
            .min(rect.view_bottom);
        // Every card row sits on the dark surface with the magenta left bar,
        // including rows that hold no text.
        for row in rect.y..bottom {
            for col in rect.x..rect.right {
                let cell = &mut buf[(col, row)];
                cell.set_symbol(" ");
                cell.set_style(Style::default().bg(background));
            }
            let border = &mut buf[(rect.x, row)];
            border.set_symbol("│");
            border.set_style(
                Style::default()
                    .fg(rail)
                    .bg(background)
                    .add_modifier(Modifier::BOLD),
            );
        }
        // `lines` is already sliced at `start` by the caller (`render`), so
        // `lines[0]` is the first visible line. When nothing was scrolled past
        // (`start == 0`) that first line is the top padding blank and text
        // begins one row below; when the card was scrolled into
        // (`start > 0`) the first visible line is content and text begins on
        // the first rendered row.
        let text_start = if start == 0 {
            rect.y.saturating_add(1)
        } else {
            rect.y
        };
        let text_rows = bottom.saturating_sub(text_start) as usize;
        let first = if start == 0 { 1 } else { 0 };
        let text_lines = &lines[first..lines.len().min(first + text_rows)];
        // Keep message text on the compact shared inset used by the composer.
        draw_lines(
            buf,
            rect.x.saturating_add(USER_CARD_TEXT_INSET),
            text_start,
            rect.right.saturating_sub(USER_CARD_RIGHT_PAD),
            text_lines,
        );
    }
}

impl<'a> Widget for TranscriptWidget<'a> {
    fn render(self, area: Rect, buf: &mut Buffer) {
        // Build the active window groups once per render pass and derive total
        // height directly from `groups` (avoiding a duplicate Markdown/Syntect pass).
        let groups = self.build_groups(area.width);
        let total: u16 = groups.iter().map(|group| group.lines.len() as u16).sum();
        let max_scroll = total.saturating_sub(area.height);
        let offset = if self.state.auto_scroll {
            max_scroll
        } else {
            self.state.scroll_offset.min(max_scroll)
        };
        self.state.scroll_offset = offset;
        self.state.content_height.store(total, Ordering::Relaxed);
        self.state
            .viewport_height
            .store(area.height, Ordering::Relaxed);
        self.state
            .viewport_width
            .store(area.width, Ordering::Relaxed);
        self.state.viewport_x.store(area.x, Ordering::Relaxed);
        self.state.viewport_y.store(area.y, Ordering::Relaxed);

        let mut line_index: u16 = 0;
        for group in &groups {
            let group_height = group.lines.len() as u16;
            let group_end = line_index.saturating_add(group_height);
            if group_end <= offset {
                // Entirely above the viewport.
                line_index = group_end;
                continue;
            }
            if line_index >= offset.saturating_add(area.height) {
                // Entirely below the viewport.
                break;
            }
            let start = offset.saturating_sub(line_index);
            let end = offset
                .saturating_add(area.height)
                .saturating_sub(line_index)
                .min(group_height);
            let visible = &group.lines[start as usize..end as usize];
            let render_y = area
                .y
                .saturating_add(line_index)
                .saturating_add(start)
                .saturating_sub(offset);
            let rect = GroupRect {
                x: area.x,
                y: render_y,
                right: area.x.saturating_add(area.width),
                view_bottom: area.y.saturating_add(area.height),
            };
            self.render_group(buf, visible, rect, group.is_user, group.is_queued, start);
            line_index = group_end;
        }
        self.state.selection.capture(area, buf);
    }
}
