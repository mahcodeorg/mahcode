//! Layout calculation for the full-screen terminal application.
//!
//! This module is pure geometry: it splits a terminal [`Rect`] into the
//! header / body / input / status bands used by [`crate::App`] and computes
//! centered modal popup rectangles. Nothing here touches rendering state,
//! so every function is directly unit-testable.

use ratatui::layout::{Constraint, Direction, Layout, Rect};

use crate::app::SidePanelMode;

/// Computed areas for one full render pass of the TUI.
///
/// The screen divides into a one-row header bar at the top, a central body
/// holding the transcript viewport plus an optional right-hand side drawer
/// (taking every row above the input band), a bottom input card, and a
/// one-row status line at the very bottom.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LayoutAreas {
    /// Top header bar, one row tall: connection dot, session title, and the
    /// active model name right-aligned.
    pub header: Rect,
    /// Main transcript viewport (center/left column), spanning every row
    /// below the header and above the input band.
    pub transcript: Rect,
    /// Optional right-hand side drawer, 30% of the body width. Present when a
    /// side panel mode is active.
    pub side_drawer: Option<Rect>,
    /// Bottom input card: four rows tall — a dark-surface card with a single
    /// left accent border holding the buffer and the
    /// `<agent> · <model> · <reasoning>` subline on the bottom row.
    pub input: Rect,
    /// Bottom status line, one row tall: cwd/git branch on the left, token
    /// metric and keybinding hints on the right.
    pub status: Rect,
}

/// Split `area` into header / body / input / status bands, then split the
/// body into the transcript viewport and an optional 30% side drawer.
///
/// The header takes 1 row, the body every remaining row above the input
/// band (4 rows) and the status line (1 row).
///
/// # Panics
///
/// Never: [`Layout::split`] returns exactly one rectangle per constraint.
pub fn layout(area: Rect, side_panel: Option<SidePanelMode>) -> LayoutAreas {
    let bands = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1), // header bar
            Constraint::Min(0),    // body: transcript (+ optional side drawer)
            Constraint::Length(4), // input card
            Constraint::Length(1), // status line
        ])
        .split(area);
    let header = bands[0];
    let body = bands[1];
    let bottom = bands[2];
    let status = bands[3];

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

    let input = bottom;

    LayoutAreas {
        header,
        transcript,
        side_drawer,
        input,
        status,
    }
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
