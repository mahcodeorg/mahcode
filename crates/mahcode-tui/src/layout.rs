//! Layout calculation for the full-screen terminal application.
//!
//! This module is pure geometry: it splits a terminal [`Rect`] into the
//! header / transcript / side-drawer / input bands used by [`crate::App`]
//! and computes centered modal popup rectangles. Nothing here touches
//! rendering state, so every function is directly unit-testable.

use ratatui::layout::{Constraint, Direction, Layout, Rect};

use crate::app::SidePanelMode;

/// Computed areas for one full render pass of the TUI.
///
/// The screen divides into a top header band, a central body holding the
/// transcript viewport plus an optional right-hand side drawer, and a bottom
/// band holding the input widget and a keybinding status line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LayoutAreas {
    /// Top header strip: connection status chip, active model tag, overseer
    /// status pill.
    pub header: Rect,
    /// Main transcript viewport (center/left column).
    pub transcript: Rect,
    /// Optional right-hand side drawer, 30% of the body width. Present when a
    /// side panel mode is active.
    pub side_drawer: Option<Rect>,
    /// Bottom input box: four rows tall — a dark-surface card with a single
    /// left accent border holding the prompt and buffer, plus the
    /// `<agent> · <model> · <reasoning>` subline on the bottom row.
    pub input: Rect,
    /// Keybinding status line beneath the input, one row tall.
    pub keybind_status: Rect,
}

/// Split `area` into header / body / input bands, then split the body into
/// the transcript viewport and an optional 30% side drawer.
///
/// The header is 3 rows tall, the input band 5 rows (a 4-row input card
/// including the subline plus the keybinding status line), and the body
/// takes every remaining row.
///
/// # Panics
///
/// Never: [`Layout::split`] returns exactly one rectangle per constraint.
pub fn layout(area: Rect, side_panel: Option<SidePanelMode>) -> LayoutAreas {
    let bands = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(3), // header
            Constraint::Min(0),    // body
            Constraint::Length(5), // input box (4 rows with border incl. subline) + keybinding status (1 row)
        ])
        .split(area);
    let header = bands[0];
    let body = bands[1];
    let bottom = bands[2];

    let (transcript, side_drawer) = match side_panel {
        Some(_) => {
            let parts = Layout::default()
                .direction(Direction::Horizontal)
                .constraints([Constraint::Percentage(70), Constraint::Percentage(30)])
                .split(body);
            (parts[0], Some(parts[1]))
        }
        None => (body, None),
    };

    let bottom_parts = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(4), Constraint::Length(1)])
        .split(bottom);
    let input = bottom_parts[0];
    let keybind_status = bottom_parts[1];

    LayoutAreas {
        header,
        transcript,
        side_drawer,
        input,
        keybind_status,
    }
}

/// Split the header area into three chips laid out left to right: connection
/// status, active model tag, overseer status pill.
///
/// # Panics
///
/// Never: [`Layout::split`] returns exactly one rectangle per constraint.
pub fn header_chunks(area: Rect) -> [Rect; 3] {
    let chunks = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Percentage(33),
            Constraint::Percentage(33),
            Constraint::Percentage(34),
        ])
        .split(area);
    [chunks[0], chunks[1], chunks[2]]
}

/// Compute a centered rectangular chunk for a modal popup inside `area`.
///
/// `width_percent` and `height_percent` size the popup relative to `area`;
/// the result is clamped to `min_width`/`max_width` and `min_height`/
/// `max_height` (columns / rows) and never exceeds `area` itself.
pub fn modal_rect(
    area: Rect,
    width_percent: u16,
    height_percent: u16,
    min_width: u16,
    max_width: u16,
    min_height: u16,
    max_height: u16,
) -> Rect {
    let width = area
        .width
        .saturating_mul(width_percent)
        .div_euclid(100)
        .clamp(min_width, max_width)
        .min(area.width);
    let height = area
        .height
        .saturating_mul(height_percent)
        .div_euclid(100)
        .clamp(min_height, max_height)
        .min(area.height);
    let x = area.x + (area.width.saturating_sub(width)) / 2;
    let y = area.y + (area.height.saturating_sub(height)) / 2;
    Rect::new(x, y, width, height)
}

#[cfg(test)]
#[path = "layout_tests.rs"]
mod layout_tests;
