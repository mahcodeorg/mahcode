//! Unit tests for the tool card widget.
//! Tests live in this sibling file per the project's mandatory test-separation
//! rule: never at the bottom of `tool_card.rs`.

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
fn tool_card_state_default_has_expected_fields() {
    let state = ToolCardState::default();
    assert!(state.tool_name.is_empty());
    assert!(state.output.is_none());
    assert!(!state.is_error);
    assert!(!state.is_expanded);
}

#[test]
fn tool_card_state_bash_defaults() {
    let state = ToolCardState::bash("echo hi".to_string());
    assert_eq!(state.tool_name, "bash");
    assert_eq!(state.command(), Some("echo hi"));
    assert_eq!(state.arguments.get("command").and_then(|v| v.as_str()), Some("echo hi"));
    assert!(state.output.is_none());
    assert!(!state.is_error);
    assert!(!state.is_expanded);
}

#[test]
fn tool_card_state_constructors() {
    let read = ToolCardState::read("Cargo.toml");
    assert_eq!(read.tool_name, "read");
    assert_eq!(read.path(), Some("Cargo.toml"));

    let write = ToolCardState::write("out.txt");
    assert_eq!(write.tool_name, "write");
    assert_eq!(write.path(), Some("out.txt"));

    let edit = ToolCardState::edit("a.txt", "-old\n+new".to_string());
    assert_eq!(edit.tool_name, "edit");
    assert_eq!(edit.path(), Some("a.txt"));

    let sub = ToolCardState::subagent("researcher", "find bugs".to_string());
    assert_eq!(sub.tool_name, "subagent");
    assert_eq!(
        sub.arguments.get("task").and_then(|v| v.as_str()),
        Some("find bugs")
    );
}

#[test]
fn tool_card_state_chaining() {
    let state = ToolCardState::bash("x")
        .with_output("ok".to_string())
        .with_error();
    assert_eq!(state.output.as_deref(), Some("ok"));
    assert!(state.is_error);
}

#[test]
fn tool_card_title_shows_status_icon_and_argument() {
    // Completed read card shows the path.
    let read = ToolCardState::read("Cargo.toml").with_output("content".to_string());
    let widget = ToolCardWidget {
        state: &read,
        theme: &theme(),
        renderer: &renderer(),
    };
    let buf = render_to_buffer(widget, Rect::new(0, 0, 80, 6));
    let text = all_text(&buf);
    assert!(text.contains("✓ read Cargo.toml"));

    // Running bash card shows just the tool name with the running icon.
    let running = ToolCardState::bash("echo hi");
    let widget = ToolCardWidget {
        state: &running,
        theme: &theme(),
        renderer: &renderer(),
    };
    let buf = render_to_buffer(widget, Rect::new(0, 0, 80, 3));
    let text = all_text(&buf);
    assert!(text.contains("● bash"));

    // Error edit card shows the error icon.
    let errored = ToolCardState::edit("a.txt", "".to_string()).with_error();
    let widget = ToolCardWidget {
        state: &errored,
        theme: &theme(),
        renderer: &renderer(),
    };
    let buf = render_to_buffer(widget, Rect::new(0, 0, 80, 3));
    let text = all_text(&buf);
    assert!(text.contains("✗ edit"));
}

#[test]
fn tool_card_output_truncates_after_five_lines() {
    let mut state = ToolCardState::bash("ls").with_output(
        "a.txt\nb.txt\nc.txt\nd.txt\ne.txt\nf.txt\n".to_string(),
    );
    state.toggle_expand();
    let widget = ToolCardWidget {
        state: &state,
        theme: &theme(),
        renderer: &renderer(),
    };
    let buf = render_to_buffer(widget, Rect::new(0, 0, 80, 20));
    let text = all_text(&buf);
    assert!(text.contains("a.txt"));
    assert!(text.contains("e.txt"));
    assert!(!text.contains("f.txt"));
    assert!(text.contains("... (+2 more lines)"));
}

#[test]
fn tool_card_state_toggle_expand() {
    let mut state = ToolCardState::bash("x");
    assert!(!state.is_expanded);
    state.toggle_expand();
    assert!(state.is_expanded);
    state.toggle_expand();
    assert!(!state.is_expanded);
}

#[test]
fn tool_card_widget_renders_bash_card() {
    let state = ToolCardState::bash("echo hello");
    let widget = ToolCardWidget {
        state: &state,
        theme: &theme(),
        renderer: &renderer(),
    };
    let area = Rect::new(0, 0, 60, 6);
    let buf = render_to_buffer(widget, area);

    let text = all_text(&buf);
    assert!(text.contains("bash"));
    assert!(text.contains("$ echo hello"));
    assert!(text.contains("● bash"));
}

#[test]
fn tool_card_widget_border_is_danger_on_error() {
    let state = ToolCardState::bash("x").with_error();
    let widget = ToolCardWidget {
        state: &state,
        theme: &theme(),
        renderer: &renderer(),
    };
    let area = Rect::new(0, 0, 20, 5);
    let buf = render_to_buffer(widget, area);
    assert_eq!(buf.content()[0].style().fg, Some(theme().danger));
}

#[test]
fn tool_card_widget_renders_output_when_expanded() {
    let mut state = ToolCardState::bash("ls").with_output("a.txt\nb.txt\nc.txt".to_string());
    state.toggle_expand();
    let widget = ToolCardWidget {
        state: &state,
        theme: &theme(),
        renderer: &renderer(),
    };
    let area = Rect::new(0, 0, 80, 20);
    let buf = render_to_buffer(widget, area);

    let text = all_text(&buf);
    assert!(text.contains("$ ls"));
    assert!(text.contains("stdout"));
    assert!(text.contains("a.txt"));
    assert!(text.contains("b.txt"));
    assert!(text.contains("c.txt"));
}

#[test]
fn tool_card_widget_hides_output_when_collapsed() {
    let state = ToolCardState::bash("ls").with_output("secret".to_string());
    let widget = ToolCardWidget {
        state: &state,
        theme: &theme(),
        renderer: &renderer(),
    };
    let area = Rect::new(0, 0, 80, 10);
    let buf = render_to_buffer(widget, area);

    let text = all_text(&buf);
    assert!(!text.contains("secret"));
    assert!(text.contains("hidden"));
}

#[test]
fn tool_card_widget_diff_colors() {
    let state = ToolCardState::edit("a.txt", "")
        .with_output("-removed line\n+added line\n context".to_string());
    let widget = ToolCardWidget {
        state: &state,
        theme: &theme(),
        renderer: &renderer(),
    };
    let area = Rect::new(0, 0, 80, 10);
    let buf = render_to_buffer(widget, area);

    let mut found_removed = false;
    let mut found_added = false;
    for cell in buf.content() {
        let symbol = cell.symbol();
        if symbol == "-" {
            assert_eq!(cell.style().fg, Some(theme().danger));
            found_removed = true;
        } else if symbol == "+" {
            assert_eq!(cell.style().fg, Some(theme().success));
            found_added = true;
        }
    }
    assert!(found_removed, "expected a removed diff line");
    assert!(found_added, "expected an added diff line");
}

#[test]
fn tool_card_widget_renders_subagent() {
    let state = ToolCardState::subagent("researcher", "find bugs".to_string());
    let widget = ToolCardWidget {
        state: &state,
        theme: &theme(),
        renderer: &renderer(),
    };
    let area = Rect::new(0, 0, 80, 6);
    let buf = render_to_buffer(widget, area);

    let text = all_text(&buf);
    assert!(text.contains("subagent"));
    assert!(text.contains("researcher"));
    assert!(text.contains("find bugs"));
}
