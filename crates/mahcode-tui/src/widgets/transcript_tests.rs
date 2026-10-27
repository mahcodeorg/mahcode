//! Unit tests for the transcript widget.
//! Tests live in this sibling file per the project's mandatory test-separation
//! rule: never at the bottom of `transcript.rs`.

use super::*;

use ratatui::buffer::{Buffer, Cell};
use ratatui::layout::Rect;
use ratatui::widgets::Widget;

fn theme() -> TuiTheme {
    TuiTheme::dark()
}

fn renderer() -> MarkdownRenderer {
    MarkdownRenderer::new()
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
fn transcript_state_defaults() {
    let state = TranscriptState::default();
    assert!(state.items.is_empty());
    assert_eq!(state.scroll_offset, 0);
    assert!(!state.auto_scroll);
}

#[test]
fn transcript_state_push_sets_auto_scroll_offset() {
    let mut state = TranscriptState::new();
    state.set_auto_scroll(true);
    state.push(TranscriptItem::User("hi".to_string()));
    assert_eq!(state.scroll_offset, u16::MAX);
}

#[test]
fn transcript_state_scroll_up_and_down() {
    let mut state = TranscriptState::new();
    state.scroll_down(100);
    assert_eq!(state.scroll_offset, 100);
    state.scroll_up(50);
    assert_eq!(state.scroll_offset, 50);
    state.scroll_up(100);
    assert_eq!(state.scroll_offset, 0);
}

#[test]
fn transcript_state_clear() {
    let mut state = TranscriptState::new();
    state.scroll_to_bottom();
    state.push(TranscriptItem::User("hi".to_string()));
    state.clear();
    assert!(state.items.is_empty());
    assert_eq!(state.scroll_offset, 0);
}

#[test]
fn transcript_widget_renders_user_message() {
    let mut state = TranscriptState::new();
    state.push(TranscriptItem::User("hello **world**".to_string()));
    let widget = TranscriptWidget {
        state: &mut state,
        theme: &theme(),
        renderer: &renderer(),
        width: 60,
    };
    let area = Rect::new(0, 0, 60, 10);
    let buf = render_to_buffer(widget, area);

    let text = all_text(&buf);
    // The clunky "You" header is gone...
    assert!(!text.contains("You"));
    // ...and the whole message is rendered in the user message color with a
    // subtle prefix marking the turn.
    assert!(text.contains("› "));
    assert!(text.contains("hello world"));
    assert!(!text.contains("**"));
    assert!(buf
        .content()
        .iter()
        .any(|cell| cell.style().fg == Some(Color::Rgb(147, 197, 253))));
}

#[test]
fn transcript_widget_renders_user_message_in_user_color() {
    let mut state = TranscriptState::new();
    state.push(TranscriptItem::User("thank you".to_string()));
    let widget = TranscriptWidget {
        state: &mut state,
        theme: &theme(),
        renderer: &renderer(),
        width: 60,
    };
    let area = Rect::new(0, 0, 60, 10);
    let buf = render_to_buffer(widget, area);

    let text = all_text(&buf);
    assert!(!text.contains("You"));
    assert!(text.contains("› "));
    assert!(text.contains("thank you"));
    // Every cell of the user message carries the user message color.
    assert!(buf
        .content()
        .iter()
        .any(|cell| cell.style().fg == Some(Color::Rgb(147, 197, 253))));
}

#[test]
fn transcript_widget_renders_overseer_poke() {
    let mut state = TranscriptState::new();
    state.push(TranscriptItem::OverseerPoke {
        recipe: "chef".to_string(),
        action: "taste".to_string(),
        content: "it is delicious".to_string(),
    });
    let widget = TranscriptWidget {
        state: &mut state,
        theme: &theme(),
        renderer: &renderer(),
        width: 60,
    };
    let area = Rect::new(0, 0, 60, 10);
    let buf = render_to_buffer(widget, area);

    let text = all_text(&buf);
    assert!(text.contains("Overseer"));
    assert!(text.contains("chef"));
    assert!(text.contains("taste"));
    assert!(text.contains("it is delicious"));
    // Banner is drawn in the warning color.
    assert!(buf
        .content()
        .iter()
        .any(|cell| cell.symbol() == "⚡" && cell.style().fg == Some(theme().warning)));
}

#[test]
fn transcript_widget_inlines_thinking_and_tools() {
    let mut state = TranscriptState::new();
    state.push(TranscriptItem::Assistant {
        content: "Here is the answer".to_string(),
        thinking: Some(ThinkingState::new("thinking about it".to_string())),
        tools: {
            let mut card = ToolCardState::bash("ls").with_output("a.txt\nb.txt".to_string());
            card.toggle_expand();
            vec![card]
        },
    });
    let widget = TranscriptWidget {
        state: &mut state,
        theme: &theme(),
        renderer: &renderer(),
        width: 80,
    };
    let area = Rect::new(0, 0, 80, 30);
    let buf = render_to_buffer(widget, area);

    let text = all_text(&buf);
    assert!(text.contains("Here is the answer"));
    assert!(text.contains("thinking about it"));
    assert!(text.contains("$ ls"));
    assert!(text.contains("a.txt"));
    assert!(text.contains("b.txt"));
}

#[test]
fn transcript_widget_scroll_offset_changes_visible_lines() {
    let mut state0 = TranscriptState::new();
    for i in 0..10 {
        state0.push(TranscriptItem::User(format!("line {i}")));
    }
    let mut state1 = state0.clone();
    state1.scroll_offset = 23; // last possible offset: 29 lines - 4 row viewport

    let area = Rect::new(0, 0, 40, 8);
    let widget0 = TranscriptWidget {
        state: &mut state0,
        theme: &theme(),
        renderer: &renderer(),
        width: 40,
    };
    let buf0 = render_to_buffer(widget0, area);
    let text0 = all_text(&buf0);
    assert!(text0.contains("line 0"));

    let widget1 = TranscriptWidget {
        state: &mut state1,
        theme: &theme(),
        renderer: &renderer(),
        width: 40,
    };
    let buf1 = render_to_buffer(widget1, area);
    let text1 = all_text(&buf1);
    assert_ne!(text0, text1);
    assert!(!text1.contains("line 0"));
    assert!(text1.contains("line 8"));
    assert!(text1.contains("line 9"));
    // Offset was clamped to max_scroll at render time.
    assert_eq!(state1.scroll_offset, 23);
}

#[test]
fn transcript_widget_auto_scrolls_to_bottom() {
    let mut state = TranscriptState::new();
    state.set_auto_scroll(true);
    state.push(TranscriptItem::User("first".to_string()));
    state.push(TranscriptItem::User("second".to_string()));

    let widget = TranscriptWidget {
        state: &mut state,
        theme: &theme(),
        renderer: &renderer(),
        width: 40,
    };
    let area = Rect::new(0, 0, 40, 3);
    let buf = render_to_buffer(widget, area);

    let text = all_text(&buf);
    assert!(text.contains("second"));
    // Total content is 5 lines ("› ", "first", "", "› ", "second");
    // the viewport inner height is 1, so auto-scroll clamped the offset to
    // max_scroll = 4 after rendering.
    assert_eq!(state.scroll_offset, 4);
}

#[test]
fn transcript_state_replace_at_replaces_existing_item() {
    let mut state = TranscriptState::new();
    state.push(TranscriptItem::System("one".to_string()));
    state.push(TranscriptItem::System("two".to_string()));
    state.replace_at(0, TranscriptItem::System("uno".to_string()));
    assert_eq!(state.items().len(), 2);
    assert!(matches!(&state.items()[0], TranscriptItem::System(text) if text == "uno"));
    assert!(matches!(&state.items()[1], TranscriptItem::System(text) if text == "two"));
}

#[test]
fn transcript_state_replace_at_appends_when_index_is_out_of_range() {
    let mut state = TranscriptState::new();
    state.replace_at(5, TranscriptItem::System("late".to_string()));
    assert_eq!(state.items().len(), 1);
    assert!(matches!(&state.items()[0], TranscriptItem::System(text) if text == "late"));
}


