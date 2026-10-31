//! Regression tests for safe transcript cell writes.

use super::*;
use ratatui::buffer::{Buffer, Cell};
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};
use ratatui::widgets::Widget;

#[test]
fn transcript_draw_lines_strips_terminal_controls_and_embedded_newlines() {
    let mut buf = Buffer::filled(Rect::new(0, 0, 40, 2), Cell::from(' '));
    let line = Line::from(Span::raw("start\u{1b}[31mred\u{1b}[0m\nend\u{7}"));

    draw_lines(&mut buf, 0, 0, 40, &[line]);

    let row = (0..40)
        .map(|x| buf[(x, 0)].symbol())
        .take_while(|symbol| *symbol != " ")
        .collect::<String>();
    assert_eq!(row, "startredend");
    assert!(buf.content().iter().all(|cell| {
        !cell.symbol().chars().any(char::is_control) && !cell.symbol().contains('\u{1b}')
    }));
    assert!(!row.contains("[31m"));
}

#[test]
fn transcript_keeps_combining_and_joined_emoji_cells_and_card_border_aligned() {
    let theme = TuiTheme::dark();
    let renderer = MarkdownRenderer::new();
    let mut card = ToolCardState::subagent("builder", "Create a list");
    card.arguments["title"] = serde_json::json!("e\u{301} 👩‍💻");
    let mut state = TranscriptState::new();
    state.push(TranscriptItem::Assistant {
        content: "e\u{301}👩‍💻x".to_string(),
        thinking: None,
        tools: vec![card],
        duration: None,
    });
    let area = Rect::new(0, 0, 32, 8);
    let mut buf = Buffer::filled(area, Cell::from(' '));
    let widget = TranscriptWidget {
        state: &mut state,
        theme: &theme,
        renderer: &renderer,
        width: area.width,
        agent_label: "Code",
        model_label: "WireLLM: Main",
    };

    Widget::render(widget, area, &mut buf);

    assert_eq!(buf[(3, 0)].symbol(), "e\u{301}");
    assert_eq!(buf[(4, 0)].symbol(), "👩‍💻");
    assert_eq!(buf[(5, 0)].symbol(), "");
    assert_eq!(buf[(6, 0)].symbol(), "x");
    // The card retains its full allocated width despite the multi-scalar title.
    assert_eq!(buf[(3, 2)].symbol(), "┌");
    assert_eq!(buf[(30, 2)].symbol(), "┐");
    assert_eq!(buf[(3, 5)].symbol(), "└");
    assert_eq!(buf[(30, 5)].symbol(), "┘");
    assert_eq!(buf[(31, 2)].symbol(), " ");
}

#[test]
fn queued_and_steering_prefixes_reserve_width_without_losing_the_tail() {
    let body = format!("{}TAIL", "x".repeat(20));
    for item in [
        TranscriptItem::QueuedUser {
            text: body.clone(),
            id: 1,
        },
        TranscriptItem::SteeringUser {
            text: body.clone(),
            id: mahcode_core::MessageId::new(),
            accepted: false,
        },
    ] {
        let theme = TuiTheme::dark();
        let renderer = MarkdownRenderer::new();
        let mut state = TranscriptState::new();
        state.push(item);
        let area = Rect::new(0, 0, 30, 8);
        let mut buf = Buffer::filled(area, Cell::from(' '));
        let widget = TranscriptWidget {
            state: &mut state,
            theme: &theme,
            renderer: &renderer,
            width: area.width,
            agent_label: "Code",
            model_label: "WireLLM: Main",
        };

        Widget::render(widget, area, &mut buf);

        let visible = buf
            .content()
            .iter()
            .map(|cell| cell.symbol())
            .collect::<String>();
        assert!(
            visible.contains("TAIL"),
            "queued/steering text was clipped: {visible:?}"
        );
        for y in 0..area.height {
            for x in 29..area.width {
                assert_eq!(buf[(x, y)].symbol(), " ", "text overflow at ({x}, {y})");
            }
        }
    }
}
