//! Unit tests for layout calculation.
//! Tests live in this sibling file per the project's mandatory test-separation
//! rule: never at the bottom of `layout.rs`.

use super::*;

use ratatui::layout::Rect;

fn full_area() -> Rect {
    Rect::new(0, 0, 100, 40)
}

#[test]
fn layout_splits_into_header_body_input_and_status_bands() {
    let areas = layout(full_area(), None);

    // Header: 1 row at the very top, then a 1-row gap below it.
    assert_eq!(areas.header, Rect::new(0, 0, 100, 1));
    // Body: transcript below the header gap
    // (40 rows - 1 header - 1 header gap - 1 gap above input - 5 input - 1 gap below input - 1 status = 30),
    // starting at row 2.
    assert_eq!(areas.transcript, Rect::new(0, 2, 100, 30));
    assert_eq!(areas.side_drawer, None);
    // Input card: 5 rows; gap: 1 row; status line: 1 row at the very bottom.
    assert_eq!(areas.input, Rect::new(0, 33, 100, 5));
    assert_eq!(areas.status, Rect::new(0, 39, 100, 1));
}

#[test]
fn layout_side_drawer_takes_twenty_eight_percent_of_body() {
    let areas = layout(full_area(), Some(SidePanelMode::Telemetry));

    let drawer = areas.side_drawer.expect("drawer present for a side panel");
    assert_eq!(areas.header, Rect::new(0, 0, 100, 1));
    // 28% of 100 columns is 28, clamped up to the 30 column minimum.
    assert_eq!(areas.transcript, Rect::new(0, 2, 70, 30));
    assert_eq!(drawer, Rect::new(70, 2, 30, 30));
    assert_eq!(drawer.x, areas.transcript.x + areas.transcript.width);
    assert_eq!(drawer.y, areas.transcript.y);
    assert_eq!(drawer.height, areas.transcript.height);
}

#[test]
fn layout_side_drawer_is_28_percent_on_wide_terminals() {
    let areas = layout(Rect::new(0, 0, 200, 40), Some(SidePanelMode::Telemetry));

    let drawer = areas.side_drawer.expect("drawer present for a side panel");
    // 28% of 200 columns is 56, above the 30 column minimum.
    assert_eq!(areas.header, Rect::new(0, 0, 200, 1));
    assert_eq!(areas.transcript, Rect::new(0, 2, 144, 30));
    assert_eq!(drawer, Rect::new(144, 2, 56, 30));
    assert_eq!(drawer.x, areas.transcript.x + areas.transcript.width);
    assert_eq!(drawer.y, areas.transcript.y);
    assert_eq!(drawer.height, areas.transcript.height);
}

#[test]
fn layout_hides_drawer_when_no_side_panel() {
    let areas = layout(full_area(), None);
    assert_eq!(areas.transcript.width, full_area().width);
    assert_eq!(areas.side_drawer, None);
    // The transcript starts below the header and its 1-row gap.
    assert_eq!(areas.transcript.y, areas.header.y.saturating_add(2));
}

#[test]
fn layout_clamps_to_small_areas_without_panicking() {
    // 8 rows: header (1) + header gap (1) + body (0) + gap (1) + input (4)
    // + status (1) = 8 rows minimum.
    let areas = layout(Rect::new(0, 0, 80, 8), None);

    assert_eq!(areas.header, Rect::new(0, 0, 80, 1));
    assert_eq!(areas.side_drawer, None);
    assert_eq!(areas.input.width, 80);
    assert_eq!(areas.status, Rect::new(0, 7, 80, 1));
}

#[test]
fn layout_still_splits_body_into_transcript_and_drawer_on_tiny_terminals() {
    let areas = layout(Rect::new(0, 0, 80, 8), Some(SidePanelMode::Telemetry));

    assert_eq!(areas.header, Rect::new(0, 0, 80, 1));
    // 28% of 80 is 22, clamped up to the 30 column minimum; body shrinks to 0
    // rows once the header gap is accounted for.
    assert_eq!(areas.transcript, Rect::new(0, 2, 50, 0));
    assert_eq!(areas.side_drawer, Some(Rect::new(50, 2, 30, 0)));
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
fn modal_rect_clamps_to_maximums_even_when_percent_fits() {
    let area = full_area();
    // 60% of 100 columns is 60, but the modal clamps to max_width 68 —
    // 60 < 68 so no clamp; height 50% of 40 is 20, clamped to max 16.
    let rect = modal_rect(area, 60, 50, 40, 68, 10, 16);
    assert_eq!(rect.width, 60);
    assert_eq!(rect.height, 16);
    assert_eq!(rect.x, 20); // (100 - 60) / 2
    assert_eq!(rect.y, 12); // (40 - 16) / 2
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
    let rect = modal_rect(area, 80, 65, 40, 120, 10, 16);

    assert_eq!(rect, Rect::new(0, 0, 0, 0));
}

#[test]
fn layout_grows_the_composer_for_wrapped_input() {
    let short = layout_with_input_rows(full_area(), None, 1);
    let wrapped = layout_with_input_rows(full_area(), None, 4);

    assert_eq!(short.input.height, 5);
    assert_eq!(wrapped.input.height, 7);
    assert!(wrapped.transcript.height < short.transcript.height);
    assert_eq!(wrapped.status, short.status);
}
