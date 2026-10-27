//! Unit tests for the input widget.
//! Tests live in this sibling file per the project's mandatory test-separation
//! rule: never at the bottom of `input.rs`.

use super::*;

use ratatui::buffer::{Buffer, Cell};
use ratatui::layout::Rect;
use ratatui::widgets::Widget;

fn theme() -> TuiTheme {
    TuiTheme::dark()
}

fn render_to_buffer<W: Widget>(widget: W, area: Rect) -> Buffer {
    let mut buf = Buffer::filled(area, Cell::from(' '));
    Widget::render(widget, area, &mut buf);
    buf
}

fn all_text(buf: &Buffer) -> String {
    buf.content()
        .iter()
        .map(|cell| cell.symbol().to_string())
        .collect()
}

#[test]
fn input_state_defaults() {
    let state = InputState::default();
    assert!(state.buffer.is_empty());
    assert_eq!(state.cursor, 0);
    assert!(state.history.is_empty());
    assert_eq!(state.history_index, None);
    assert!(state.is_empty());
}

#[test]
fn input_insert_and_cursor_movement() {
    let mut state = InputState::new();
    state.insert_str("abc");
    assert_eq!(state.buffer, "abc");
    assert_eq!(state.cursor, 3);

    state.cursor_left();
    state.cursor_left();
    assert_eq!(state.cursor, 1);

    state.cursor_right();
    assert_eq!(state.cursor, 2);

    // Removes the char before the cursor ('b').
    let removed = state.backspace();
    assert_eq!(removed, Some('b'));
    assert_eq!(state.buffer, "ac");
    assert_eq!(state.cursor, 1);

    // Removes the char under the cursor ('c').
    let removed = state.delete();
    assert_eq!(removed, Some('c'));
    assert_eq!(state.buffer, "a");
    assert_eq!(state.cursor, 1);
}

#[test]
fn input_cursor_stays_on_char_boundaries() {
    let mut state = InputState::new();
    state.insert_str("aé");
    assert_eq!(state.cursor, 3);

    // cursor_left lands on the start of "é" (byte index 1), never inside it.
    state.cursor_left();
    assert_eq!(state.cursor, 1);

    // Backspace removes the char before the cursor ("a"), keeping UTF-8 valid.
    assert_eq!(state.backspace(), Some('a'));
    assert_eq!(state.buffer, "é");
    assert_eq!(state.cursor, 0);

    // Backspace at position 0 is a no-op.
    assert_eq!(state.backspace(), None);
    assert_eq!(state.buffer, "é");

    // Backspace at the end removes the trailing multibyte char.
    let mut state = InputState::new();
    state.insert_str("aé");
    assert_eq!(state.backspace(), Some('é'));
    assert_eq!(state.buffer, "a");
    assert_eq!(state.cursor, 1);

    state.cursor_right();
    assert_eq!(state.cursor, 1); // end of "a"
    assert_eq!(state.delete(), None);
}

#[test]
fn input_submit_returns_and_clears() {
    let mut state = InputState::new();
    state.insert_str("echo hi");
    assert_eq!(state.submit(), Some("echo hi".to_string()));
    assert!(state.is_empty());
    assert_eq!(state.cursor, 0);
    assert_eq!(state.history, vec!["echo hi".to_string()]);
    assert_eq!(state.history_index, None);
}

#[test]
fn input_submit_ignores_blank_lines() {
    let mut state = InputState::new();
    state.insert_str("   ");
    assert_eq!(state.submit(), None);
    assert!(state.history.is_empty());
}

#[test]
fn input_history_navigation() {
    let mut state = InputState::new();
    state.insert_str("first");
    state.submit();
    state.insert_str("second");
    state.submit();

    assert_eq!(state.history_up(), Some("second"));
    assert_eq!(state.buffer, "second");
    assert_eq!(state.cursor, 6);

    assert_eq!(state.history_up(), Some("first"));
    assert_eq!(state.buffer, "first");

    assert_eq!(state.history_down(), Some("second"));
    assert_eq!(state.buffer, "second");

    assert_eq!(state.history_down(), None);
    assert!(state.buffer.is_empty());
    assert_eq!(state.history_index, None);
}

#[test]
fn input_history_up_on_empty_history_is_noop() {
    let mut state = InputState::new();
    assert_eq!(state.history_up(), None);
    assert_eq!(state.history_down(), None);
}

#[test]
fn input_slash_command_detection() {
    let mut state = InputState::new();
    state.insert_str("/help");
    assert_eq!(state.slash_command(), Some("help"));

    let mut state = InputState::new();
    state.insert_str("  /status foo");
    assert_eq!(state.slash_command(), Some("status"));

    let mut state = InputState::new();
    state.insert_str("hello");
    assert_eq!(state.slash_command(), None);

    let mut state = InputState::new();
    state.insert_str("/");
    assert_eq!(state.slash_command(), None);
}

#[test]
fn input_clear_cancels_history_navigation() {
    let mut state = InputState::new();
    state.insert_str("first");
    state.submit();
    state.history_up();
    assert!(!state.buffer.is_empty());
    state.clear();
    assert!(state.is_empty());
    assert_eq!(state.history_index, None);
}

#[test]
fn input_widget_renders_prompt_and_buffer() {
    let state = InputState {
        buffer: "echo hello".to_string(),
        cursor: 5,
        ..Default::default()
    };
    let widget = InputWidget {
        state: &state,
        theme: &theme(),
        placeholder: "Type a message...",
    };
    let area = Rect::new(0, 0, 40, 3);
    let buf = render_to_buffer(widget, area);

    let text = all_text(&buf);
    assert!(text.contains("> echo hello"));

    // Prompt is cyan (border_active).
    assert_eq!(
        buf.content()[0].style().fg,
        Some(theme().border_active)
    );

    // "> " occupies columns 0-1 inside the border, "echo hello" starts at
    // column 2, cursor at byte 5 -> absolute column 3 + 5 = 8, row 1.
    let cursor_cell = &buf.content()[(area.width as usize) + 8];
    // The reversed cursor style differs from a regular character cell.
    let regular_cell = &buf.content()[(area.width as usize) + 9];
    assert_ne!(cursor_cell.style(), regular_cell.style());
}

#[test]
fn input_widget_renders_placeholder_when_empty() {
    let state = InputState::default();
    let widget = InputWidget {
        state: &state,
        theme: &theme(),
        placeholder: "Type a message...",
    };
    let area = Rect::new(0, 0, 40, 3);
    let buf = render_to_buffer(widget, area);

    let text = all_text(&buf);
    assert!(text.contains("> Type a message..."));
    // Placeholder is muted.
    // The prompt "> " occupies inner columns 0-1 (absolute 1-2), so the
    // placeholder starts at absolute column 3, row 1.
    let placeholder_cell = &buf.content()[(area.width as usize) + 3];
    assert_eq!(placeholder_cell.style().fg, Some(theme().text_muted));
    assert_eq!(placeholder_cell.symbol(), "T");
}

#[test]
fn input_widget_border_is_active_color() {
    let state = InputState::default();
    let widget = InputWidget {
        state: &state,
        theme: &theme(),
        placeholder: "Type a message...",
    };
    let area = Rect::new(0, 0, 20, 3);
    let buf = render_to_buffer(widget, area);
    assert_eq!(buf.content()[0].style().fg, Some(theme().border_active));
}
