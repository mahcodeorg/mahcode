//! Unit tests for the input widget.
//! Tests live in this sibling file per the project's mandatory test-separation
//! rule: never at the bottom of `input.rs`.

use super::*;

use ratatui::buffer::{Buffer, Cell};
use ratatui::layout::Rect;
use ratatui::style::Modifier;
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
    assert_eq!(state.tick, 0);
    assert_eq!(state.agent_label, "Mahcode-Coder");
    assert_eq!(state.model_label, "WireLLM: Main");
    assert_eq!(state.reasoning_label, "high");
    assert!(state.cursor_visible());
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
fn input_state_tick_drives_cursor_blink() {
    let mut state = InputState::default();
    assert!(state.cursor_visible()); // tick 0: first half of the cycle

    for _ in 0..8 {
        state.tick();
    }
    assert!(!state.cursor_visible()); // tick 8: second half of the cycle

    for _ in 0..8 {
        state.tick();
    }
    assert!(state.cursor_visible()); // tick 16: new cycle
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
    let area = Rect::new(0, 0, 40, 5);
    let buf = render_to_buffer(widget, area);

    let text = all_text(&buf);
    assert!(text.contains("> echo")); // cursor block covers the char at byte 5

    // Prompt is cyan (border_active) bold, placed after the accent bar:
    // the accent bar holds inner column 1, so "> " starts at absolute col 2.
    let prompt_cell = &buf.content()[(area.width as usize) + 2];
    assert_eq!(prompt_cell.symbol(), ">");
    assert_eq!(prompt_cell.fg, theme().border_active);
    assert!(prompt_cell.modifier.contains(Modifier::BOLD));

    // Buffer text starts at absolute col 4; cursor at byte 5 -> col 9, row 1.
    let buffer_cell = &buf.content()[(area.width as usize) + 4];
    assert_eq!(buffer_cell.symbol(), "e");
    let cursor_cell = &buf.content()[(area.width as usize) + 9];
    assert_eq!(cursor_cell.symbol(), "█");
    // Inverted block: text-primary background on background-color foreground.
    assert_eq!(cursor_cell.bg, theme().text_primary);
    assert_eq!(cursor_cell.fg, theme().bg);
    let regular_cell = &buf.content()[(area.width as usize) + 10];
    assert_ne!(cursor_cell.bg, regular_cell.bg);
}

#[test]
fn input_widget_cursor_hidden_when_blink_off() {
    let mut state = InputState {
        buffer: "echo hello".to_string(),
        cursor: 5,
        ..Default::default()
    };
    state.tick = 8; // second half of the blink cycle: cursor hidden
    let widget = InputWidget {
        state: &state,
        theme: &theme(),
        placeholder: "Type a message...",
    };
    let area = Rect::new(0, 0, 40, 5);
    let buf = render_to_buffer(widget, area);

    let cursor_cell = &buf.content()[(area.width as usize) + 9];
    // The character under the cursor shows through undecorated.
    assert_eq!(cursor_cell.symbol(), "h");
    assert_ne!(cursor_cell.bg, theme().text_primary);
    assert!(!all_text(&buf).contains("█"));
}

#[test]
fn input_widget_cursor_at_end_of_buffer() {
    let state = InputState {
        buffer: "hi".to_string(),
        cursor: 2,
        ..Default::default()
    };
    let widget = InputWidget {
        state: &state,
        theme: &theme(),
        placeholder: "Type a message...",
    };
    let area = Rect::new(0, 0, 40, 5);
    let buf = render_to_buffer(widget, area);

    // text_x(2) + prompt(2) + cursor(2) = col 6, row 1.
    let cursor_cell = &buf.content()[(area.width as usize) + 6];
    assert_eq!(cursor_cell.symbol(), "█");
    assert!(all_text(&buf).contains("> hi█"));
}

#[test]
fn input_widget_renders_placeholder_when_empty() {
    let state = InputState {
        tick: 8, // second half of the blink cycle: cursor stays hidden
        ..Default::default()
    };
    let widget = InputWidget {
        state: &state,
        theme: &theme(),
        placeholder: "Type a message...",
    };
    let area = Rect::new(0, 0, 40, 5);
    let buf = render_to_buffer(widget, area);

    let text = all_text(&buf);
    assert!(text.contains("> Type a message..."));
    // Prompt "> " occupies absolute columns 2-3, so the placeholder starts
    // at absolute column 4, row 1.
    let placeholder_cell = &buf.content()[(area.width as usize) + 4];
    assert_eq!(placeholder_cell.fg, theme().text_muted);
    assert_eq!(placeholder_cell.symbol(), "T");
}

#[test]
fn input_widget_border_is_accent_color() {
    let state = InputState::default();
    let widget = InputWidget {
        state: &state,
        theme: &theme(),
        placeholder: "Type a message...",
    };
    let area = Rect::new(0, 0, 20, 5);
    let buf = render_to_buffer(widget, area);
    assert_eq!(buf.content()[0].style().fg, Some(INPUT_ACCENT));
}

#[test]
fn input_widget_renders_left_accent_bar() {
    let state = InputState::default();
    let widget = InputWidget {
        state: &state,
        theme: &theme(),
        placeholder: "Type a message...",
    };
    let area = Rect::new(0, 0, 40, 5);
    let buf = render_to_buffer(widget, area);

    // The accent bar runs down the first inner column (col 1, immediately
    // inside the left border) for every inner row (rows 1..=3).
    for y in 1..4 {
        let cell = &buf.content()[(y * area.width as usize) + 1];
        assert_eq!(cell.symbol(), "│");
        assert_eq!(cell.fg, INPUT_ACCENT);
    }
}

#[test]
fn input_widget_renders_agent_model_reasoning_subline() {
    let state = InputState::default();
    let widget = InputWidget {
        state: &state,
        theme: &theme(),
        placeholder: "Type a message...",
    };
    let area = Rect::new(0, 0, 80, 5);
    let buf = render_to_buffer(widget, area);

    let text = all_text(&buf);
    assert!(text.contains("Mahcode-Coder · WireLLM: Main · high"));

    // Subline is the second inner row (row 2), starting after the accent bar
    // at absolute col 2.
    let subline_row = 2 * area.width as usize;
    let agent_cell = &buf.content()[subline_row + 2];
    assert_eq!(agent_cell.symbol(), "M");
    // Agent name: magenta + bold.
    assert_eq!(agent_cell.fg, INPUT_ACCENT);
    assert!(agent_cell.modifier.contains(Modifier::BOLD));

    // Model name follows "Mahcode-Coder · " (16 display columns).
    let model_col = 2 + "Mahcode-Coder · ".chars().count();
    let model_cell = &buf.content()[subline_row + model_col];
    assert_eq!(model_cell.symbol(), "W");
    // Model name: bright (bold primary) text.
    assert_eq!(model_cell.fg, theme().text_primary);
    assert!(model_cell.modifier.contains(Modifier::BOLD));

    // Reasoning indicator follows the model and a separator.
    let reasoning_col = model_col + "WireLLM: Main".chars().count() + 3;
    let reasoning_cell = &buf.content()[subline_row + reasoning_col];
    assert_eq!(reasoning_cell.symbol(), "h");
    assert_eq!(reasoning_cell.fg, theme().warning);
}

#[test]
fn input_widget_subline_respects_custom_labels() {
    let state = InputState {
        agent_label: "rust-coder".to_string(),
        model_label: "claude-3-7-sonnet".to_string(),
        reasoning_label: "low".to_string(),
        ..Default::default()
    };
    let widget = InputWidget {
        state: &state,
        theme: &theme(),
        placeholder: "Type a message...",
    };
    let area = Rect::new(0, 0, 80, 5);
    let buf = render_to_buffer(widget, area);
    let text = all_text(&buf);
    assert!(text.contains("rust-coder · claude-3-7-sonnet · low"));
}
