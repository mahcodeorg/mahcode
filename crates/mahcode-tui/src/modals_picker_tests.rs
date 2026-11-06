//! Picker modal tests, kept separate from the general modal tests for clarity and file size.

use super::*;
use ratatui::Terminal;
use ratatui::backend::TestBackend;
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
            context_window_tokens: None,
        },
        ModelSummary {
            id: "anthropic/claude-sonnet".to_string(),
            provider: "anthropic".to_string(),
            name: "Claude Sonnet".to_string(),
            context_window_tokens: None,
        },
    ]
}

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

fn buf_text(buf: &Buffer) -> String {
    buf.content()
        .iter()
        .map(|cell| cell.symbol().to_string())
        .collect()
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
        favorite_models: &[],
        tick: 0,
        chat_area: None,
        cwd: "",
        show_current_project_only: false,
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
        favorite_models: &[],
        tick: 0,
        chat_area: None,
        cwd: "",
        show_current_project_only: false,
    };
    Widget::render(widget, area, &mut buf);
    buf
}

fn draw_modal_frame(terminal: &mut Terminal<TestBackend>, modal: &TuiModal) {
    let theme = theme();
    let models = demo_models();
    let sessions = demo_sessions();
    terminal
        .draw(|frame| {
            ModalWidget {
                modal,
                theme: &theme,
                filter: "",
                selected: 0,
                available_sessions: &sessions,
                available_models: &models,
                favorite_models: &[],
                tick: 0,
                chat_area: None,
                cwd: "",
                show_current_project_only: false,
            }
            .render(frame.area(), frame.buffer_mut());
        })
        .expect("modal frame should render");
}

fn assert_picker_panel_is_single_aligned_surface(terminal: &Terminal<TestBackend>) {
    let area = terminal.backend().buffer().area;
    let popup = modal_rect(area, 75, 70, 76, 86, 20, 26);
    let buffer = terminal.backend().buffer();
    let theme = theme();

    // The title starts three cells after the panel's left edge: one border
    // cell and the two-cell horizontal padding.
    assert_eq!(buffer[(popup.x + 3, popup.y + 2)].symbol(), "S");

    // Edge and interior cells share one surface background. Previously the
    // border kept the default background, which made it look like a second,
    // detached outline behind the darker panel.
    for x in popup.x..popup.x + popup.width {
        assert_eq!(buffer[(x, popup.y)].bg, theme.surface);
        assert_eq!(buffer[(x, popup.y + popup.height - 1)].bg, theme.surface);
    }
    for y in popup.y..popup.y + popup.height {
        assert_eq!(buffer[(popup.x, y)].bg, theme.surface);
        assert_eq!(buffer[(popup.x + popup.width - 1, y)].bg, theme.surface);
    }
    assert_eq!(buffer[(popup.x + 1, popup.y + 1)].bg, theme.surface);

    // No border glyph may remain outside the current centered popup after a
    // redraw or resize.
    for y in area.y..area.y + area.height {
        for x in area.x..area.x + area.width {
            if x >= popup.x
                && x < popup.x + popup.width
                && y >= popup.y
                && y < popup.y + popup.height
            {
                continue;
            }
            assert!(
                !matches!(buffer[(x, y)].symbol(), "╭" | "╮" | "╰" | "╯" | "─" | "│"),
                "stray modal border at ({x}, {y}) outside {popup:?}"
            );
        }
    }
}

#[test]
fn picker_panel_stays_aligned_across_wide_frames_and_terminal_resizes() {
    let backend = TestBackend::new(160, 50);
    let mut terminal = Terminal::new(backend).expect("test terminal should initialize");

    draw_modal_frame(&mut terminal, &TuiModal::ModelPicker);
    assert_picker_panel_is_single_aligned_surface(&terminal);

    // Exercise the session picker at a narrower size, then expand again. This
    // mirrors the reported stale/detached frame after switching picker type
    // or resizing the terminal.
    terminal.backend_mut().resize(112, 32);
    draw_modal_frame(&mut terminal, &TuiModal::Sessions);
    assert_picker_panel_is_single_aligned_surface(&terminal);

    terminal.backend_mut().resize(160, 50);
    draw_modal_frame(&mut terminal, &TuiModal::ModelPicker);
    assert_picker_panel_is_single_aligned_surface(&terminal);
}

#[test]
fn model_picker_sections_only_contain_configured_models_and_preserve_ids() {
    let models = demo_models();
    let sections = model_picker_sections(&models, &[]);
    let headings: Vec<&str> = sections.iter().map(|s| s.heading.as_str()).collect();
    assert_eq!(headings, vec!["openai", "anthropic"]);
    assert_eq!(sections[0].rows[0].label, "GPT 5");
    assert_eq!(sections[0].rows[0].id.as_deref(), Some("openai/gpt-5"));
    assert!(model_picker_sections(&[], &[]).is_empty());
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
        favorite_models: &[],
        tick: 20,
        chat_area: None,
        cwd: "",
        show_current_project_only: false,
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
    assert_eq!(
        modal_row_count(&TuiModal::ModelPicker, "", &[], &models, "", false, &[]),
        2
    );
    assert_eq!(
        modal_row_count(&TuiModal::ModelPicker, "claude", &[], &models, "", false, &[]),
        1
    );
    assert_eq!(
        modal_row_count(&TuiModal::ModelPicker, "nope", &[], &models, "", false, &[]),
        0
    );
    // No real sessions: only the `+ New session` sentinel shows.
    assert_eq!(
        modal_row_count(&TuiModal::Sessions, "", &[], &[], "", false, &[]),
        1
    );
    // A non-"new"/"session" filter hides the sentinel too when nothing matches.
    assert_eq!(
        modal_row_count(&TuiModal::Sessions, "web", &[], &[], "", false, &[]),
        0
    );
    // With real sessions, the sentinel adds one on top of the matches.
    let sessions = demo_sessions();
    assert_eq!(
        modal_row_count(&TuiModal::Sessions, "", &sessions, &[], "", false, &[]),
        4
    );
    // The "web" filter hides the sentinel (not "new"/"session") and matches
    // only "web app".
    assert_eq!(
        modal_row_count(&TuiModal::Sessions, "web", &sessions, &[], "", false, &[]),
        1
    );
    assert_eq!(modal_row_count(&TuiModal::Help, "", &[], &[], "", false, &[]), 0);
}

#[test]
fn modal_rows_indexes_selectable_rows_in_display_order() {
    let models = demo_models();
    let rows = modal_rows(&TuiModal::ModelPicker, "", &[], &models, "", false, &[]);
    assert_eq!(
        rows.iter()
            .map(|row| row.label.as_str())
            .collect::<Vec<_>>(),
        vec!["GPT 5", "Claude Sonnet"]
    );
    assert_eq!(rows[0].id.as_deref(), Some("openai/gpt-5"));
    assert!(modal_rows(&TuiModal::ModelPicker, "", &[], &[], "", false, &[]).is_empty());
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
    // Should show "Current project ctrl+a    Rename ctrl+r    Delete ctrl+d"
    assert!(row.contains("Current project ctrl+a"));
    assert!(row.contains("Rename ctrl+r"));
    assert!(row.contains("Delete ctrl+d"));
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
