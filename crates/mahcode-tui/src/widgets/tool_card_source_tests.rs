//! Source wrapping regressions kept separate from the main tool-card suite.

use super::*;

use ratatui::buffer::CellWidth;
use serde_json::json;

#[test]
fn write_card_shows_written_contents_immediately() {
    let mut state = ToolCardState {
        tool_name: "write".into(),
        arguments: json!({ "path": "secret.txt", "content": "private contents" }),
        output: Some("private contents".into()),
        ..Default::default()
    };
    state.toggle_expand();
    let widget = ToolCardWidget {
        state: &state,
        theme: &theme(),
        renderer: &renderer(),
    };
    let buf = render_to_buffer(widget, Rect::new(0, 0, 80, 6));
    let text = all_text(&buf);
    assert!(text.contains("← Write secret.txt"));
    assert!(text.contains("private contents"));
}

#[test]
fn edit_card_shows_the_complete_diff_without_expansion() {
    let patch = (0..12)
        .map(|line| format!("-removed {line}\n+added {line}"))
        .collect::<Vec<_>>()
        .join("\n");
    let state = ToolCardState::edit("src/main.rs", patch);
    let widget = ToolCardWidget {
        state: &state,
        theme: &theme(),
        renderer: &renderer(),
    };
    let text = all_text(&render_to_buffer(widget, Rect::new(0, 0, 100, 40)));

    assert!(text.contains("← Edit src/main.rs"));
    assert!(text.contains("- removed 11"));
    assert!(text.contains("+ added 11"));
    assert!(!text.contains("click to expand"));
}

#[test]
fn wrapping_preserves_indentation_tabs_and_wide_graphemes() {
    let source = "    \tconst label = \"界界 e\u{301} 世界\"; // tail_marker";
    let expanded_tab = "        const label = \"界界 e\u{301} 世界\"; // tail_marker";
    for width in [9, 17, 80] {
        let rows = wrap_source_line(source, width);
        assert_eq!(rows.concat(), expanded_tab);
        assert!(
            rows.iter()
                .all(|row| usize::from(row.cell_width()) <= width)
        );
    }
    let narrow = wrap_source_line(source, 9);
    assert!(narrow[0].starts_with("        "));
    assert!(narrow.iter().any(|row| row.contains("e\u{301}")));
    assert_eq!(wrap_source_line("12345678\tX", 5).concat(), "12345678    X");
}

#[test]
fn write_card_wraps_long_code_without_dropping_indentation_or_wide_text() {
    let content = "    let label = \"界界界\"; const trailing_value = \"preserved_tail\";";
    let state = ToolCardState {
        arguments: json!({ "path": "src/main.rs", "content": content }),
        ..ToolCardState::write("src/main.rs")
    };
    let widget = ToolCardWidget {
        state: &state,
        theme: &theme(),
        renderer: &renderer(),
    };
    for width in [18, 80] {
        let lines = widget.render_lines(width);
        let source_rows = &lines[2..lines.len() - 1];
        let displayed = source_rows
            .iter()
            .map(|line| line.spans.last().unwrap().content.trim_end())
            .collect::<String>();
        assert_eq!(displayed, content);
        assert!(
            source_rows
                .iter()
                .all(|line| line.width() <= usize::from(width))
        );
        assert!(
            source_rows[0]
                .spans
                .last()
                .unwrap()
                .content
                .starts_with("    ")
        );
    }
}

#[test]
fn edit_diff_wraps_long_source_lines_at_narrow_and_wide_viewports() {
    let old = "    const label = \"界界界\"; const original_tail = \"old_preserved_tail\";";
    let new = "    const label = \"界界界\"; const replacement_tail = \"new_preserved_tail\";";
    let state = ToolCardState {
        tool_name: "edit".into(),
        arguments: json!({ "path": "src/main.rs", "old_string": old, "new_string": new }),
        ..ToolCardState::default()
    };
    let widget = ToolCardWidget {
        state: &state,
        theme: &theme(),
        renderer: &renderer(),
    };
    for width in [24, 100] {
        let lines = widget.render_lines(width);
        let visible = lines.iter().map(Line::to_string).collect::<String>();
        assert!(visible.contains("preserved_tail"));
        assert!(visible.contains("new_preserved"));
        assert!(visible.contains("tail"));
        assert!(visible.contains("界界界"));
        assert!(lines.iter().all(|line| line.width() <= usize::from(width)));
    }
}

#[test]
fn split_diff_markers_do_not_shift_leading_tab_stops() {
    let state = ToolCardState {
        tool_name: "edit".into(),
        arguments: json!({
            "path": "src/main.rs",
            "old_string": "\tconst value = \"old\";",
            "new_string": "\tconst value = \"new\";"
        }),
        ..ToolCardState::default()
    };
    let widget = ToolCardWidget {
        state: &state,
        theme: &theme(),
        renderer: &renderer(),
    };
    let lines = widget.render_lines(100);
    let first_diff_row = &lines[3];

    assert!(first_diff_row.spans[1].content.starts_with("-     const"));
    assert!(first_diff_row.spans[3].content.starts_with("+     const"));
    assert!(lines.iter().all(|line| line.width() <= 100));
}

#[test]
fn very_narrow_write_cards_drop_the_gutter_and_keep_wide_glyphs_in_bounds() {
    let state = ToolCardState {
        arguments: json!({ "path": "a", "content": "界" }),
        ..ToolCardState::write("a")
    };
    let widget = ToolCardWidget {
        state: &state,
        theme: &theme(),
        renderer: &renderer(),
    };
    for width in 1..=7 {
        let lines = widget.render_lines(width);
        let content = &lines[2];
        assert!(lines.iter().all(|line| line.width() <= usize::from(width)));
        assert!(!content.spans.last().unwrap().content.trim().is_empty());
    }
    assert_eq!(wrap_source_line("界", 1), vec!["�"]);
    assert_eq!(wrap_source_line("界", 2), vec!["界"]);
}
