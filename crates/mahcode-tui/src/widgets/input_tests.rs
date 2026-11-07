//! Unit tests for the input widget.
//! Tests live in this sibling file per the project's mandatory test-separation
//! rule: never at the bottom of `input.rs`.

use super::*;

#[test]
fn model_label_includes_provider_and_model_name() {
    assert_eq!(format_model_label("wirellm", "Main"), "WireLLM / Main");
    assert_eq!(format_model_label("openai", "GPT-4o"), "OpenAI / GPT-4o");
    assert_eq!(format_model_label("custom", "Model X"), "custom / Model X");
}

#[test]
fn model_label_handles_missing_provider() {
    assert_eq!(format_model_label("", "Model X"), "Model X");
}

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
    assert_eq!(state.agent_label, "Code");
    assert_eq!(state.model_label, "");
    assert_eq!(state.reasoning_label, "high");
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
fn input_widget_renders_buffer_without_prompt() {
    let state = InputState {
        buffer: "echo hello".to_string(),
        cursor: 5,
        ..Default::default()
    };
    let widget = InputWidget {
        state: &state,
        theme: &theme(),
        view_only: false,
    };
    let area = Rect::new(0, 0, 40, 5);
    let buf = render_to_buffer(widget, area);

    let text = all_text(&buf);
    // No `>` prompt and no placeholder text.
    assert!(!text.contains("> "));
    assert!(!text.contains("Type a message..."));
    // The cursor overwrites the character at byte 5 ('l').
    assert!(text.contains("echo █ello"));

    // Card geometry: left border at col 0, LEFT_PAD=2 padding columns, so
    // the buffer starts at absolute col 3 on row 1 (top padding row 0).
    let first_char = &buf.content()[(area.width as usize) + 3];
    assert_eq!(first_char.symbol(), "e");

    // Buffer text starts at absolute col 3; cursor at byte 5 -> col 8, row 1.
    let cursor_cell = &buf.content()[(area.width as usize) + 8];
    assert_eq!(cursor_cell.symbol(), "█");
    // Steady vivid-cyan caret: foreground is the theme accent color.
    assert_eq!(cursor_cell.fg, theme().accent);
}

#[test]
fn input_widget_caret_at_end_of_buffer() {
    let state = InputState {
        buffer: "hi".to_string(),
        cursor: 2,
        ..Default::default()
    };
    let widget = InputWidget {
        state: &state,
        theme: &theme(),
        view_only: false,
    };
    let area = Rect::new(0, 0, 40, 5);
    let buf = render_to_buffer(widget, area);

    // text_x(3) + cursor(2) = col 5, row 1.
    let cursor_cell = &buf.content()[(area.width as usize) + 5];
    assert_eq!(cursor_cell.symbol(), "█");
    assert_eq!(cursor_cell.fg, theme().accent);
    assert!(all_text(&buf).contains("hi█"));
}

#[test]
fn input_widget_caret_on_empty_buffer() {
    let state = InputState::default();
    let widget = InputWidget {
        state: &state,
        theme: &theme(),
        view_only: false,
    };
    let area = Rect::new(0, 0, 40, 5);
    let buf = render_to_buffer(widget, area);

    // The caret sits at the compact left padding even with an empty buffer.
    let cursor_cell = &buf.content()[(area.width as usize) + 3];
    assert_eq!(cursor_cell.symbol(), "█");
    assert_eq!(cursor_cell.fg, theme().accent);
}

#[test]
fn input_widget_card_has_dark_surface_background() {
    let state = InputState::default();
    let widget = InputWidget {
        state: &state,
        theme: &theme(),
        view_only: false,
    };
    let area = Rect::new(0, 0, 40, 5);
    let buf = render_to_buffer(widget, area);

    // Every cell of the card carries the dark surface background.
    for cell in buf.content().iter() {
        assert_eq!(cell.bg, BOX_BG);
    }
}

#[test]
fn input_widget_has_single_left_accent_border() {
    let state = InputState::default();
    let widget = InputWidget {
        state: &state,
        theme: &theme(),
        view_only: false,
    };
    let area = Rect::new(0, 0, 40, 5);
    let buf = render_to_buffer(widget, area);

    // Left border: one accent column at x = 0 for every row.
    for y in 0..area.height {
        let cell = &buf.content()[(y as usize) * (area.width as usize)];
        assert_eq!(cell.symbol(), "│");
        assert_eq!(cell.fg, theme().accent);
        assert!(cell.modifier.contains(Modifier::BOLD));
    }

    // Col 0 is the border; cols 1..=LEFT_PAD are padding, not border.
    let border_cell = &buf.content()[area.width as usize];
    assert_eq!(border_cell.symbol(), "│");
    let padding_cell = &buf.content()[(area.width as usize) + 1];
    assert_eq!(padding_cell.symbol(), " ");
    assert_eq!(padding_cell.bg, BOX_BG);
}

#[test]
fn input_widget_renders_agent_model_reasoning_subline() {
    let state = InputState::default();
    let widget = InputWidget {
        state: &state,
        theme: &theme(),
        view_only: false,
    };
    let area = Rect::new(0, 0, 80, 5);
    let buf = render_to_buffer(widget, area);

    let text = all_text(&buf);
    assert!(text.contains("Code · high"));

    // Subline sits on the bottom row inside the card (row 3 of a 5-row
    // area: top padding row 1, text rows 1-2, subline row 3, bottom pad
    // row 4), starting after the left border and LEFT_PAD columns (col 3).
    let subline_row = 3 * area.width as usize;
    let agent_cell = &buf.content()[subline_row + 3];
    assert_eq!(agent_cell.symbol(), "C");
    // Agent name: magenta + bold.
    assert_eq!(agent_cell.fg, AGENT_NAME_COLOR);
    assert!(agent_cell.modifier.contains(Modifier::BOLD));

    // With no configured model, reasoning follows the agent label directly.
    let reasoning_col = 3 + "Code · ".chars().count();
    let reasoning_cell = &buf.content()[subline_row + reasoning_col];
    assert_eq!(reasoning_cell.symbol(), "h");
    assert_eq!(reasoning_cell.fg, theme().warning);
}

#[test]
fn input_widget_subline_has_bottom_padding() {
    let state = InputState::default();
    let widget = InputWidget {
        state: &state,
        theme: &theme(),
        view_only: false,
    };
    let area = Rect::new(0, 0, 80, 5);
    let buf = render_to_buffer(widget, area);

    // Row 4 is bottom padding: nothing but the left border and blank cells.
    let bottom_pad_row = 4 * area.width as usize;
    for col in 1..area.width as usize {
        let cell = &buf.content()[bottom_pad_row + col];
        assert_eq!(cell.symbol(), " ");
        assert_eq!(cell.bg, BOX_BG);
    }
    let text = all_text(&buf);
    assert!(text.contains("Code · high"));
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
        view_only: false,
    };
    let area = Rect::new(0, 0, 80, 5);
    let buf = render_to_buffer(widget, area);
    let text = all_text(&buf);
    assert!(text.contains("rust-coder · claude-3-7-sonnet · low"));
}

#[test]
fn input_widget_small_area_renders_without_panicking() {
    let _state = InputState::default();
    // Below the minimum size: nothing is rendered, no panic.
    let _ = render_input_on(Rect::new(0, 0, 2, 2));
    let _ = render_input_on(Rect::new(0, 0, 1, 5));
    let _ = render_input_on(Rect::new(0, 0, 5, 1));
}

/// Builds an `InputWidget` over an empty buffer and renders it into a fresh
/// `Buffer` of `area` size. State and widget live entirely inside this
/// function, so the widget's borrow never escapes.
fn render_input_on(area: Rect) -> Buffer {
    let state = InputState::default();
    let widget = InputWidget {
        state: &state,
        theme: &theme(),
        view_only: false,
    };
    let mut buf = Buffer::filled(area, Cell::from(' '));
    Widget::render(widget, area, &mut buf);
    buf
}

#[test]
fn input_widget_view_only_renders_placeholder_instead_of_buffer() {
    let state = InputState {
        buffer: "secret".to_string(),
        ..Default::default()
    };
    let widget = InputWidget {
        state: &state,
        theme: &theme(),
        view_only: true,
    };
    let area = Rect::new(0, 0, 40, 5);
    let buf = render_to_buffer(widget, area);
    let text = all_text(&buf);

    // View-only shows the placeholder even though the buffer holds text:
    // nothing can be typed or sent while inspecting a child subagent.
    assert!(text.contains("[Subagent session: view-only]"));
    assert!(!text.contains("secret"));
    // No caret is drawn while view-only.
    assert!(!text.contains("█"));
}

#[test]
fn input_widget_view_only_has_muted_border() {
    let state = InputState::default();
    let widget = InputWidget {
        state: &state,
        theme: &theme(),
        view_only: true,
    };
    let area = Rect::new(0, 0, 40, 5);
    let buf = render_to_buffer(widget, area);

    // Border is the muted border color, not the active accent color.
    for y in 0..area.height {
        let cell = &buf.content()[(y as usize) * (area.width as usize)];
        assert_eq!(cell.symbol(), "│");
        assert_eq!(cell.fg, theme().border);
    }
}

#[test]
fn input_navigation_and_deletion_shortcuts() {
    let mut state = InputState::new();
    state.insert_str("hello world foo");
    assert_eq!(state.cursor, 15);

    // Option+Left (cursor_word_left)
    state.cursor_word_left();
    assert_eq!(state.cursor, 12);
    assert_eq!(&state.buffer[state.cursor..], "foo");

    state.cursor_word_left();
    assert_eq!(state.cursor, 6);
    assert_eq!(&state.buffer[state.cursor..], "world foo");

    // Option+Right (cursor_word_right)
    state.cursor_word_right();
    assert_eq!(state.cursor, 11);

    // Home / End
    state.cursor_home();
    assert_eq!(state.cursor, 0);

    state.cursor_end();
    assert_eq!(state.cursor, 15);

    // Option+Backspace (delete_word_left)
    state.delete_word_left();
    assert_eq!(state.buffer, "hello world ");
    assert_eq!(state.cursor, 12);

    // Cmd+Backspace (delete_to_beginning)
    state.delete_to_beginning();
    assert_eq!(state.buffer, "");
    assert_eq!(state.cursor, 0);
}

#[test]
fn delete_word_left_ignores_punctuation_and_deletes_to_space() {
    let mut state = InputState::new();
    state.insert_str("foo,bar buzz");
    // At end of "foo,bar buzz", delete_word_left should delete "buzz"
    state.delete_word_left();
    assert_eq!(state.buffer, "foo,bar ");
    assert_eq!(state.cursor, 8);

    // Another press deletes "foo,bar " (with punctuation included)
    state.delete_word_left();
    assert_eq!(state.buffer, "");
    assert_eq!(state.cursor, 0);

    // Multiple trailing spaces then a word with complex symbols
    state.insert_str("prefix https://example.com/a/b.png   ");
    state.delete_word_left();
    assert_eq!(state.buffer, "prefix ");
    assert_eq!(state.cursor, 7);
}

#[test]
fn paste_badge_insertion_pads_surrounding_spaces() {
    let mut state = InputState::new();
    state.insert_str("prefix");
    state.insert_paste("/path/to/my_image.png");
    // Should pad leading and trailing spaces around the badge
    assert_eq!(state.buffer, "prefix /path/to/my_image.png ");
    assert_eq!(state.pasted_ranges.len(), 1);
    assert_eq!(state.pasted_ranges[0].kind, PastedKind::Image);
    assert_eq!(state.pasted_ranges[0].start, 7);
    assert_eq!(state.pasted_ranges[0].end, 7 + "/path/to/my_image.png".len());

    // Appending text immediately follows the space
    state.insert_str("after");
    assert_eq!(state.buffer, "prefix /path/to/my_image.png after");
}

#[test]
fn compact_paste_token_stays_visible_while_cursor_moves_and_reveals_on_edit() {
    let payload = "x".repeat(260);
    let mut state = InputState::new();
    state.insert_paste(&payload);
    state.cursor_left();
    state.cursor_left();

    let widget = InputWidget {
        state: &state,
        theme: &theme(),
        view_only: false,
    };
    let rendered = widget.wrapped_input(80).0;
    let display = rendered
        .iter()
        .flat_map(|line| line.spans.iter())
        .map(|span| span.content.as_ref())
        .collect::<String>();
    assert!(display.contains("[Pasted ~1 lines]"));
    assert!(!display.contains(&payload));

    state.insert_char('!');
    let widget = InputWidget {
        state: &state,
        theme: &theme(),
        view_only: false,
    };
    let display = widget
        .wrapped_input(80)
        .0
        .iter()
        .flat_map(|line| line.spans.iter())
        .map(|span| span.content.as_ref())
        .collect::<String>();
    assert!(!display.contains("[Pasted ~1 lines]"));
    assert!(display.contains(&"x".repeat(258)));
}

#[test]
fn composer_leaves_right_padding_after_wrapped_input() {
    let state = InputState {
        buffer: "a long prompt that wraps across the composer".to_string(),
        cursor: 44,
        ..Default::default()
    };
    let area = Rect::new(0, 0, 24, 7);
    let buf = render_to_buffer(
        InputWidget {
            state: &state,
            theme: &theme(),
            view_only: false,
        },
        area,
    );

    for y in 1..=3 {
        assert_eq!(buf[(area.width - 1, y)].symbol(), " ");
    }
}

#[test]
fn input_widget_cursor_aligns_with_multibyte_utf8_russian_text() {
    let mut state = InputState::new();
    // "а пофыва": 7 Cyrillic letters (2 bytes each) + 1 space (1 byte) = 15 bytes, 8 terminal columns.
    state.insert_str("а пофыва");
    assert_eq!(state.cursor, 15);

    let area = Rect::new(0, 0, 40, 5);
    let buf = render_to_buffer(
        InputWidget {
            state: &state,
            theme: &theme(),
            view_only: false,
        },
        area,
    );

    // Content starts at x = 3 (1 border + 2 LEFT_PAD), y = 1.
    // After 8 columns ("а пофыва"), the block caret must be at x = 3 + 8 = 11, NOT 3 + 15 = 18.
    let row = area.width as usize;
    assert_eq!(buf.content()[row + 3].symbol(), "а");
    assert_eq!(buf.content()[row + 10].symbol(), "а");
    assert_eq!(buf.content()[row + 11].symbol(), "█");
    assert_eq!(buf.content()[row + 11].fg, theme().accent);
    assert_eq!(buf.content()[row + 18].symbol(), " ");

    // Moving cursor left by one Cyrillic character steps back 2 bytes, 1 column (x = 10).
    state.cursor_left();
    assert_eq!(state.cursor, 13);
    let buf2 = render_to_buffer(
        InputWidget {
            state: &state,
            theme: &theme(),
            view_only: false,
        },
        area,
    );
    assert_eq!(buf2.content()[row + 10].symbol(), "█");
}

#[test]
fn input_widget_wraps_a_long_message_into_multiple_rows() {
    let phrase = "Use Zod, Joi, or class-validator ";
    let state = InputState {
        buffer: phrase.repeat(8),
        cursor: phrase.len() * 8,
        ..Default::default()
    };
    let widget = InputWidget {
        state: &state,
        theme: &theme(),
        view_only: false,
    };

    let (lines, _) = widget.wrapped_input(40);
    assert!(
        lines.len() >= 6,
        "long composer input wraps: {}",
        lines.len()
    );
}
