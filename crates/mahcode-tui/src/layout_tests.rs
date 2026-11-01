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
    assert_eq!(areas.sessions_sidebar, Some(Rect::new(0, 2, 28, 38)));
    assert_eq!(areas.chat_panel, Some(Rect::new(28, 2, 72, 38)));
    assert_eq!(areas.transcript, Rect::new(29, 4, 70, 28));
    assert_eq!(areas.side_drawer, None);
    // Input card: 5 rows; gap: 1 row; status line: 1 row at the very bottom.
    assert_eq!(areas.input, Rect::new(29, 33, 70, 5));
    assert_eq!(areas.status, Rect::new(29, 38, 70, 1));
    let sidebar = areas.sessions_sidebar.unwrap();
    let chat = areas.chat_panel.unwrap();
    assert_eq!(sidebar.y, chat.y);
    assert_eq!(sidebar.bottom(), chat.bottom());
    assert_eq!(chat.x, sidebar.right());
}

#[test]
fn right_drawer_keeps_priority_when_there_is_not_room_for_both_panels() {
    let areas = layout(full_area(), Some(SidePanelMode::Telemetry));

    assert_eq!(areas.sessions_sidebar, None);
    assert_eq!(areas.chat_panel, None);
    assert_eq!(areas.transcript, Rect::new(0, 2, 69, 30));
    assert_eq!(areas.side_drawer, Some(Rect::new(70, 2, 30, 36)));
}

#[test]
fn layout_side_drawer_is_28_percent_on_wide_terminals() {
    let areas = layout(Rect::new(0, 0, 200, 40), Some(SidePanelMode::Telemetry));

    let drawer = areas.side_drawer.expect("drawer present for a side panel");
    // The left browser gets 28 columns; the right drawer uses 28% of what remains.
    assert_eq!(areas.header, Rect::new(0, 0, 200, 1));
    assert_eq!(areas.sessions_sidebar, Some(Rect::new(0, 2, 28, 38)));
    assert_eq!(areas.chat_panel, Some(Rect::new(28, 2, 172, 38)));
    assert_eq!(areas.transcript, Rect::new(29, 4, 121, 28));
    assert_eq!(drawer, Rect::new(151, 4, 48, 34));
    assert_eq!(drawer.x, areas.transcript.right() + 1);
    assert_eq!(drawer.y, areas.transcript.y);
    assert_eq!(drawer.bottom(), areas.input.bottom());
    assert_eq!(areas.input.right() + 1, drawer.x);
}

#[test]
fn layout_keeps_sidebar_when_no_right_drawer_is_open() {
    let areas = layout(full_area(), None);
    assert_eq!(areas.sessions_sidebar, Some(Rect::new(0, 2, 28, 38)));
    assert_eq!(areas.chat_panel, Some(Rect::new(28, 2, 72, 38)));
    assert_eq!(areas.transcript.width, 70);
    assert_eq!(areas.side_drawer, None);
    assert_eq!(areas.transcript.y, areas.header.y.saturating_add(4));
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
fn layout_hides_sidebar_and_drawer_on_narrow_terminals() {
    let areas = layout(Rect::new(0, 0, 80, 8), Some(SidePanelMode::Telemetry));

    assert_eq!(areas.header, Rect::new(0, 0, 80, 1));
    assert_eq!(areas.sessions_sidebar, None);
    assert_eq!(areas.transcript, Rect::new(0, 2, 80, 0));
    assert_eq!(areas.side_drawer, None);
}

#[test]
fn sidebar_appears_at_the_minimum_width_threshold() {
    let areas = layout(Rect::new(0, 0, 96, 20), None);
    assert_eq!(areas.sessions_sidebar, Some(Rect::new(0, 2, 28, 18)));
    assert_eq!(areas.chat_panel, Some(Rect::new(28, 2, 68, 18)));
    assert_eq!(areas.transcript.width, 66);
}

#[test]
fn toggling_sidebar_moves_composer_to_chat_and_keeps_question_full_frame() {
    let area = Rect::new(0, 0, 180, 50);
    let shown = layout_with_input_rows_and_sidebar(area, None, 3, true);
    let hidden = layout_with_input_rows_and_sidebar(area, None, 3, false);

    assert!(shown.sessions_sidebar.is_some());
    assert_eq!(hidden.sessions_sidebar, None);
    assert_eq!(shown.chat_panel, Some(Rect::new(28, 2, 152, 48)));
    assert_eq!(shown.input.x, 29);
    assert_eq!(shown.input.width, 150);
    assert_eq!(hidden.input.x, 0);
    assert_eq!(hidden.input.width, 180);
    assert_eq!(shown.header, hidden.header);
    assert_eq!(shown.status.x, 29);
    assert_eq!(shown.sessions_sidebar.unwrap().bottom(), area.bottom());

    let question_popup = modal_rect(area, 80, 65, 40, area.width, 10, area.height);
    assert_eq!(question_popup.x, (area.width - question_popup.width) / 2);
    assert_eq!(question_popup.y, (area.height - question_popup.height) / 2);
}

#[test]
fn sidebar_and_right_drawer_coexist_at_120_columns() {
    let areas = layout(Rect::new(0, 0, 120, 40), Some(SidePanelMode::Telemetry));
    assert_eq!(areas.sessions_sidebar, Some(Rect::new(0, 2, 28, 38)));
    assert_eq!(areas.chat_panel, Some(Rect::new(28, 2, 92, 38)));
    assert_eq!(areas.transcript, Rect::new(29, 4, 59, 28));
    assert_eq!(areas.side_drawer, Some(Rect::new(89, 4, 30, 34)));
    assert_eq!(areas.input, Rect::new(29, 33, 59, 5));
    assert_eq!(areas.input.width, areas.transcript.width);
    assert_eq!(areas.status, Rect::new(29, 38, 90, 1));
}

#[test]
fn right_drawer_reaches_chat_inner_bottom_without_covering_composer() {
    let area = Rect::new(0, 0, 180, 50);

    for wrapped_rows in [1, 4, 12] {
        let areas = layout_with_input_rows_and_sidebar(
            area,
            Some(SidePanelMode::Telemetry),
            wrapped_rows,
            true,
        );
        let drawer = areas.side_drawer.expect("drawer present");
        let chat = areas.chat_panel.expect("framed chat panel present");

        assert_eq!(drawer.y, areas.transcript.y);
        assert_eq!(drawer.bottom(), areas.input.bottom());
        assert_eq!(areas.input.right() + 1, drawer.x);
        assert_eq!(areas.input.x, areas.transcript.x);
        assert_eq!(areas.input.width, areas.transcript.width);
        assert_eq!(areas.transcript.right() + 1, drawer.x);
        assert_eq!(areas.status.bottom(), chat.bottom() - 1);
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
