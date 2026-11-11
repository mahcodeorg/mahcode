//! Unit tests for command modals.
//! Tests live in this sibling file per the project's mandatory test-separation
//! rule: never at the bottom of `modals.rs`.

use super::*;

use crate::modal_rect;
use ratatui::buffer::{Buffer, Cell};
use ratatui::layout::Rect;
use ratatui::widgets::{Block, Borders, Padding, Widget};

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
        available_sessions: &[],
        available_models: &[],
        favorite_models: &[],
        tick: 0,
        chat_area: None,
        cwd: "",
        show_current_project_only: false,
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
    let state = QuestionState::single(
        "Pick one",
        "Prompt?",
        vec!["a".to_string(), "b".to_string()],
    );
    assert_eq!(state.title, "Pick one");
    assert_eq!(state.prompt, "Prompt?");
    assert_eq!(
        state
            .options
            .iter()
            .map(|option| option.label.as_str())
            .collect::<Vec<_>>(),
        vec!["a", "b"]
    );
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
fn structured_question_selects_recommended_options_and_composes_answer() {
    let mut state = QuestionState::from_prompt(
        "Choose tools",
        "Which tools should be used?",
        vec![
            QuestionOption::new("read").with_description("Inspect source files"),
            QuestionOption::new("test").recommended(),
            QuestionOption::new("clippy").recommended(),
        ],
        true,
    );

    assert_eq!(state.selected, vec![1, 2]);
    assert_eq!(state.focused, 1);
    assert_eq!(
        state.preview_answer(),
        "Selected options:\n- test\n- clippy"
    );

    state.insert_char('c');
    state.insert_char('u');
    state.insert_char('s');
    state.insert_char('t');
    state.insert_char('o');
    state.insert_char('m');
    assert_eq!(
        state.take_answer().as_deref(),
        Some("Selected options:\n- test\n- clippy\n\nFree-text answer:\ncustom")
    );
}

#[test]
fn structured_question_renders_descriptions_and_recommendation_badges() {
    let state = QuestionState::from_prompt(
        "Choose tools",
        "Which tools?",
        vec![
            QuestionOption::new("read").with_description("Inspect source files"),
            QuestionOption::new("test").recommended(),
        ],
        false,
    );
    let text = buf_text(&render_modal(
        &TuiModal::Question(state),
        Rect::new(0, 0, 80, 24),
    ));

    assert!(text.contains("Inspect source files"));
    assert!(text.contains("Recommended"));
    assert!(text.contains("type custom answer"));
}

#[test]
fn question_choice_markers_show_selection_separately_from_focus() {
    let mut state = QuestionState::from_prompt(
        "Choose modes",
        "Which modes?",
        vec![QuestionOption::new("safe"), QuestionOption::new("fast")],
        true,
    );
    state.selected.push(0);
    state.focused = 1;

    let text = buf_text(&render_modal(
        &TuiModal::Question(state),
        Rect::new(0, 0, 80, 24),
    ));

    assert!(text.contains("  [x] 1. safe"));
    assert!(text.contains("› [ ] 2. fast"));
}

#[test]
fn question_footer_fits_35_and_40_column_terminals() {
    let state = QuestionState::single("Choose", "Which mode?", vec!["safe".into()]);
    for (width, expected) in [
        (35, "↓move Enter toggle Tab:review"),
        (40, "↓ move Enter toggle Tab review"),
    ] {
        let text = buf_text(&render_modal(
            &TuiModal::Question(state.clone()),
            Rect::new(0, 0, width, 16),
        ));
        assert!(
            text.contains(expected),
            "footer clipped at width {width}: {text}"
        );

        let mut preview = state.clone();
        preview.preview = true;
        let text = buf_text(&render_modal(
            &TuiModal::Question(preview),
            Rect::new(0, 0, width, 16),
        ));
        let expected_preview = if width == 35 {
            "Tab edit Enter send"
        } else {
            "Tab edit  Enter submit  Esc back"
        };
        assert!(
            text.contains(expected_preview),
            "preview footer clipped at width {width}: {text}"
        );
    }

    let multi = QuestionState::from_prompt(
        "Choose",
        "Which modes?",
        vec![QuestionOption::new("safe"), QuestionOption::new("fast")],
        true,
    );
    let text = buf_text(&render_modal(
        &TuiModal::Question(multi),
        Rect::new(0, 0, 40, 16),
    ));
    assert!(text.contains("Enter toggle"));
}

#[test]
fn single_choice_footer_explains_enter_toggle_in_wide_layout() {
    let state = QuestionState::single("Choose", "Which mode?", vec!["safe".into()]);
    let text = buf_text(&render_modal(
        &TuiModal::Question(state),
        Rect::new(0, 0, 80, 16),
    ));

    assert!(text.contains("Enter toggle"));
}

#[test]
fn delete_confirmation_uses_confirm_footer_and_action_focus_without_toggle_markers() {
    let mut state = QuestionState::single(
        "Delete session",
        "Delete this session?",
        vec!["Yes, delete permanently".into(), "No, cancel".into()],
    );
    state.mode = crate::modals::QuestionMode::Confirmation;
    state.focused = 0;

    let text = buf_text(&render_modal(
        &TuiModal::Question(state),
        Rect::new(0, 0, 80, 24),
    ));

    assert!(text.contains("› 1. Yes, delete permanently"));
    assert!(!text.contains("[ ]"));
    assert!(text.contains("↑↓ choose Enter confirm Esc cancel"));
    assert!(!text.contains("Tab review"));
    assert!(!text.contains("Enter toggle"));
}

#[test]
fn immediate_text_entry_uses_save_footer_without_question_controls() {
    let mut state = QuestionState::single("Enter API key", "API key", Vec::new());
    state.mode = crate::modals::QuestionMode::TextEntry;
    state.buffer = "secret".into();

    let text = buf_text(&render_modal(
        &TuiModal::Question(state),
        Rect::new(0, 0, 80, 24),
    ));

    assert!(text.contains("Type answer Enter save Esc cancel"));
    assert!(text.contains("secret"));
    assert!(!text.contains("Enter toggle"));
    assert!(!text.contains("Tab review"));
    assert!(!text.contains("Type your own answer"));
}

#[test]
fn question_footer_keeps_preview_hint_at_narrow_widths() {
    for width in [30, 25] {
        let text = buf_text(&render_modal(
            &TuiModal::Question(QuestionState::single(
                "Choose",
                "Which mode?",
                vec!["safe".into()],
            )),
            Rect::new(0, 0, width, 16),
        ));
        assert!(
            text.contains("Tab"),
            "preview hint clipped at width {width}: {text}"
        );
    }
}

#[test]
fn structured_question_navigation_toggle_and_single_recommendation_work() {
    let mut state = QuestionState::from_prompt(
        "Choose one",
        "Pick a mode",
        vec![
            QuestionOption::new("safe"),
            QuestionOption::new("fast").recommended(),
            QuestionOption::new("thorough").recommended(),
        ],
        false,
    );

    assert_eq!(state.selected, vec![1]);
    state.move_focus(1);
    assert_eq!(state.focused, 2);
    assert_eq!(state.selected, vec![1], "arrows move focus only");
    state.toggle_focused();
    assert!(
        state.selected == vec![2],
        "Enter selects the focused choice"
    );
    state.move_focus(20);
    assert_eq!(state.focused, 3, "custom-answer row follows the options");
    state.move_focus(-20);
    assert_eq!(state.focused, 0);
    assert_eq!(state.selected, vec![2]);
    state.move_focus(20);
    state.cursor_visible = true;
    assert_eq!(state.focused, state.options.len());
    assert_eq!(
        state.selected,
        vec![2],
        "custom row preserves selected choice"
    );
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
        available_sessions: &[],
        available_models: &[],
        favorite_models: &[],
        tick: 0,
        chat_area: None,
        cwd: "",
        show_current_project_only: false,
    };
    Widget::render(widget, area, &mut buf);

    // The popup is centered: width 48 at x=6, height 13 at y=3.
    let popup = modal_rect(area, 80, 65, 40, 60, 10, 20);
    assert_eq!(popup, Rect::new(6, 3, 48, 13));

    // Title cell is drawn over the cleared backdrop: the header line is the
    // first inner row of the popup (inside the 2-col x 1-row modal padding).
    let inner = Block::default()
        .borders(Borders::ALL)
        .padding(Padding::new(2, 2, 1, 1))
        .inner(popup);
    assert_eq!(
        buf.content()[(inner.y as usize) * area.width as usize + inner.x as usize].symbol(),
        "K"
    );
    // An interior cell below the content (last inner row) is blank.
    assert_eq!(buf.content()[(14 * area.width as usize) + 20].symbol(), " ");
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
    assert!(text.contains("1. light"));
    assert!(text.contains("2. dark"));
    assert!(text.contains("Tab review"));

    let mut state = state;
    state.selected.push(1);
    state.focused = 1;
    let buf = render_modal(&TuiModal::Question(state), Rect::new(0, 0, 60, 20));
    assert!(buf_text(&buf).contains("2. dark"));

    // Write-in buffer renders on the bottom input line.
    let mut state = QuestionState::single("Q", "P?", vec![]);
    state.insert_char('a');
    state.insert_char('b');
    let buf = render_modal(&TuiModal::Question(state), Rect::new(0, 0, 60, 20));
    assert!(buf_text(&buf).contains("> ab"));
}

#[test]
fn question_custom_answer_row_is_focusable_and_shows_a_blinking_input() {
    let mut state = QuestionState::from_prompt(
        "Question",
        "What should I do?",
        vec![QuestionOption::new("first"), QuestionOption::new("second")],
        false,
    );
    state.move_focus(20);
    state.cursor_visible = true;
    assert_eq!(state.focused, state.options.len());
    let area = Rect::new(0, 0, 80, 24);
    let visible = render_modal(&TuiModal::Question(state.clone()), area);
    let text = buf_text(&visible);
    assert!(text.contains("› 3. Type your own answer"));
    assert!(text.contains("█"));
    state.cursor_visible = false;
    let hidden = render_modal(&TuiModal::Question(state), area);
    assert!(!buf_text(&hidden).contains("█"));
}

#[test]
fn question_preview_formats_choices_and_free_text_on_separate_rows() {
    let mut state = QuestionState::from_prompt(
        "Question",
        "What should I do?",
        vec![QuestionOption::new("Build a CLI calculator")],
        false,
    );
    state.selected.push(0);
    state.buffer = "good it works".to_string();
    state.cursor = state.buffer.len();
    state.preview = true;
    let area = Rect::new(0, 0, 100, 30);
    let popup = question_modal::question_rect(area, &state);
    let buf = render_modal(&TuiModal::Question(state), area);
    let lines = (popup.y..popup.y + popup.height)
        .map(|y| {
            (popup.x..popup.x + popup.width)
                .map(|x| buf[(x, y)].symbol())
                .collect::<String>()
        })
        .collect::<Vec<_>>();
    assert!(
        popup.height < 12,
        "preview popup should fit its content: {popup:?}"
    );
    assert!(lines.iter().any(|line| line.contains("Selected choices")));
    assert!(
        lines
            .iter()
            .any(|line| line.contains("• Build a CLI calculator"))
    );
    assert!(lines.iter().any(|line| line.contains("Your answer")));
    assert!(lines.iter().any(|line| line.contains("good it works")));
}

#[test]
fn question_modal_marks_custom_answer_as_focused_and_draws_caret_at_cursor() {
    let mut state = QuestionState::single(
        "Question",
        "Pick one",
        (1..=5).map(|n| n.to_string()).collect(),
    );
    state.focused = state.options.len();
    state.buffer = "safely".into();
    state.cursor = 3;
    state.cursor_visible = true;
    let area = Rect::new(0, 0, 80, 20);
    let popup = question_modal::question_rect(area, &state);
    let buf = render_modal(&TuiModal::Question(state), area);
    assert!(buf_text(&buf).contains("› 6. Type your own answer"));
    let caret = (popup.y..popup.y + popup.height)
        .flat_map(|y| (popup.x..popup.x + popup.width).map(move |x| (x, y)))
        .find(|(x, y)| buf[(*x, *y)].symbol() == "█")
        .expect("caret is visible");
    assert_eq!(buf[caret].fg, theme().bg);
    assert_eq!(buf[caret].bg, theme().accent);
    assert!(buf_text(&buf).contains("saf█ely"));
}

#[test]
fn question_modal_is_full_width_bottom_sheet_above_status_row() {
    let area = Rect::new(4, 2, 100, 30);
    let state = QuestionState::from_prompt(
        "Questions",
        "Choose a direction",
        vec![
            QuestionOption::new("one").with_description("first detail"),
            QuestionOption::new("two").with_description("second detail"),
        ],
        false,
    );
    let popup = question_modal::question_rect(area, &state);
    assert_eq!(popup.x, area.x);
    assert_eq!(popup.width, area.width);
    assert_eq!(popup.y + popup.height, area.y + area.height - 1);

    let buf = render_modal(&TuiModal::Question(state), area);
    let rail = &buf[(popup.x, popup.y)];
    assert_eq!(rail.symbol(), "│");
    assert_eq!(rail.fg, theme().border_active);
    assert!(buf_text(&buf).contains("Questions"));
    assert!(buf_text(&buf).contains("first detail"));
    // The bottom row remains available for the status row.
    let bottom = &buf[(area.x, area.y + area.height - 1)];
    assert_eq!(bottom.symbol(), " ");
}

#[test]
fn question_modal_clips_long_option_lists_to_available_bottom_viewport() {
    let area = Rect::new(0, 0, 48, 10);
    let mut state = QuestionState::from_prompt(
        "Question",
        "Pick one",
        (0..8)
            .map(|index| {
                QuestionOption::new(format!("option {index}"))
                    .with_description("a longer description that wraps in a narrow terminal")
            })
            .collect(),
        false,
    );
    state.focused = 7;
    let popup = question_modal::question_rect(area, &state);
    assert!(popup.height < area.height);
    assert_eq!(popup.y + popup.height, area.height - 1);

    // Rendering remains clipped to the screen-sized panel and does not panic
    // even when the focused item is below the first visible options.
    let buf = render_modal(&TuiModal::Question(state), area);
    assert_eq!(buf.area, area);
    assert!(buf_text(&buf).contains("esc"));
}

#[test]
fn permission_modal_shows_redacted_scope_and_all_three_decisions() {
    let prompt = PermissionPromptState::new(
        SessionId::new(),
        SessionId::new(),
        "permission-1",
        "read",
        "/outside/notes.txt",
        "/outside",
        mahcode_core::PermissionCapability::Read,
    );
    let buf = render_modal(&TuiModal::Permission(prompt), Rect::new(0, 0, 100, 30));
    let text = buf_text(&buf);
    assert!(text.contains("read requests read access"));
    assert!(text.contains("/outside/notes.txt"));
    assert!(text.contains("/outside"));
    assert!(text.contains("Allow once"));
    assert!(text.contains("Always allow in /outside"));
    assert!(text.contains("Deny"));
    assert!(text.contains("Permission request"));
}

#[test]
fn permission_modal_explains_that_env_approval_is_file_scoped() {
    let prompt = PermissionPromptState::new(
        SessionId::new(),
        SessionId::new(),
        "permission-env",
        "read",
        "/project/.env",
        "/project",
        mahcode_core::PermissionCapability::Read,
    );
    let buf = render_modal(&TuiModal::Permission(prompt), Rect::new(0, 0, 100, 30));
    let text = buf_text(&buf);
    assert!(text.contains("Always allow this .env file"));
    assert!(!text.contains("Always allow in /project"));
}

#[test]
fn modal_title_falls_back_to_variant_name() {
    let buf = render_modal(
        &TuiModal::Question(QuestionState::default()),
        Rect::new(0, 0, 60, 20),
    );
    assert!(buf_text(&buf).contains("Question"));
}

#[test]
fn modal_widget_scopes_question_and_permission_to_chat_area() {
    let terminal_area = Rect::new(0, 0, 120, 40);
    let chat_area = Rect::new(30, 0, 90, 39);
    let state = QuestionState::single("Confirm", "Proceed?", vec!["Yes".into(), "No".into()]);
    let modal = TuiModal::Question(state);
    let widget = ModalWidget {
        modal: &modal,
        theme: &theme(),
        filter: "",
        selected: 0,
        available_sessions: &[],
        available_models: &[],
        favorite_models: &[],
        tick: 0,
        chat_area: Some(chat_area),
        cwd: "",
        show_current_project_only: false,
    };
    let popup = widget.popup_rect(terminal_area);
    assert_eq!(popup.x, chat_area.x);
    assert_eq!(popup.width, chat_area.width);
    assert!(popup.y >= chat_area.y);
    assert_eq!(popup.y + popup.height, chat_area.y + chat_area.height - 1);
}
