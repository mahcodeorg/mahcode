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
/// The screen divides into a one-row header bar at the top, a one-row blank
/// gap below the header (so the session title is not flush against the first
/// chat card), a central body holding the transcript viewport plus an
/// optional right-hand side drawer, a one-row gap, a composer that grows with
/// wrapped input, another one-row gap, and the status line at the bottom.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LayoutAreas {
    /// Top header bar, one row tall: connection dot and the session title.
    pub header: Rect,
    /// Persistent project/session browser. Hidden below 96 columns.
    pub sessions_sidebar: Option<Rect>,
    /// Main transcript viewport (left column), spanning every row below the
    /// header and above the input band. Expands to the full body width when
    /// the side panel is `None`.
    pub transcript: Rect,
    /// Optional right-hand side drawer: 28% of the body width with a 30
    /// column minimum. Present when a side panel mode is active.
    pub side_drawer: Option<Rect>,
    /// Bottom input card: five rows in the standard layout, growing with
    /// wrapped input in the full render path. Contains the buffer and the
    /// `<agent> · <model> · <reasoning>` subline.
    pub input: Rect,
    /// Bottom status line, one row tall: cwd/git branch on the left, token
    /// metric and keybinding hints on the right.
    pub status: Rect,
}

/// Split `area` into header / header gap / body / gap / input / gap / status
/// bands, then split the body into the transcript viewport and an optional
/// side drawer.
///
/// The header takes 1 row, a blank gap takes the next row, the body takes
/// every remaining row above the input band (5 rows), a one-row blank gap
/// separates transcript from input, a one-row blank gap separates input
/// from status line, and finally the status line (1 row).
///
/// With a side panel active the body splits 72% transcript / 28% side
/// drawer, where the drawer is clamped to a minimum of 30 columns so it
/// stays usable on narrow terminals. Without a side panel the transcript
/// takes the full body width.
///
/// # Panics
///
/// Never: [`Layout::split`] returns exactly one rectangle per constraint.
pub fn layout(area: Rect, side_panel: Option<SidePanelMode>) -> LayoutAreas {
    layout_inner(area, side_panel, 5, true)
}

/// Split the screen while allowing the sessions browser to be hidden.
pub fn layout_with_sidebar(
    area: Rect,
    side_panel: Option<SidePanelMode>,
    sidebar_visible: bool,
) -> LayoutAreas {
    layout_inner(area, side_panel, 5, sidebar_visible)
}

/// Split the screen like [`layout`], growing the composer to accommodate
/// wrapped input rows. The transcript retains at least two rows on normal
/// terminal sizes; on very short terminals the composer is clamped to the
/// available height.
pub fn layout_with_input_rows(
    area: Rect,
    side_panel: Option<SidePanelMode>,
    wrapped_input_rows: usize,
) -> LayoutAreas {
    layout_with_input_rows_and_sidebar(area, side_panel, wrapped_input_rows, true)
}

/// Split the screen with a growing composer and optional sessions browser.
pub fn layout_with_input_rows_and_sidebar(
    area: Rect,
    side_panel: Option<SidePanelMode>,
    wrapped_input_rows: usize,
    sidebar_visible: bool,
) -> LayoutAreas {
    let desired_input_height = (wrapped_input_rows.min(u16::MAX as usize) as u16)
        .saturating_add(3)
        .max(5);
    let max_input_height = area.height.saturating_sub(7).max(3);
    let input_height = desired_input_height.min(max_input_height).max(3);
    layout_inner(area, side_panel, input_height, sidebar_visible)
}

fn layout_inner(
    area: Rect,
    side_panel: Option<SidePanelMode>,
    input_height: u16,
    sidebar_visible: bool,
) -> LayoutAreas {
    let bands = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1),            // header bar
            Constraint::Length(1),            // gap below the header
            Constraint::Min(0),               // body: transcript (+ optional side drawer)
            Constraint::Length(1),            // vertical gap between transcript and input card
            Constraint::Length(input_height), // growing input card
            Constraint::Length(1), // vertical gap between input card and bottom status line
            Constraint::Length(1), // status line
        ])
        .split(area);
    let header = bands[0];
    let body = bands[2];
    let input = bands[4];
    let status = bands[6];

    let sidebar_min_width = if side_panel.is_some() { 120 } else { 96 };
    let show_sidebar = sidebar_visible && body.width >= sidebar_min_width;
    let sidebar_width = if show_sidebar { 28.min(body.width) } else { 0 };
    let remaining = body.width.saturating_sub(sidebar_width);
    let show_drawer = side_panel.is_some() && remaining >= 90;
    let drawer_width = if show_drawer {
        ((f64::from(remaining) * 0.28).round() as u16)
            .max(30)
            .min(remaining)
    } else {
        0
    };
    let transcript_width = remaining.saturating_sub(drawer_width);
    let mut constraints = vec![
        Constraint::Length(sidebar_width),
        Constraint::Length(transcript_width),
    ];
    if show_drawer {
        constraints.push(Constraint::Length(drawer_width));
    }
    let parts = Layout::default()
        .direction(Direction::Horizontal)
        .constraints(constraints)
        .split(body);
    let sessions_sidebar = show_sidebar.then_some(parts[0]);
    let transcript = parts[1];
    let side_drawer = if show_drawer { Some(parts[2]) } else { None };

    LayoutAreas {
        header,
        sessions_sidebar,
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
