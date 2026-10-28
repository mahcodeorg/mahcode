use super::{Point, SharedSelection};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Color, Style};

fn snapshot(text: &[&str]) -> (SharedSelection, Rect) {
    let width = text
        .iter()
        .map(|row| row.chars().count())
        .max()
        .unwrap_or(0) as u16;
    let area = Rect::new(4, 7, width, text.len() as u16);
    let mut buffer = Buffer::empty(area);
    for (row, line) in text.iter().enumerate() {
        for (column, character) in line.chars().enumerate() {
            let x = area.x + column as u16;
            let y = area.y + row as u16;
            buffer[(x, y)].set_symbol(&character.to_string());
        }
    }
    let selection = SharedSelection::default();
    selection.capture(area, &mut buffer);
    (selection, area)
}

#[test]
fn selection_preserves_internal_spaces_and_line_breaks_but_trims_row_padding() {
    let (selection, area) = snapshot(&["  alpha  ", "beta gamma "]);
    assert!(selection.begin(Point {
        x: area.x,
        y: area.y
    }));
    assert!(selection.update(Point {
        x: area.right() - 1,
        y: area.bottom() - 1,
    }));
    assert_eq!(
        selection.finish(Point {
            x: area.right() - 1,
            y: area.bottom() - 1,
        }),
        Some("  alpha\nbeta gamma".to_string())
    );
}

#[test]
fn click_does_not_create_a_selection() {
    let (selection, area) = snapshot(&["content"]);
    assert!(selection.begin(Point {
        x: area.x + 1,
        y: area.y,
    }));
    assert_eq!(
        selection.finish(Point {
            x: area.x + 1,
            y: area.y,
        }),
        None
    );
    assert_eq!(selection.selected_text(), None);
}

#[test]
fn render_snapshot_stays_frozen_while_dragging() {
    let (selection, area) = snapshot(&["original"]);
    assert!(selection.begin(Point {
        x: area.x,
        y: area.y,
    }));
    let mut updated = Buffer::empty(area);
    for (column, character) in "replaced".chars().enumerate() {
        updated[(area.x + column as u16, area.y)].set_symbol(&character.to_string());
    }
    selection.capture(area, &mut updated);
    assert_eq!(updated[(area.x, area.y)].symbol(), "o");
    assert_eq!(updated[(area.x + 2, area.y)].symbol(), "i");
    assert_eq!(
        updated[(area.x, area.y)].style().bg,
        Some(Color::Rgb(52, 96, 112))
    );
    assert_eq!(
        selection.finish(Point {
            x: area.x + 2,
            y: area.y,
        }),
        Some("ori".to_string())
    );
    assert_eq!(selection.selected_text(), None);

    let mut after_release = Buffer::empty(area);
    after_release.set_string(area.x, area.y, "replaced", Style::default());
    selection.capture(area, &mut after_release);
    assert_eq!(after_release[(area.x, area.y)].symbol(), "r");
    assert_eq!(
        after_release[(area.x, area.y)].style().bg,
        Some(Color::Reset)
    );
}

#[test]
fn selection_starting_on_a_wide_glyph_continuation_copies_the_glyph() {
    let area = Rect::new(2, 3, 4, 1);
    let mut buffer = Buffer::empty(area);
    buffer.set_string(area.x, area.y, "a界b", Style::default());
    let selection = SharedSelection::default();
    selection.capture(area, &mut buffer);
    assert!(selection.begin(Point {
        x: area.x + 2,
        y: area.y,
    }));
    assert_eq!(
        selection.finish(Point {
            x: area.x + 2,
            y: area.y,
        }),
        None
    );
    assert!(selection.begin(Point {
        x: area.x + 2,
        y: area.y,
    }));
    assert!(selection.update(Point {
        x: area.x + 3,
        y: area.y,
    }));
    assert_eq!(
        selection.finish(Point {
            x: area.x + 3,
            y: area.y,
        }),
        Some("界b".to_string())
    );
}
