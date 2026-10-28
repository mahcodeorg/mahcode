//! Unit tests for the thinking widget.
//! Tests live in this sibling file per the project's mandatory test-separation
//! rule: never at the bottom of `thinking.rs`.

use std::time::Duration;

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

fn cell_symbol(buf: &Buffer, area: Rect, x: u16, y: u16) -> &str {
    let index = (y as usize * area.width as usize) + x as usize;
    buf.content()[index].symbol()
}

fn row_text(buf: &Buffer, area: Rect, y: u16) -> String {
    (0..area.width)
        .map(|x| cell_symbol(buf, area, x, y))
        .collect()
}

#[test]
fn thinking_state_default_has_expected_fields() {
    let state = ThinkingState::default();
    assert!(state.thinking.is_empty());
    assert!(!state.is_active);
    assert!(state.duration.is_none());
    assert!(!state.is_expanded);
}

#[test]
fn thinking_state_new_is_active_and_expanded() {
    let state = ThinkingState::new("let x = 1;".to_string());
    assert_eq!(state.thinking, "let x = 1;");
    assert!(state.is_active);
    assert!(state.duration.is_none());
    assert!(state.is_expanded);
    assert!(state.elapsed().as_secs() < 1);
}

#[test]
fn thinking_state_finish_records_duration() {
    let state = ThinkingState::new("thought".to_string()).finish();
    assert!(!state.is_active);
    assert!(state.duration.is_some());
    assert_eq!(state.elapsed_text(), "0s");
}

#[test]
fn thinking_state_toggle_expand() {
    let mut state = ThinkingState::default();
    assert!(!state.is_expanded);
    state.toggle_expand();
    assert!(state.is_expanded);
    state.toggle_expand();
    assert!(!state.is_expanded);
}

#[test]
fn elapsed_text_formats_minutes_and_seconds() {
    let mut state = ThinkingState {
        duration: Some(Duration::from_secs(75)),
        ..Default::default()
    };
    assert_eq!(state.elapsed_text(), "1m 15s");
    state.duration = Some(Duration::from_secs(5));
    assert_eq!(state.elapsed_text(), "5s");
    state.duration = Some(Duration::from_secs(3661));
    assert_eq!(state.elapsed_text(), "61m 1s");
}

#[test]
fn opencode_duration_text_matches_opencode_locale_rules() {
    let mut state = ThinkingState {
        duration: Some(Duration::from_millis(0)),
        ..Default::default()
    };
    assert_eq!(state.opencode_duration_text(), "0s");
    state.duration = Some(Duration::from_millis(201));
    assert_eq!(state.opencode_duration_text(), "201ms");
    state.duration = Some(Duration::from_millis(4_912));
    assert_eq!(state.opencode_duration_text(), "4.9s");
    state.duration = Some(Duration::from_secs(75));
    assert_eq!(state.opencode_duration_text(), "1m 15s");
}

#[test]
fn thinking_widget_renders_active_header() {
    let state = ThinkingState::new("I am thinking".to_string());
    let widget = ThinkingWidget {
        state: &state,
        theme: &theme(),
        renderer: &renderer(),
    };
    let area = Rect::new(0, 0, 60, 5);
    let buf = render_to_buffer(widget, area);

    let joined: String = buf
        .content()
        .iter()
        .map(|c| c.symbol().to_string())
        .collect();
    assert!(joined.contains("Thinking"));
    assert!(joined.contains("0s"));
    // The first inner cell of row 1 holds the spinner frame.
    let spinner = cell_symbol(&buf, area, 1, 1);
    assert!(
        "⠋⠙⠹⠸⠼⠴⠶⠵".chars().any(|c| spinner == c.to_string()),
        "unexpected spinner symbol: {spinner:?}"
    );
}

#[test]
fn thinking_widget_renders_completed_summary() {
    let state = ThinkingState::new("done".to_string()).finish();
    let widget = ThinkingWidget {
        state: &state,
        theme: &theme(),
        renderer: &renderer(),
    };
    let area = Rect::new(0, 0, 60, 5);
    let buf = render_to_buffer(widget, area);

    let joined: String = buf
        .content()
        .iter()
        .map(|c| c.symbol().to_string())
        .collect();
    assert!(joined.contains("Thought"));
    assert!(joined.contains("0s"));
    assert!(!joined.contains("Thinking"));
    // Check mark replaces the spinner.
    assert!(row_text(&buf, area, 1).contains("✓"));
}

#[test]
fn thinking_widget_renders_expanded_content() {
    let mut state = ThinkingState::new("# A thought\n\nsome content".to_string());
    state.is_expanded = true;
    let widget = ThinkingWidget {
        state: &state,
        theme: &theme(),
        renderer: &renderer(),
    };
    let area = Rect::new(0, 0, 60, 20);
    let buf = render_to_buffer(widget, area);

    let joined: String = buf
        .content()
        .iter()
        .map(|c| c.symbol().to_string())
        .collect();
    assert!(joined.contains("A thought"));
    assert!(joined.contains("some content"));
    // Header remains on the first inner row.
    assert!(row_text(&buf, area, 1).contains("Thinking"));
}

#[test]
fn thinking_widget_collapsed_hides_content() {
    let mut state = ThinkingState::new("secret content".to_string());
    state.is_expanded = false;
    let widget = ThinkingWidget {
        state: &state,
        theme: &theme(),
        renderer: &renderer(),
    };
    let area = Rect::new(0, 0, 60, 10);
    let buf = render_to_buffer(widget, area);

    let joined: String = buf
        .content()
        .iter()
        .map(|c| c.symbol().to_string())
        .collect();
    assert!(!joined.contains("secret content"));
    // Only the completed/active header is shown when collapsed.
    assert!(row_text(&buf, area, 1).contains("Thinking"));
}

#[test]
fn thinking_widget_border_is_active_when_thinking() {
    let state = ThinkingState::new("x".to_string());
    let widget = ThinkingWidget {
        state: &state,
        theme: &theme(),
        renderer: &renderer(),
    };
    let area = Rect::new(0, 0, 20, 5);
    let buf = render_to_buffer(widget, area);
    assert_eq!(buf.content()[0].style().fg, Some(theme().border_active));
}

#[test]
fn thinking_widget_border_is_inactive_when_done() {
    let state = ThinkingState::new("x".to_string()).finish();
    let widget = ThinkingWidget {
        state: &state,
        theme: &theme(),
        renderer: &renderer(),
    };
    let area = Rect::new(0, 0, 20, 5);
    let buf = render_to_buffer(widget, area);
    assert_eq!(buf.content()[0].style().fg, Some(theme().border));
}
