//! Unit tests for layout calculation.
//! Tests live in this sibling file per the project's mandatory test-separation
//! rule: never at the bottom of `layout.rs`.

use super::*;

use ratatui::layout::Rect;

fn full_area() -> Rect {
    Rect::new(0, 0, 100, 40)
}

#[test]
fn layout_splits_into_header_body_and_input_bands() {
    let areas = layout(full_area(), None);

    // Header: 3 rows at the top.
    assert_eq!(areas.header, Rect::new(0, 0, 100, 3));
    // Body: everything between header and input band.
    assert_eq!(areas.transcript, Rect::new(0, 3, 100, 32));
    // Input band: bottom 5 rows, split into a 4-row input box (border,
    // buffer line, subline, border) and a 1-row keybinding status line.
    assert_eq!(areas.input, Rect::new(0, 35, 100, 4));
    assert_eq!(areas.keybind_status, Rect::new(0, 39, 100, 1));

    assert_eq!(areas.side_drawer, None);
}

#[test]
fn layout_side_drawer_takes_thirty_percent_of_body() {
    let areas = layout(full_area(), Some(SidePanelMode::Telemetry));

    let drawer = areas.side_drawer.expect("drawer present for a side panel");
    assert_eq!(areas.transcript, Rect::new(0, 3, 70, 32));
    assert_eq!(drawer, Rect::new(70, 3, 30, 32));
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
    // 8 rows is exactly header (3) + input band (5); the body clamps to 0.
    let areas = layout(Rect::new(0, 0, 80, 8), None);

    assert_eq!(areas.header, Rect::new(0, 0, 80, 3));
    assert_eq!(areas.side_drawer, None);
    assert_eq!(areas.input, Rect::new(0, 3, 80, 4));
    assert_eq!(areas.keybind_status, Rect::new(0, 7, 80, 1));
}

#[test]
fn header_chunks_tile_the_header_left_to_right() {
    let header = Rect::new(2, 1, 100, 3);
    let chunks = header_chunks(header);

    assert_eq!(chunks.len(), 3);
    assert_eq!(chunks[0].x, 2);
    assert_eq!(chunks[0].width, 33);
    assert_eq!(chunks[1].x, 35);
    assert_eq!(chunks[1].width, 33);
    assert_eq!(chunks[2].x, 68);
    assert_eq!(chunks[2].width, 34);
    assert_eq!(chunks[2].x + chunks[2].width, header.x + header.width);
    for chunk in chunks {
        assert_eq!(chunk.y, 1);
        assert_eq!(chunk.height, 3);
    }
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
