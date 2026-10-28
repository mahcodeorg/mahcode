//! Runtime mouse-selection state for the rendered transcript viewport.

use ratatui::buffer::{Buffer, Cell};
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::Span;
use std::sync::{Arc, Mutex};

#[cfg(test)]
#[path = "transcript_selection_tests.rs"]
mod transcript_selection_tests;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Point {
    pub x: u16,
    pub y: u16,
}

#[derive(Clone, Debug)]
struct Selection {
    anchor: Point,
    current: Point,
    dragging: bool,
}

#[derive(Clone, Debug)]
struct ViewportSnapshot {
    area: Rect,
    cells: Vec<Cell>,
}

#[derive(Clone, Debug, Default)]
struct Interaction {
    snapshot: Option<ViewportSnapshot>,
    selection: Option<Selection>,
}

/// Clones share this interaction state so the app's render clone can publish
/// the exact visible cells while mouse events operate on the original state.
#[derive(Clone, Debug, Default)]
pub(super) struct SharedSelection(Arc<Mutex<Interaction>>);

impl SharedSelection {
    pub fn begin(&self, point: Point) -> bool {
        let Ok(mut state) = self.0.lock() else {
            return false;
        };
        let Some(snapshot) = &state.snapshot else {
            return false;
        };
        if !contains(snapshot.area, point) {
            return false;
        }
        state.selection = Some(Selection {
            anchor: point,
            current: point,
            dragging: true,
        });
        true
    }

    pub fn update(&self, point: Point) -> bool {
        let Ok(mut state) = self.0.lock() else {
            return false;
        };
        let Some(snapshot) = &state.snapshot else {
            return false;
        };
        let area = snapshot.area;
        let Some(selection) = state.selection.as_mut().filter(|s| s.dragging) else {
            return false;
        };
        selection.current = clamp(area, point);
        true
    }

    /// Ends a drag and returns selected text. A click returns `None`.
    pub fn finish(&self, point: Point) -> Option<String> {
        let Ok(mut state) = self.0.lock() else {
            return None;
        };
        let area = state.snapshot.as_ref()?.area;
        let selection = state.selection.as_mut().filter(|s| s.dragging)?;
        selection.current = clamp(area, point);
        selection.dragging = false;
        if selection.anchor == selection.current {
            state.selection = None;
            return None;
        }
        let selection = selection.clone();
        let text = selected_text(state.snapshot.as_ref()?, &selection);
        state.selection = None;
        text
    }

    pub fn cancel(&self) {
        if let Ok(mut state) = self.0.lock() {
            state.selection = None;
        }
    }

    pub fn is_dragging(&self) -> bool {
        self.0
            .lock()
            .is_ok_and(|state| state.selection.as_ref().is_some_and(|s| s.dragging))
    }

    pub fn selected_text(&self) -> Option<String> {
        let state = self.0.lock().ok()?;
        let selection = state.selection.as_ref()?;
        selected_text(state.snapshot.as_ref()?, selection)
    }

    /// Publishes the latest visible transcript cells. During an active drag,
    /// the old snapshot is retained so scrolling/content updates cannot change
    /// the text under the user's pointer.
    pub fn capture(&self, area: Rect, buffer: &mut Buffer) {
        let Ok(mut state) = self.0.lock() else {
            return;
        };
        if state.selection.as_ref().is_some_and(|s| s.dragging) {
            if let Some(snapshot) = &state.snapshot {
                restore_viewport(snapshot, area, buffer);
            }
            paint_selection(&state, area, buffer);
            return;
        }
        if area.is_empty() {
            state.snapshot = None;
            state.selection = None;
            return;
        }
        if let Some(selection) = state.selection.as_mut() {
            selection.anchor = clamp(area, selection.anchor);
            selection.current = clamp(area, selection.current);
        }
        let mut cells = Vec::with_capacity(area.width as usize * area.height as usize);
        for y in area.y..area.bottom() {
            for x in area.x..area.right() {
                cells.push(buffer[(x, y)].clone());
            }
        }
        state.snapshot = Some(ViewportSnapshot { area, cells });
        paint_selection(&state, area, buffer);
    }
}

fn contains(area: Rect, point: Point) -> bool {
    point.x >= area.x && point.x < area.right() && point.y >= area.y && point.y < area.bottom()
}

fn clamp(area: Rect, point: Point) -> Point {
    Point {
        x: point.x.clamp(area.x, area.right().saturating_sub(1)),
        y: point.y.clamp(area.y, area.bottom().saturating_sub(1)),
    }
}

fn ordered_points(selection: &Selection) -> (Point, Point) {
    if (selection.anchor.y, selection.anchor.x) <= (selection.current.y, selection.current.x) {
        (selection.anchor, selection.current)
    } else {
        (selection.current, selection.anchor)
    }
}

fn selected_text(snapshot: &ViewportSnapshot, selection: &Selection) -> Option<String> {
    let (start, end) = ordered_points(selection);
    let mut rows = Vec::new();
    for y in start.y..=end.y {
        let mut from = if y == start.y {
            start.x
        } else {
            snapshot.area.x
        };
        let to = if y == end.y {
            end.x
        } else {
            snapshot.area.right().saturating_sub(1)
        };
        // A pointer may land on Ratatui's empty continuation cell for a wide
        // glyph. Include the glyph's leading cell in the selected text.
        while from > snapshot.area.x {
            let previous = from - 1;
            let symbol = cell_symbol(snapshot, previous, y);
            let width = Span::raw(symbol).width() as u16;
            if previous.saturating_add(width) > from {
                from = previous;
            } else {
                break;
            }
        }
        let mut row = String::new();
        let mut x = from;
        while x <= to {
            let symbol = cell_symbol(snapshot, x, y);
            row.push_str(symbol);
            // Ratatui resets the extra cell of a wide grapheme to a blank
            // cell. Skip those continuation cells without dropping genuine
            // spaces elsewhere in the selected row.
            x = x.saturating_add((Span::raw(symbol).width() as u16).max(1));
        }
        rows.push(row.trim_end().to_string());
    }
    let text = rows.join("\n");
    (!text.trim().is_empty()).then_some(text)
}

fn cell_symbol(snapshot: &ViewportSnapshot, x: u16, y: u16) -> &str {
    let index = (y - snapshot.area.y) as usize * snapshot.area.width as usize
        + (x - snapshot.area.x) as usize;
    snapshot.cells.get(index).map(Cell::symbol).unwrap_or("")
}

fn restore_viewport(snapshot: &ViewportSnapshot, area: Rect, buffer: &mut Buffer) {
    let left = snapshot.area.x.max(area.x);
    let top = snapshot.area.y.max(area.y);
    let right = snapshot.area.right().min(area.right());
    let bottom = snapshot.area.bottom().min(area.bottom());
    for y in top..bottom {
        for x in left..right {
            let source_index = (y - snapshot.area.y) as usize * snapshot.area.width as usize
                + (x - snapshot.area.x) as usize;
            if let Some(cell) = snapshot.cells.get(source_index) {
                buffer[(x, y)] = cell.clone();
            }
        }
    }
}

fn paint_selection(state: &Interaction, area: Rect, buffer: &mut Buffer) {
    let Some(selection) = state.selection.as_ref() else {
        return;
    };
    let (start, end) = ordered_points(selection);
    let highlight = Style::default()
        .bg(Color::Rgb(52, 96, 112))
        .add_modifier(Modifier::BOLD);
    for y in start.y..=end.y {
        let from = if y == start.y { start.x } else { area.x };
        let to = if y == end.y {
            end.x
        } else {
            area.right().saturating_sub(1)
        };
        for x in from..=to {
            if x >= area.x && x < area.right() && y >= area.y && y < area.bottom() {
                let cell = &mut buffer[(x, y)];
                cell.set_style(cell.style().patch(highlight));
            }
        }
    }
}
