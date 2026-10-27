//! Unit tests for command modals.
//! Tests live in this sibling file per the project's mandatory test-separation
//! rule: never at the bottom of `modals.rs`.

use super::*;

use crate::modal_rect;
use ratatui::buffer::{Buffer, Cell};
use ratatui::layout::Rect;
use ratatui::widgets::Widget;

fn theme() -> TuiTheme {
    TuiTheme::dark()
}

fn render_modal(modal: &TuiModal, area: Rect) -> Buffer {
    let mut buf = Buffer::filled(area, Cell::from(' '));
    let widget = ModalWidget {
        modal,
        theme: &theme(),
        filter: "",
        selected: 0,
    };
    Widget::render(widget, area, &mut buf);
    buf
}

fn buf_text(buf: &Buffer) -> String {
    buf.content()
        .iter()
        .map(|cell| cell.symbol().to_string())
        .collect()
}

#[test]
fn question_state_defaults_to_empty_single_choice() {
    let state = QuestionState::default();
    assert!(state.title.is_empty());
    assert!(state.prompt.is_empty());
    assert!(state.options.is_empty());
    assert!(!state.multi);
    assert!(state.selected.is_empty());
    assert!(state.buffer.is_empty());
    assert_eq!(state.cursor, 0);
}

#[test]
fn question_state_single_constructor() {
    let state = QuestionState::single("Pick one", "Prompt?", vec!["a".to_string(), "b".to_string()]);
    assert_eq!(state.title, "Pick one");
    assert_eq!(state.prompt, "Prompt?");
    assert_eq!(state.options, vec!["a", "b"]);
    assert!(!state.multi);
    assert!(!state.is_selected(0));
    assert!(!state.is_selected(1));
}

#[test]
fn question_state_buffer_editing_is_utf8_safe() {
    let mut state = QuestionState::default();
    state.insert_char('é');
    state.insert_char('n');
    assert_eq!(state.buffer, "én");
    assert_eq!(state.backspace(), Some('n'));
    assert_eq!(state.buffer, "é");
    assert_eq!(state.backspace(), Some('é'));
    assert_eq!(state.buffer, "");
    assert_eq!(state.backspace(), None);
}

#[test]
fn help_modal_renders_keybindings_cheatsheet() {
    let buf = render_modal(&TuiModal::Help, Rect::new(0, 0, 60, 20));
    let text = buf_text(&buf);

    assert!(text.contains("Keybindings"));
    assert!(text.contains("↑/↓"));
    assert!(text.contains("scroll transcript"));
    assert!(text.contains("Esc x 2"));
    assert!(text.contains("abort current run"));
    assert!(text.contains("?"));
    assert!(text.contains("Tab"));
    assert!(text.contains("Slash commands:"));
}

#[test]
fn help_modal_clears_backdrop_around_content() {
    let area = Rect::new(0, 0, 60, 20);
    let mut buf = Buffer::filled(area, Cell::from('█'));
    let widget = ModalWidget {
        modal: &TuiModal::Help,
        theme: &theme(),
        filter: "",
        selected: 0,
    };
    Widget::render(widget, area, &mut buf);

    // The popup is centered: width 48 at x=6, height 13 at y=3.
    let popup = modal_rect(area, 80, 65, 40, 60, 10, 20);
    assert_eq!(popup, Rect::new(6, 3, 48, 13));

    // Title cell is drawn over the cleared backdrop.
    assert_eq!(buf.content()[(4 * area.width as usize) + 7].symbol(), "K");
    // An interior cell below the content (last inner row) is blank.
    assert_eq!(
        buf.content()[(14 * area.width as usize) + 20].symbol(),
        " "
    );
}

#[test]
fn model_picker_highlights_selected_row() {
    let area = Rect::new(0, 0, 60, 20);

    let buf = render_modal(&TuiModal::ModelPicker, area);
    let text = buf_text(&buf);
    assert!(text.contains("▶ anthropic · claude-3-5-sonnet"));
    assert!(!text.contains("▶ openai · gpt-4o"));
    assert!(text.contains("openai · gpt-4o"));

    // selected indexes into the filtered row list.
    let widget = ModalWidget {
        modal: &TuiModal::ModelPicker,
        theme: &theme(),
        filter: "",
        selected: 2,
    };
    let mut buf = Buffer::filled(area, Cell::from(' '));
    Widget::render(widget, area, &mut buf);
    assert!(buf_text(&buf).contains("▶ gemini · gemini-2.5-pro"));
}

#[test]
fn model_picker_filter_line_renders_when_filtered() {
    let widget = ModalWidget {
        modal: &TuiModal::ModelPicker,
        theme: &theme(),
        filter: "claude",
        selected: 0,
    };
    let mut buf = Buffer::filled(Rect::new(0, 0, 60, 20), Cell::from(' '));
    Widget::render(widget, Rect::new(0, 0, 60, 20), &mut buf);
    assert!(buf_text(&buf).contains("Filter: claude"));
}

#[test]
fn sessions_modal_shows_project_tags() {
    let buf = render_modal(&TuiModal::Sessions, Rect::new(0, 0, 60, 20));
    let text = buf_text(&buf);
    assert!(text.contains("sess-0001 · project mahcode"));
    assert!(text.contains("sess-0002 · project web"));
    assert!(text.contains("sess-0003 · project docs"));
}

#[test]
fn overseer_modal_shows_recipe_toggles() {
    let buf = render_modal(&TuiModal::Overseer, Rect::new(0, 0, 60, 20));
    let text = buf_text(&buf);
    assert!(text.contains("[x]  watcher"));
    assert!(text.contains("[ ]  onstop"));
    assert!(text.contains("[x]  compact"));
}

#[test]
fn question_modal_renders_prompt_options_and_buffer() {
    let state = QuestionState::single(
        "Pick a theme",
        "Theme:",
        vec!["light".to_string(), "dark".to_string()],
    );
    let buf = render_modal(&TuiModal::Question(state.clone()), Rect::new(0, 0, 60, 20));
    let text = buf_text(&buf);
    assert!(text.contains("Pick a theme"));
    assert!(text.contains("Theme:"));
    assert!(text.contains("[ ]  light"));
    assert!(text.contains("[ ]  dark"));

    let mut state = state;
    state.selected.push(1);
    let buf = render_modal(&TuiModal::Question(state), Rect::new(0, 0, 60, 20));
    assert!(buf_text(&buf).contains("[x]  dark"));

    // Write-in buffer renders on the bottom input line.
    let mut state = QuestionState::single("Q", "P?", vec![]);
    state.insert_char('a');
    state.insert_char('b');
    let buf = render_modal(&TuiModal::Question(state), Rect::new(0, 0, 60, 20));
    assert!(buf_text(&buf).contains("> ab"));
}

#[test]
fn modal_title_falls_back_to_variant_name() {
    let buf = render_modal(&TuiModal::Question(QuestionState::default()), Rect::new(0, 0, 60, 20));
    assert!(buf_text(&buf).contains("Question"));

    let buf = render_modal(&TuiModal::Overseer, Rect::new(0, 0, 60, 20));
    assert!(buf_text(&buf).contains("Overseer Recipes"));
}
