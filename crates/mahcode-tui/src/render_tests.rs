use super::App;
use crate::{TranscriptItem, TuiTheme};
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use ratatui::layout::Rect;
use ratatui::style::Color;

fn render_app(app: &App, width: u16, height: u16) -> ratatui::buffer::Buffer {
    let backend = TestBackend::new(width, height);
    let mut terminal = Terminal::new(backend).expect("test terminal creates");
    terminal
        .draw(|frame| app.render(frame))
        .expect("app render succeeds");
    terminal.backend().buffer().clone()
}

#[test]
fn blank_canvas_regions_use_theme_background() {
    let app = App::new();
    let width = 180;
    let height = 40;
    let buffer = render_app(&app, width, height);
    let areas = crate::layout::layout_with_input_rows_and_sidebar(
        Rect::new(0, 0, width, height),
        None,
        1,
        true,
    );
    let bg = app.theme.bg;

    // Sample untouched cells in each major band and in both columns. These
    // locations must not inherit the user's terminal-profile background.
    let samples = [
        (width - 1, areas.header.y),
        (areas.sessions_sidebar.unwrap().width - 2, 10),
        (
            areas.transcript.x + areas.transcript.width - 2,
            areas.transcript.y + 2,
        ),
        (areas.status.x + areas.status.width - 1, areas.status.y),
    ];
    for (x, y) in samples {
        assert_eq!(
            buffer[(x, y)].style().bg,
            Some(bg),
            "canvas cell ({x}, {y}) should use the TUI background"
        );
    }
}

#[test]
fn root_canvas_fill_preserves_elevated_card_surfaces_and_geometry() {
    let mut app = App::new();
    app.transcript
        .push(TranscriptItem::User("card surface".into()));
    let width = 180;
    let height = 40;
    let buffer = render_app(&app, width, height);
    let areas = crate::layout::layout_with_input_rows_and_sidebar(
        Rect::new(0, 0, width, height),
        None,
        1,
        true,
    );

    assert_eq!(areas.sessions_sidebar.unwrap().width, 28);
    assert_eq!(buffer[(0, 2)].symbol(), "╭");
    assert_eq!(buffer[(28, 2)].symbol(), "╭");
    let card_surface = Color::Rgb(18, 18, 20);
    assert!(
        buffer.content().iter().any(|cell| {
            cell.style().fg == Some(Color::Rgb(217, 70, 239))
                && cell.style().bg == Some(card_surface)
        }),
        "transcript cards should retain their elevated surface color"
    );
    assert_ne!(card_surface, app.theme.bg);
}

#[test]
fn canvas_fill_uses_custom_theme_background() {
    let mut app = App::new();
    app.theme = TuiTheme {
        bg: Color::Rgb(3, 7, 11),
        ..TuiTheme::dark()
    };
    let buffer = render_app(&app, 180, 40);
    assert_eq!(buffer[(179, 0)].style().bg, Some(Color::Rgb(3, 7, 11)));
}
