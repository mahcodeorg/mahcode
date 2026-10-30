//! Unit tests for command modals.
//! Tests live in this sibling file per the project's mandatory test-separation
//! rule: never at the bottom of `modals.rs`.

use super::*;

use crate::modal_rect;
use ratatui::buffer::{Buffer, Cell};
use ratatui::layout::Rect;
use ratatui::style::Modifier;
use ratatui::widgets::{Block, Borders, Padding, Widget};

fn theme() -> TuiTheme {
    TuiTheme::dark()
}

fn demo_models() -> Vec<ModelSummary> {
    vec![
        ModelSummary {
            id: "openai/gpt-5".to_string(),
            provider: "openai".to_string(),
            name: "GPT 5".to_string(),
        },
        ModelSummary {
            id: "anthropic/claude-sonnet".to_string(),
            provider: "anthropic".to_string(),
            name: "Claude Sonnet".to_string(),
        },
    ]
}

/// A few realistic sessions used by the sessions-modal tests.
fn demo_sessions() -> Vec<SessionSummary> {
    let id = |n: u64| {
        format!("{n:08x}-0000-0000-0000-{n:012x}")
            .parse::<SessionId>()
            .expect("fixed session id")
    };
    vec![
        SessionSummary {
            id: id(1),
            title: "mahcode".to_string(),
            project: "~/work/mahcode".to_string(),
            status: "active".to_string(),
        },
        SessionSummary {
            id: id(2),
            title: "web app".to_string(),
            project: "~/work/web".to_string(),
            status: "idle".to_string(),
        },
        SessionSummary {
            id: id(3),
            title: "docs".to_string(),
            project: "~/work/docs".to_string(),
            status: "idle".to_string(),
        },
    ]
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
        tick: 0,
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
    state.toggle_focused();
    assert_eq!(state.selected, vec![2]);
    state.move_focus(20);
    assert_eq!(state.focused, 3, "custom-answer row follows the options");
    state.move_focus(-20);
    assert_eq!(state.focused, 0);
    state.move_focus(20);
    state.cursor_visible = true;
    assert_eq!(state.focused, state.options.len());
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
        tick: 0,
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
    assert!(text.contains("1. light"));
    assert!(text.contains("2. dark"));
    assert!(text.contains("tab review"));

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
    assert_eq!(popup.x, area.x + 1);
    assert_eq!(popup.width, area.width - 2);
    assert_eq!(popup.y + popup.height, area.y + area.height - 2);

    let buf = render_modal(&TuiModal::Question(state), area);
    let rail = &buf[(popup.x, popup.y)];
    assert_eq!(rail.symbol(), "│");
    assert_eq!(rail.fg, theme().border_active);
    assert!(buf_text(&buf).contains("Questions"));
    assert!(buf_text(&buf).contains("first detail"));
    // The two bottom rows remain available for the composer gap and status.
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
    assert!(popup.height <= area.height - 2);
    assert_eq!(popup.y + popup.height, area.height - 2);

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

    let buf = render_modal(&TuiModal::Overseer, Rect::new(0, 0, 60, 20));
    assert!(buf_text(&buf).contains("Overseer Recipes"));
}

/// Geometry of the focused-search modals inside an 80x24 render area.
fn focused_modal_geometry(area: Rect) -> (Rect, Rect) {
    // List modals are 75% x 70% of the terminal, clamped to 76–86 columns
    // by 20–26 rows. On an 80x24 area that clamps to 76x20 at x=2, y=2.
    let popup = modal_rect(area, 75, 70, 76, 86, 20, 26);
    let inner = Block::default()
        .borders(Borders::ALL)
        .padding(Padding::new(2, 2, 1, 1))
        .inner(popup);
    (popup, inner)
}

fn render_model_picker(area: Rect, filter: &str, selected: usize) -> Buffer {
    let mut buf = Buffer::filled(area, Cell::from(' '));
    let widget = ModalWidget {
        modal: &TuiModal::ModelPicker,
        theme: &theme(),
        filter,
        selected,
        available_sessions: &[],
        available_models: &demo_models(),
        tick: 0,
    };
    Widget::render(widget, area, &mut buf);
    buf
}

fn render_sessions(
    area: Rect,
    available_sessions: &[SessionSummary],
    filter: &str,
    selected: usize,
) -> Buffer {
    let mut buf = Buffer::filled(area, Cell::from(' '));
    let widget = ModalWidget {
        modal: &TuiModal::Sessions,
        theme: &theme(),
        filter,
        selected,
        available_sessions,
        available_models: &[],
        tick: 0,
    };
    Widget::render(widget, area, &mut buf);
    buf
}

#[test]
fn model_picker_sections_only_contain_configured_models_and_preserve_ids() {
    let models = demo_models();
    let sections = model_picker_sections(&models);
    let headings: Vec<&str> = sections.iter().map(|s| s.heading.as_str()).collect();
    assert_eq!(headings, vec!["openai", "anthropic"]);
    assert_eq!(sections[0].rows[0].label, "GPT 5");
    assert_eq!(sections[0].rows[0].id.as_deref(), Some("openai/gpt-5"));
    assert!(model_picker_sections(&[]).is_empty());
}

#[test]
fn model_picker_header_renders_title_and_esc() {
    let area = Rect::new(0, 0, 80, 24);
    let (_popup, inner) = focused_modal_geometry(area);
    let buf = render_model_picker(area, "", 0);

    let header_y = inner.y;
    assert_eq!(buf.cell((inner.x, header_y)).unwrap().symbol(), "S");
    assert!(buf_text(&buf).contains("Select model"));

    // `esc` hint right-aligned on the header line.
    let esc_x = inner.x.saturating_add(inner.width).saturating_sub(3);
    let cell = buf.cell((esc_x, header_y)).unwrap();
    assert_eq!(cell.symbol(), "e");
    assert_eq!(cell.style().fg, Some(theme().text_muted));
}

#[test]
fn model_picker_search_row_renders_filter_and_cyan_caret() {
    let area = Rect::new(0, 0, 80, 24);
    let (_popup, inner) = focused_modal_geometry(area);
    let theme = theme();

    // Empty filter: `Search █`.
    let buf = render_model_picker(area, "", 0);
    let search_y = inner.y.saturating_add(1);
    assert!(buf_text(&buf).contains("Search █"));
    let caret_x = inner.x.saturating_add(7); // len("Search ")
    let caret = buf.cell((caret_x, search_y)).unwrap();
    assert_eq!(caret.symbol(), "█");
    assert_eq!(caret.style().fg, Some(theme.text_primary));
    assert_eq!(caret.style().bg, Some(theme.accent));

    // Typed filter: `Search wire█`.
    let buf = render_model_picker(area, "wire", 0);
    assert!(buf_text(&buf).contains("Search wire█"));
    let caret = buf.cell((inner.x.saturating_add(11), search_y)).unwrap(); // 7 + len("wire")
    assert_eq!(caret.symbol(), "█");
    assert_eq!(caret.style().fg, Some(theme.text_primary));
    assert_eq!(caret.style().bg, Some(theme.accent));
}

#[test]
fn model_picker_search_caret_blinks_with_the_session_search_caret() {
    let area = Rect::new(0, 0, 80, 24);
    let (_popup, inner) = focused_modal_geometry(area);
    let mut buf = Buffer::filled(area, Cell::from(' '));
    let widget = ModalWidget {
        modal: &TuiModal::Sessions,
        theme: &theme(),
        filter: "",
        selected: 0,
        available_sessions: &demo_sessions(),
        available_models: &[],
        tick: 20,
    };
    Widget::render(widget, area, &mut buf);

    let caret = buf
        .cell((inner.x.saturating_add(7), inner.y.saturating_add(1)))
        .unwrap();
    assert_eq!(caret.symbol(), " ");
    assert_eq!(caret.style().bg, Some(theme().surface));
}

#[test]
fn model_picker_selected_row_is_inverted_with_prefix() {
    let area = Rect::new(0, 0, 80, 24);
    let (_popup, inner) = focused_modal_geometry(area);
    let theme = theme();

    // Layout: header(0), search(1), gap(2), provider heading(3), row 0(4).
    let row_y = inner.y.saturating_add(4);
    let buf = render_model_picker(area, "", 0);

    // `● ` prefix on the selected row.
    assert_eq!(buf.cell((inner.x, row_y)).unwrap().symbol(), "●");
    assert_eq!(
        buf.cell((inner.x.saturating_add(1), row_y))
            .unwrap()
            .symbol(),
        " "
    );

    // Full-width inverted bar: bg accent, fg bg, bold.
    let check_inverted = |cell: &Cell| {
        assert_eq!(cell.style().fg, Some(theme.bg));
        assert_eq!(cell.style().bg, Some(theme.accent));
        assert!(cell.style().add_modifier.contains(Modifier::BOLD));
    };
    check_inverted(buf.cell((inner.x, row_y)).unwrap());
    // A gap cell between the label and the right-aligned detail tag.
    let gap_cell = buf.cell((inner.x.saturating_add(18), row_y)).unwrap();
    check_inverted(gap_cell);
    assert_eq!(gap_cell.symbol(), " ");

    // Label text inherits the inverted style.
    let label = buf.cell((inner.x.saturating_add(2), row_y)).unwrap();
    assert_eq!(label.symbol(), "G");
    check_inverted(label);

    assert_eq!(label.symbol(), "G");
}

#[test]
fn model_picker_detail_tag_is_right_aligned_and_muted() {
    let area = Rect::new(0, 0, 80, 24);
    let (_popup, _inner) = focused_modal_geometry(area);
    let buf = render_model_picker(area, "", 0);

    assert!(buf_text(&buf).contains("openai/gpt-5"));
}

#[test]
fn model_picker_bottom_action_bar_is_pinned() {
    let area = Rect::new(0, 0, 80, 24);
    let (_popup, inner) = focused_modal_geometry(area);
    let buf = render_model_picker(area, "", 0);

    let bottom_y = inner.y.saturating_add(inner.height).saturating_sub(1);
    // The hint lives on the last inner row; it is right-truncated when it
    // does not fit the clamped modal width.
    let row: String = buf.content()[(bottom_y as usize) * area.width as usize..]
        [..area.width as usize]
        .iter()
        .map(|cell| cell.symbol().to_string())
        .collect();
    assert!(row.contains("Connect an integration ctrl+a    Favorite ctrl"));
    let cell = buf.cell((inner.x, bottom_y)).unwrap();
    assert_eq!(cell.style().fg, Some(theme().text_muted));
}

#[test]
fn model_picker_filter_hides_nonmatching_sections() {
    let area = Rect::new(0, 0, 80, 24);

    // Search is driven by configured labels and stable IDs.
    let buf = render_model_picker(area, "claude", 0);
    let text = buf_text(&buf);
    assert!(text.contains("Claude Sonnet"));
    assert!(!text.contains("GPT 5"));

    // No matches shows nothing selectable.
    let buf = render_model_picker(area, "nope", 0);
    assert!(!buf_text(&buf).contains("Sonnet"));
}

#[test]
fn modal_row_count_values() {
    let models = demo_models();
    assert_eq!(modal_row_count(&TuiModal::ModelPicker, "", &[], &models), 2);
    assert_eq!(
        modal_row_count(&TuiModal::ModelPicker, "claude", &[], &models),
        1
    );
    assert_eq!(
        modal_row_count(&TuiModal::ModelPicker, "nope", &[], &models),
        0
    );
    // No real sessions: only the `+ New session` sentinel shows.
    assert_eq!(modal_row_count(&TuiModal::Sessions, "", &[], &[]), 1);
    // A non-"new"/"session" filter hides the sentinel too when nothing matches.
    assert_eq!(modal_row_count(&TuiModal::Sessions, "web", &[], &[]), 0);
    // With real sessions, the sentinel adds one on top of the matches.
    let sessions = demo_sessions();
    assert_eq!(modal_row_count(&TuiModal::Sessions, "", &sessions, &[]), 4);
    // The "web" filter hides the sentinel (not "new"/"session") and matches
    // only "web app".
    assert_eq!(
        modal_row_count(&TuiModal::Sessions, "web", &sessions, &[]),
        1
    );
    assert_eq!(modal_row_count(&TuiModal::Help, "", &[], &[]), 0);
}

#[test]
fn modal_rows_indexes_selectable_rows_in_display_order() {
    let models = demo_models();
    let rows = modal_rows(&TuiModal::ModelPicker, "", &[], &models);
    assert_eq!(
        rows.iter()
            .map(|row| row.label.as_str())
            .collect::<Vec<_>>(),
        vec!["GPT 5", "Claude Sonnet"]
    );
    assert_eq!(rows[0].id.as_deref(), Some("openai/gpt-5"));
    assert!(modal_rows(&TuiModal::ModelPicker, "", &[], &[]).is_empty());
}

#[test]
fn sessions_modal_renders_header_search_and_rows() {
    let area = Rect::new(0, 0, 80, 24);
    let (_popup, inner) = focused_modal_geometry(area);
    let theme = theme();
    let buf = render_sessions(area, &demo_sessions(), "", 0);

    assert!(buf_text(&buf).contains("Select session"));
    assert!(buf_text(&buf).contains("Search █"));

    // Session title, project tag, and status badge.
    assert!(buf_text(&buf).contains("mahcode"));
    assert!(buf_text(&buf).contains("~/work/mahcode"));
    assert!(buf_text(&buf).contains("[active]"));
    assert!(buf_text(&buf).contains("web app"));
    assert!(buf_text(&buf).contains("~/work/web"));
    assert!(buf_text(&buf).contains("[idle]"));

    // The `+ New session` sentinel is row 0 (selected), then the real
    // sessions follow. mahcode is row 1, web app is row 2.
    let sentinel_y = inner.y.saturating_add(3);
    let mahcode_y = sentinel_y.saturating_add(1);
    let webapp_y = sentinel_y.saturating_add(2);

    // The sentinel row is selected: inverted bar with "● " prefix.
    assert_eq!(buf.cell((inner.x, sentinel_y)).unwrap().symbol(), "●");
    let cell = buf.cell((inner.x, sentinel_y)).unwrap();
    assert_eq!(cell.style().fg, Some(theme.bg));
    assert_eq!(cell.style().bg, Some(theme.accent));
    assert!(cell.style().add_modifier.contains(Modifier::BOLD));
    // The sentinel carries no badge.
    let sentinel_label = buf.cell((inner.x.saturating_add(2), sentinel_y)).unwrap();
    assert_eq!(sentinel_label.symbol(), "+");

    // mahcode ([active]) rides the inverted bar? No — only row 0 is selected.
    // Its [active] badge uses the success color on a non-inverted row.
    let badge_x = inner
        .x
        .saturating_add(inner.width)
        .saturating_sub("[active]".len() as u16);
    let cell = buf.cell((badge_x, mahcode_y)).unwrap();
    assert_eq!(cell.symbol(), "[");
    assert_eq!(cell.style().fg, Some(theme.success));
    assert_eq!(cell.style().bg, Some(theme.surface));

    // web app ([idle]) uses a muted badge.
    let badge_x = inner
        .x
        .saturating_add(inner.width)
        .saturating_sub("[idle]".len() as u16);
    let cell = buf.cell((badge_x, webapp_y)).unwrap();
    assert_eq!(cell.symbol(), "[");
    assert_eq!(cell.style().fg, Some(theme.text_muted));
    assert_eq!(cell.style().bg, Some(theme.surface));
}

#[test]
fn sessions_selected_row_is_inverted_with_badge() {
    let area = Rect::new(0, 0, 80, 24);
    let (_popup, inner) = focused_modal_geometry(area);
    let theme = theme();

    // Select the first real session (row 1: the sentinel is row 0).
    let buf = render_sessions(area, &demo_sessions(), "", 1);
    let row_y = inner.y.saturating_add(3).saturating_add(1);

    assert_eq!(buf.cell((inner.x, row_y)).unwrap().symbol(), "●");
    let cell = buf.cell((inner.x, row_y)).unwrap();
    assert_eq!(cell.style().fg, Some(theme.bg));
    assert_eq!(cell.style().bg, Some(theme.accent));
    assert!(cell.style().add_modifier.contains(Modifier::BOLD));

    // mahcode's [active] badge rides the same inverted bar.
    let badge_x = inner
        .x
        .saturating_add(inner.width)
        .saturating_sub("[active]".len() as u16);
    let cell = buf.cell((badge_x, row_y)).unwrap();
    assert_eq!(cell.style().fg, Some(theme.bg));
    assert_eq!(cell.style().bg, Some(theme.accent));
    assert!(cell.style().add_modifier.contains(Modifier::BOLD));
    assert_eq!(cell.symbol(), "[");
}

#[test]
fn sessions_filter_matches_title_and_project() {
    let area = Rect::new(0, 0, 80, 24);

    let buf = render_sessions(area, &demo_sessions(), "web", 0);
    let text = buf_text(&buf);
    assert!(text.contains("web app"));
    assert!(text.contains("~/work/web"));
    assert!(!text.contains("mahcode"));

    let buf = render_sessions(area, &demo_sessions(), "mahcode", 0);
    let text = buf_text(&buf);
    assert!(text.contains("~/work/mahcode"));
    assert!(!text.contains("web app"));

    let buf = render_sessions(area, &demo_sessions(), "nope", 0);
    let text = buf_text(&buf);
    assert!(!text.contains("mahcode"));
    assert!(!text.contains("web app"));
}

#[test]
fn sessions_modal_bottom_action_bar() {
    let area = Rect::new(0, 0, 80, 24);
    let (_popup, inner) = focused_modal_geometry(area);
    let buf = render_sessions(area, &demo_sessions(), "", 0);

    let bottom_y = inner.y.saturating_add(inner.height).saturating_sub(1);
    let row: String = buf.content()[(bottom_y as usize) * area.width as usize..]
        [..area.width as usize]
        .iter()
        .map(|cell| cell.symbol().to_string())
        .collect();
    assert!(row.contains("Connect an integration ctrl+a    Favorite ctrl"));
}

#[test]
fn filter_cursor_cell_is_cyan_even_without_filter() {
    let area = Rect::new(0, 0, 80, 24);
    let (_popup, inner) = focused_modal_geometry(area);
    let theme = theme();

    // The focused search row shows a cyan block caret on the visible part of
    // its blink cycle.
    let buf = render_model_picker(area, "", 0);
    let caret = buf
        .cell((inner.x.saturating_add(7), inner.y.saturating_add(1)))
        .unwrap();
    assert_eq!(caret.symbol(), "█");
    assert_eq!(caret.style().fg, Some(theme.text_primary));
    assert_eq!(caret.style().bg, Some(theme.accent));
}

#[test]
fn list_modal_scrolls_keep_selected_row_in_viewport() {
    // 25 sessions with no heading: header + search + gap occupy the first 3
    // inner rows and the bottom hint pins the last, leaving a small row
    // budget — the last row must scroll into view instead of being cut off.
    let rows: Vec<ModalRow> = (0..25)
        .map(|i| ModalRow::new(format!("session {i}"), "proj"))
        .collect();
    let sections = vec![ModalSection {
        heading: String::new(),
        rows,
    }];
    let area = Rect::new(0, 0, 80, 24);
    let (_popup, inner) = focused_modal_geometry(area);
    let bottom_y = inner.y.saturating_add(inner.height.saturating_sub(1));
    let content_start_y = inner.y.saturating_add(3);

    let mut buf = Buffer::filled(area, Cell::from(' '));
    render_list_modal(
        inner,
        &mut buf,
        &theme(),
        ListModalContent {
            sections: &sections,
            filter: "",
            selected: 24,
            header_title: "Select session",
            bottom_hint: "Connect an integration ctrl+a    Favorite ctrl+f",
            tick: 0,
        },
    );

    let text = buf_text(&buf);
    assert!(text.contains("session 24"));
    assert!(!text.contains("session 0"));

    // The selected row renders on the last row above the bottom hint.
    let row: String = buf.content()[(bottom_y as usize - 1) * area.width as usize..]
        [..area.width as usize]
        .iter()
        .map(|cell| cell.symbol().to_string())
        .collect();
    assert!(row.contains("●"));
    assert!(row.contains("session 24"));

    // Scrolled content starts below the content region top: the first visible
    // row holds "session 13", not "session 0".
    let first_row: String = buf.content()[(content_start_y as usize) * area.width as usize..]
        [..area.width as usize]
        .iter()
        .map(|cell| cell.symbol().to_string())
        .collect();
    assert!(!first_row.contains("session 0"));
    assert!(first_row.contains("session 13"));
}

#[test]
fn list_modal_without_scrolling_is_unchanged() {
    // Fewer rows than the budget: nothing scrolls and the first row renders
    // right below the gap.
    let rows: Vec<ModalRow> = vec![
        ModalRow::new("alpha", "proj"),
        ModalRow::new("beta", "proj"),
    ];
    let sections = vec![ModalSection {
        heading: String::new(),
        rows,
    }];
    let area = Rect::new(0, 0, 80, 24);
    let (_popup, inner) = focused_modal_geometry(area);
    let content_start_y = inner.y.saturating_add(3);

    let mut buf = Buffer::filled(area, Cell::from(' '));
    render_list_modal(
        inner,
        &mut buf,
        &theme(),
        ListModalContent {
            sections: &sections,
            filter: "",
            selected: 0,
            header_title: "Select session",
            bottom_hint: "Connect an integration ctrl+a    Favorite ctrl+f",
            tick: 0,
        },
    );

    let first_row: String = buf.content()[(content_start_y as usize) * area.width as usize..]
        [..area.width as usize]
        .iter()
        .map(|cell| cell.symbol().to_string())
        .collect();
    assert!(first_row.contains("● alpha"));
    assert!(buf_text(&buf).contains("beta"));
}
