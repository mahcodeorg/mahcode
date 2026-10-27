//! Unit tests for layout calculation.
//! Tests live in this sibling file per the project's mandatory test-separation
//! rule: never at the bottom of `layout.rs`.

use super::*;

use ratatui::layout::Rect;

fn full_area() -> Rect {
    Rect::new(0, 0, 100, 40)
}

#[test]
fn layout_splits_into_body_input_and_status_bands() {
    let areas = layout(full_area(), None);

    // Body: transcript taking the full top height above the input band
    // (40 rows - 4 input - 1 status = 35).
    assert_eq!(areas.transcript, Rect::new(0, 0, 100, 35));
    assert_eq!(areas.side_drawer, None);
    // Input card: 4 rows; status line: 1 row at the very bottom.
    assert_eq!(areas.input, Rect::new(0, 35, 100, 4));
    assert_eq!(areas.status, Rect::new(0, 39, 100, 1));
}

#[test]
fn layout_side_drawer_takes_thirty_percent_of_body() {
    let areas = layout(full_area(), Some(SidePanelMode::Telemetry));

    let drawer = areas.side_drawer.expect("drawer present for a side panel");
    assert_eq!(areas.transcript, Rect::new(0, 0, 70, 35));
    assert_eq!(drawer, Rect::new(70, 0, 30, 35));
    assert_eq!(drawer.x, areas.transcript.x + areas.transcript.width);
    assert_eq!(drawer.y, areas.transcript.y);
    assert_eq!(drawer.height, areas.transcript.height);
}

#[test]
fn layout_hides_drawer_when_no_side_panel() {
    let areas = layout(full_area(), None);
    assert_eq!(areas.transcript.width, full_area().width);
    assert_eq!(areas.side_drawer, None);
}

#[test]
fn layout_clamps_to_small_areas_without_panicking() {
    // 6 rows is exactly body (1) + input (4) + status (1); the body clamps
    // to 1 row.
    let areas = layout(Rect::new(0, 0, 80, 6), None);

    assert_eq!(areas.transcript, Rect::new(0, 0, 80, 1));
    assert_eq!(areas.side_drawer, None);
    assert_eq!(areas.input, Rect::new(0, 1, 80, 4));
    assert_eq!(areas.status, Rect::new(0, 5, 80, 1));
}

#[test]
fn layout_still_splits_body_into_transcript_and_drawer_on_tiny_terminals() {
    let areas = layout(Rect::new(0, 0, 80, 6), Some(SidePanelMode::Telemetry));

    assert_eq!(areas.transcript, Rect::new(0, 0, 56, 1));
    assert_eq!(areas.side_drawer, Some(Rect::new(56, 0, 24, 1)));
}

#[test]
fn modal_rect_is_centered_inside_area() {
    let area = full_area();
    let rect = modal_rect(area, 80, 65, 40, 120, 10, 60);

    assert_eq!(rect.width, 80);
    assert_eq!(rect.height, 26); // 65% of 40 rows
    assert_eq!(rect.x, 10); // (100 - 80) / 2
    assert_eq!(rect.y, 7); // (40 - 26) / 2
}

#[test]
fn modal_rect_clamps_to_min_and_max_bounds() {
    let area = full_area();

    // Percent above max -> clamped down to max_width / max_height.
    let rect = modal_rect(area, 150, 150, 10, 50, 5, 8);
    assert_eq!(rect.width, 50);
    assert_eq!(rect.height, 8);
    assert_eq!(rect.x, 25); // (100 - 50) / 2
    assert_eq!(rect.y, 16); // (40 - 8) / 2

    // Percent below min -> clamped up to min_width / min_height.
    let rect = modal_rect(area, 1, 1, 30, 100, 20, 100);
    assert_eq!(rect.width, 30);
    assert_eq!(rect.height, 20);
}

#[test]
fn modal_rect_never_exceeds_area_bounds() {
    let area = Rect::new(5, 5, 20, 10);
    let rect = modal_rect(area, 100, 100, 0, 1000, 0, 1000);

    assert_eq!(rect, area);
}

#[test]
fn modal_rect_handles_zero_sized_area() {
    let area = Rect::new(0, 0, 0, 0);
    let rect = modal_rect(area, 80, 65, 40, 120, 10, 60);

    assert_eq!(rect, Rect::new(0, 0, 0, 0));
}
