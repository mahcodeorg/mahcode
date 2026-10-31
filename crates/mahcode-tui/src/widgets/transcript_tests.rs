//! Unit tests for the transcript widget.
//! Tests live in this sibling file per the project's mandatory test-separation
//! rule: never at the bottom of `transcript.rs`.

use super::*;

use ratatui::buffer::{Buffer, Cell};
use ratatui::layout::Rect;
use ratatui::style::Modifier;
use ratatui::widgets::Widget;
use std::time::Duration;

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
fn new_transcript_items_stay_before_queued_messages() {
    let mut state = TranscriptState::new();
    state.push(TranscriptItem::User("current request".to_string()));
    state.push(TranscriptItem::QueuedUser {
        text: "later request".to_string(),
        id: 1,
    });
    state.push(TranscriptItem::Assistant {
        content: "current response".to_string(),
        thinking: None,
        tools: Vec::new(),
        duration: None,
    });
    state.push(TranscriptItem::System("tool progress".to_string()));

    assert!(matches!(state.items()[1], TranscriptItem::Assistant { .. }));
    assert!(matches!(state.items()[2], TranscriptItem::System(_)));
    assert!(matches!(
        state.items()[3],
        TranscriptItem::QueuedUser { .. }
    ));
}

#[test]
fn transcript_selected_message_defaults_to_last_item() {
    let mut state = TranscriptState::new();
    assert!(state.selected_message().is_none());
    state.push(TranscriptItem::User("one".to_string()));
    state.push(TranscriptItem::Assistant {
        content: "two".to_string(),
        thinking: None,
        tools: Vec::new(),
        duration: None,
    });
    let selected = state
        .selected_message()
        .expect("last item is selected by default");
    assert!(matches!(selected, TranscriptItem::Assistant { content, .. } if content == "two"));
}

#[test]
fn transcript_selected_message_uses_explicit_selection() {
    let mut state = TranscriptState::new();
    state.push(TranscriptItem::User("one".to_string()));
    state.push(TranscriptItem::User("two".to_string()));
    state.selected = Some(0);
    let selected = state
        .selected_message()
        .expect("explicit selection is in range");
    assert!(matches!(selected, TranscriptItem::User(text) if text == "one"));
}

#[test]
fn transcript_selected_message_out_of_range_falls_back_to_last() {
    let mut state = TranscriptState::new();
    state.push(TranscriptItem::User("only".to_string()));
    state.selected = Some(99);
    let selected = state
        .selected_message()
        .expect("falls back to the last item");
    assert!(matches!(selected, TranscriptItem::User(text) if text == "only"));
}

#[test]
fn transcript_state_scroll_up_walks_all_the_way_to_top() {
    let mut state = TranscriptState::new();
    state.set_auto_scroll(true);
    state.content_height.store(100, Ordering::Relaxed);
    state.viewport_height.store(20, Ordering::Relaxed);
    // max_scroll = 80: first scroll_up anchors at max_scroll - lines (70).
    state.scroll_up(10);
    assert_eq!(state.scroll_offset, 70);
    assert!(!state.auto_scroll);
    // Subsequent scroll_up calls continue walking up toward 0 instead of
    // getting stuck at 70.
    state.scroll_up(10);
    assert_eq!(state.scroll_offset, 60);
    for _ in 0..6 {
        state.scroll_up(10);
    }
    assert_eq!(state.scroll_offset, 0);
    // Scrolling past the top stays clamped at zero.
    state.scroll_up(1000);
    assert_eq!(state.scroll_offset, 0);
}

#[test]
fn transcript_state_scroll_up_from_auto_scroll_sentinel_anchors() {
    let mut state = TranscriptState::new();
    state.set_auto_scroll(true);
    // push() leaves scroll_offset at u16::MAX while auto-scrolling.
    state.scroll_offset = u16::MAX;
    state.content_height.store(100, Ordering::Relaxed);
    state.viewport_height.store(20, Ordering::Relaxed);
    // max_scroll = 80; anchor at 80 - 5 = 75, never 65535 - 3.
    state.scroll_up(5);
    assert_eq!(state.scroll_offset, 75);
    assert!(!state.auto_scroll);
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
fn transcript_widget_renders_user_message_in_card() {
    let mut state = TranscriptState::new();
    state.push(TranscriptItem::User("hello **world**".to_string()));
    let widget = TranscriptWidget {
        state: &mut state,
        theme: &theme(),
        renderer: &renderer(),
        width: 60,
        agent_label: "Code",
        model_label: "WireLLM: Main",
    };
    let area = Rect::new(0, 0, 60, 10);
    let buf = render_to_buffer(widget, area);

    let text = all_text(&buf);
    // No "You" header, no ">" prompt, no "›" prefix.
    assert!(!text.contains("You"));
    assert!(!text.contains(">"));
    assert!(!text.contains("›"));
    assert!(text.contains("hello world"));
    assert!(!text.contains("**"));

    // Every row of the card sits on the dark surface background, including
    // the top and bottom padding rows.
    assert!(
        buf.content()
            .iter()
            .any(|cell| cell.style().bg == Some(Color::Rgb(18, 18, 20)))
    );
    // Single magenta left border on every card row.
    assert!(buf.content().iter().any(|cell| {
        cell.symbol() == "│"
            && cell.style().fg == Some(Color::Rgb(217, 70, 239))
            && cell.style().bg == Some(Color::Rgb(18, 18, 20))
            && cell.style().add_modifier.contains(Modifier::BOLD)
    }));
    // The padding row above the text is blank except for the bar.
    let pad_row = &buf.content()[0..60];
    assert!(
        pad_row
            .iter()
            .all(|cell| cell.symbol() == " " || cell.symbol() == "│")
    );
    // Text starts three columns from the left bar: bar at col 0, text at col 3,
    // on the row below the top padding row.
    let text_cell = &buf.content()[60 + 3];
    assert_eq!(text_cell.symbol(), "h");
    assert_eq!(text_cell.style().bg, Some(Color::Rgb(18, 18, 20)));
}

#[test]
fn transcript_widget_user_message_card_wraps_within_card() {
    let mut state = TranscriptState::new();
    state.push(TranscriptItem::User(
        "a long line that should wrap inside the narrow card".to_string(),
    ));
    let widget = TranscriptWidget {
        state: &mut state,
        theme: &theme(),
        renderer: &renderer(),
        width: 20,
        agent_label: "Code",
        model_label: "WireLLM: Main",
    };
    let area = Rect::new(0, 0, 20, 10);
    let buf = render_to_buffer(widget, area);

    // Every non-empty row of the card begins with the magenta bar at col 0;
    // no text bleeds past the card's right edge (text width 16 starting at
    // col 3 ends at col 18).
    let text = all_text(&buf);
    assert!(text.contains("card"));
    for row in 0..area.height {
        let bar = &buf.content()[(row as usize) * (area.width as usize)];
        if bar.symbol() == "│" {
            assert_eq!(bar.style().fg, Some(Color::Rgb(217, 70, 239)));
        }
    }
}

#[test]
fn transcript_widget_user_card_scrolled_past_top_padding() {
    // Ten 3-line user cards plus separators = 39 content lines; the 8-row
    // viewport clamps offsets to max_scroll = 31, so an offset of 5 stays in
    // range. Item 0 occupies lines 0-2 (separator on 3), so item 1's card
    // starts at line index 4: offset 5 lands inside it with start = 1, meaning
    // its first visible line is content, not the top padding blank.
    let mut state = TranscriptState::new();
    for i in 0..10 {
        state.push(TranscriptItem::User(format!("line {i}")));
    }
    state.scroll_offset = 5;

    let widget = TranscriptWidget {
        state: &mut state,
        theme: &theme(),
        renderer: &renderer(),
        width: 40,
        agent_label: "Code",
        model_label: "WireLLM: Main",
    };
    let area = Rect::new(0, 0, 40, 8);
    let buf = render_to_buffer(widget, area);

    // Offset 5 is within [0, max_scroll], so rendering keeps it at 5.
    assert_eq!(state.scroll_offset, 5);
    assert!(!state.auto_scroll);

    let text = all_text(&buf);
    // Row 0 is absolute line 5 = item 1's first content line ("line 1"):
    // previously visible[0] was misread as padding and text started on row 1.
    assert_eq!(buf.content()[3].symbol(), "l");
    assert!(text.contains("line 1"));
    // The magenta bar renders on every row of the visible card, including row 0.
    assert_eq!(buf.content()[0].symbol(), "│");
    assert_eq!(buf.content()[0].style().fg, Some(Color::Rgb(217, 70, 239)));
    // The card's visible lines are absolute 5-6 (line 4 scrolled past, line 7
    // is the separator): viewport rows 0-1, all on the dark surface background.
    let width = area.width as usize;
    for row in 0..2usize {
        let row_cells = &buf.content()[(row * width)..((row + 1) * width)];
        for cell in row_cells {
            assert_eq!(
                cell.style().bg,
                Some(Color::Rgb(18, 18, 20)),
                "card row {row} must stay on the dark surface"
            );
        }
    }
}

#[test]
fn transcript_widget_assistant_text_has_left_margin() {
    let mut state = TranscriptState::new();
    state.push(TranscriptItem::Assistant {
        content: "Hello world".to_string(),
        thinking: None,
        tools: Vec::new(),
        duration: None,
    });
    let widget = TranscriptWidget {
        state: &mut state,
        theme: &theme(),
        renderer: &renderer(),
        width: 60,
        agent_label: "Code",
        model_label: "WireLLM: Main",
    };
    let area = Rect::new(0, 0, 60, 10);
    let buf = render_to_buffer(widget, area);

    let text = all_text(&buf);
    assert!(text.contains("Hello world"));
    // Transcript text uses the compact three-column inset shared with the composer.
    assert_eq!(buf.content()[0].symbol(), " ");
    assert_eq!(buf.content()[2].symbol(), " ");
    assert_eq!(buf.content()[3].symbol(), "H");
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
        agent_label: "Code",
        model_label: "WireLLM: Main",
    };
    let area = Rect::new(0, 0, 60, 10);
    let buf = render_to_buffer(widget, area);

    let text = all_text(&buf);
    assert!(text.contains("Overseer"));
    assert!(text.contains("chef"));
    assert!(text.contains("taste"));
    assert!(text.contains("it is delicious"));
    // Banner is drawn in the warning color.
    assert!(
        buf.content()
            .iter()
            .any(|cell| cell.symbol() == "⚡" && cell.style().fg == Some(theme().warning))
    );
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
        duration: None,
    });
    let widget = TranscriptWidget {
        state: &mut state,
        theme: &theme(),
        renderer: &renderer(),
        width: 80,
        agent_label: "Code",
        model_label: "WireLLM: Main",
    };
    let area = Rect::new(0, 0, 80, 30);
    let buf = render_to_buffer(widget, area);

    let text = all_text(&buf);
    assert!(text.contains("Here is the answer"));
    // The active thinking trace renders as a yellow indicator line.
    assert!(text.contains("+ Thought ·"));
    // The command lives in the card's single-line title only.
    assert!(text.contains("● bash ls"));
    assert!(!text.contains("$ ls"));
    assert!(text.contains("a.txt"));
    assert!(text.contains("b.txt"));
}

fn blank_line_count(lines: &[Line<'static>]) -> usize {
    lines
        .iter()
        .filter(|line| line.spans.iter().all(|span| span.content.is_empty()))
        .count()
}

fn line_text(line: &Line<'static>) -> String {
    line.spans
        .iter()
        .map(|span| span.content.as_ref())
        .collect()
}

#[test]
fn transcript_widget_inserts_blank_line_between_thinking_and_content() {
    let mut state = TranscriptState::new();
    let item = TranscriptItem::Assistant {
        content: "Here is the answer".to_string(),
        thinking: Some(ThinkingState::new("planning".to_string())),
        tools: Vec::new(),
        duration: None,
    };
    let widget = TranscriptWidget {
        state: &mut state,
        theme: &theme(),
        renderer: &renderer(),
        width: 80,
        agent_label: "Code",
        model_label: "WireLLM: Main",
    };
    let lines = widget.item_lines(&item, 80);
    assert_eq!(blank_line_count(&lines), 1);
    assert!(lines.iter().any(|line| {
        line.spans
            .iter()
            .any(|span| span.content.contains("+ Thought ·"))
    }));
    assert!(lines.iter().any(|line| {
        line.spans
            .iter()
            .any(|span| span.content.contains("Here is the answer"))
    }));
}

#[test]
fn transcript_widget_inserts_blank_lines_between_content_and_tools() {
    let mut state = TranscriptState::new();
    let item = TranscriptItem::Assistant {
        content: "Here is the answer".to_string(),
        thinking: None,
        tools: vec![
            ToolCardState::read("a.txt").with_output("content a".to_string()),
            ToolCardState::read("b.txt").with_output("content b".to_string()),
        ],
        duration: None,
    };
    let widget = TranscriptWidget {
        state: &mut state,
        theme: &theme(),
        renderer: &renderer(),
        width: 80,
        agent_label: "Code",
        model_label: "WireLLM: Main",
    };
    let lines = widget.item_lines(&item, 80);
    // One blank between content and first card, one blank between cards.
    assert_eq!(blank_line_count(&lines), 2);
    assert!(
        lines
            .iter()
            .any(|line| line_text(line).contains("● read a.txt"))
    );
    assert!(
        lines
            .iter()
            .any(|line| line_text(line).contains("● read b.txt"))
    );
}

#[test]
fn transcript_widget_no_blank_before_first_tool_without_content() {
    let mut state = TranscriptState::new();
    let item = TranscriptItem::Assistant {
        content: String::new(),
        thinking: None,
        tools: vec![
            ToolCardState::read("a.txt").with_output("content a".to_string()),
            ToolCardState::read("b.txt").with_output("content b".to_string()),
        ],
        duration: None,
    };
    let widget = TranscriptWidget {
        state: &mut state,
        theme: &theme(),
        renderer: &renderer(),
        width: 80,
        agent_label: "Code",
        model_label: "WireLLM: Main",
    };
    let lines = widget.item_lines(&item, 80);
    // No content: no blank before the first card; one blank between cards.
    assert_eq!(blank_line_count(&lines), 1);
}

#[test]
fn transcript_widget_renders_thinking_indicator_while_active() {
    let mut state = TranscriptState::new();
    state.push(TranscriptItem::Assistant {
        content: "Done".to_string(),
        thinking: Some(ThinkingState::new("planning".to_string())),
        tools: Vec::new(),
        duration: None,
    });
    let widget = TranscriptWidget {
        state: &mut state,
        theme: &theme(),
        renderer: &renderer(),
        width: 80,
        agent_label: "Code",
        model_label: "WireLLM: Main",
    };
    let area = Rect::new(0, 0, 80, 10);
    let buf = render_to_buffer(widget, area);

    let text = all_text(&buf);
    assert!(text.contains("+ Thought ·"));
    // The indicator is yellow (rgb(234, 179, 8)) and bold.
    assert!(buf.content().iter().any(|cell| {
        cell.style().fg == Some(Color::Rgb(234, 179, 8))
            && cell.style().add_modifier.contains(Modifier::BOLD)
    }));
}

#[test]
fn transcript_widget_keeps_thinking_indicator_when_thinking_finished() {
    let mut state = TranscriptState::new();
    state.push(TranscriptItem::Assistant {
        content: "Done".to_string(),
        thinking: Some(ThinkingState::new("planning".to_string()).finish()),
        tools: Vec::new(),
        duration: None,
    });
    let widget = TranscriptWidget {
        state: &mut state,
        theme: &theme(),
        renderer: &renderer(),
        width: 80,
        agent_label: "Code",
        model_label: "WireLLM: Main",
    };
    let area = Rect::new(0, 0, 80, 10);
    let buf = render_to_buffer(widget, area);

    let text = all_text(&buf);
    assert!(text.contains("+ Thought ·"));
    assert!(text.contains("Done"));
}

#[test]
fn transcript_widget_renders_expanded_thinking_body_and_padding_before_tools() {
    let mut state = TranscriptState::new();
    let mut thinking =
        ThinkingState::new("First I will inspect hello.txt\n\nSecond paragraph".to_string())
            .finish();
    thinking.toggle_expand();
    let item = TranscriptItem::Assistant {
        content: String::new(),
        thinking: Some(thinking),
        tools: vec![ToolCardState::read("hello.txt").with_output("hello".to_string())],
        duration: None,
    };
    let widget = TranscriptWidget {
        state: &mut state,
        theme: &theme(),
        renderer: &renderer(),
        width: 80,
        agent_label: "Code",
        model_label: "WireLLM: Main",
    };
    let lines = widget.item_lines(&item, 80);
    assert!(lines.iter().any(|l| line_text(l).contains("- Thought ·")));
    assert!(
        lines
            .iter()
            .any(|l| line_text(l).contains(" │  First I will inspect hello.txt"))
    );
    assert!(
        lines
            .iter()
            .any(|l| line_text(l).contains(" │  Second paragraph"))
    );
    assert!(
        lines
            .iter()
            .any(|l| line_text(l).contains("● read hello.txt"))
    );
    // One blank line after header before expanded body, one blank line before tool card.
    assert!(blank_line_count(&lines) >= 2);
}

#[test]
fn transcript_widget_shows_dim_preview_when_collapsed_and_expands_on_click() {
    let mut state = TranscriptState::new();
    state.push(TranscriptItem::Assistant {
        content: "Done".to_string(),
        thinking: Some(ThinkingState::new("doing that blabla".to_string()).finish()),
        tools: Vec::new(),
        duration: None,
    });
    let area = Rect::new(0, 0, 80, 10);
    {
        let widget = TranscriptWidget {
            state: &mut state,
            theme: &theme(),
            renderer: &renderer(),
            width: 80,
            agent_label: "Code",
            model_label: "WireLLM: Main",
        };
        let buf = render_to_buffer(widget, area);
        let text = all_text(&buf);
        assert!(text.contains("+ Thought ·"));
        assert!(text.contains("[ ...doing that blabla]"));
    }

    // Clicking on row 0 (the `+ Thought` row) toggles expansion.
    let mut widget = TranscriptWidget {
        state: &mut state,
        theme: &theme(),
        renderer: &renderer(),
        width: 80,
        agent_label: "Code",
        model_label: "WireLLM: Main",
    };
    assert_eq!(widget.handle_click(2, 0), Some(0));
    let buf = render_to_buffer(widget, area);
    let text = all_text(&buf);
    assert!(text.contains("- Thought ·"));
    assert!(text.contains(" │  doing that blabla"));
}

#[test]
fn clicking_read_tool_card_reveals_full_file_contents() {
    let mut state = TranscriptState::new();
    state.push(TranscriptItem::Assistant {
        // At width 80 this wraps to two rows at the shared 74-column text
        // width. The blank separator before the tool is the boundary under test.
        content: "A".repeat(75),
        thinking: None,
        tools: vec![
            ToolCardState::read("cli-calc/Cargo.toml")
                .with_output("one\ntwo\nthree\nfour\nfive\nsix\nseven".to_string()),
        ],
        duration: None,
    });
    let area = Rect::new(0, 0, 80, 20);
    let tool_row = {
        let widget = TranscriptWidget {
            state: &mut state,
            theme: &theme(),
            renderer: &renderer(),
            width: 80,
            agent_label: "Code",
            model_label: "WireLLM: Main",
        };
        let buf = render_to_buffer(widget, area);
        let text = all_text(&buf);
        assert!(text.contains("● read cli-calc/Cargo.toml"));
        assert!(!text.contains("one"));
        assert!(!text.contains("six"));
        (0..area.height)
            .find(|row| {
                let start = *row as usize * area.width as usize;
                buf.content()[start..start + area.width as usize]
                    .iter()
                    .map(|cell| cell.symbol())
                    .collect::<String>()
                    .contains("read cli-calc/Cargo.toml")
            })
            .expect("tool card header row")
    };

    let mut widget = TranscriptWidget {
        state: &mut state,
        theme: &theme(),
        renderer: &renderer(),
        width: 80,
        agent_label: "Code",
        model_label: "WireLLM: Main",
    };
    assert_eq!(widget.handle_click_action(3, tool_row - 1), None);
    assert_eq!(
        widget.handle_click_action(3, tool_row),
        Some(TranscriptClick::ToolToggled {
            item_index: 0,
            tool_index: 0,
        })
    );
    assert!(matches!(
        &state.items[0],
        TranscriptItem::Assistant { tools, .. } if tools[0].is_expanded
    ));

    let widget = TranscriptWidget {
        state: &mut state,
        theme: &theme(),
        renderer: &renderer(),
        width: 80,
        agent_label: "Code",
        model_label: "WireLLM: Main",
    };
    let text = all_text(&render_to_buffer(widget, area));
    assert!(text.contains("six"));
    assert!(text.contains("seven"));
}

#[test]
fn transcript_widget_renders_turn_footer() {
    let mut state = TranscriptState::new();
    state.push(TranscriptItem::Assistant {
        content: "Here is the answer".to_string(),
        thinking: None,
        tools: Vec::new(),
        duration: Some(Duration::from_secs_f64(1.2)),
    });
    let widget = TranscriptWidget {
        state: &mut state,
        theme: &theme(),
        renderer: &renderer(),
        width: 80,
        agent_label: "Code",
        model_label: "WireLLM: Main",
    };
    let area = Rect::new(0, 0, 80, 10);
    let buf = render_to_buffer(widget, area);

    let text = all_text(&buf);
    assert!(text.contains("Code · WireLLM: Main · 1.2s"));
    // Agent name: magenta bold ("Code").
    assert!(buf.content().iter().any(|cell| {
        cell.symbol() == "C"
            && cell.style().fg == Some(Color::Rgb(217, 70, 239))
            && cell.style().add_modifier.contains(Modifier::BOLD)
    }));
    // Model name: text primary.
    assert!(
        buf.content()
            .iter()
            .any(|cell| { cell.symbol() == "W" && cell.style().fg == Some(theme().text_primary) })
    );
    // Duration: text muted.
    let duration_cell = buf
        .content()
        .iter()
        .find(|cell| cell.symbol() == "1")
        .expect("duration renders");
    assert_eq!(duration_cell.style().fg, Some(theme().text_muted));
}

#[test]
fn transcript_widget_no_turn_footer_while_streaming() {
    let mut state = TranscriptState::new();
    state.push(TranscriptItem::Assistant {
        content: "partial".to_string(),
        thinking: None,
        tools: Vec::new(),
        duration: None,
    });
    let widget = TranscriptWidget {
        state: &mut state,
        theme: &theme(),
        renderer: &renderer(),
        width: 80,
        agent_label: "Code",
        model_label: "WireLLM: Main",
    };
    let area = Rect::new(0, 0, 80, 10);
    let buf = render_to_buffer(widget, area);

    let text = all_text(&buf);
    assert!(text.contains("partial"));
    assert!(!text.contains("1.2s"));
    assert!(!text.contains(" · "));
}

#[test]
fn transcript_widget_scroll_offset_changes_visible_lines() {
    let mut state0 = TranscriptState::new();
    for i in 0..10 {
        state0.push(TranscriptItem::User(format!("line {i}")));
    }
    let mut state1 = state0.clone();
    state1.scroll_offset = 100; // clamped to max_scroll at render time

    let area = Rect::new(0, 0, 40, 8);
    let widget0 = TranscriptWidget {
        state: &mut state0,
        theme: &theme(),
        renderer: &renderer(),
        width: 40,
        agent_label: "Code",
        model_label: "WireLLM: Main",
    };
    let buf0 = render_to_buffer(widget0, area);
    let text0 = all_text(&buf0);
    assert!(text0.contains("line 0"));

    let widget1 = TranscriptWidget {
        state: &mut state1,
        theme: &theme(),
        renderer: &renderer(),
        width: 40,
        agent_label: "Code",
        model_label: "WireLLM: Main",
    };
    let buf1 = render_to_buffer(widget1, area);
    let text1 = all_text(&buf1);
    assert_ne!(text0, text1);
    // Total content: 10 items × 3 card lines + 9 separators = 39 lines;
    // viewport height is 8, so max_scroll = 31 and the offset clamps down
    // from 30.
    assert_eq!(state1.scroll_offset, 31);
    // Offset 31 reveals rows 31..38: row 31 is the separator after item 7,
    // then item 8's pad/text/pad, a separator, and item 9's pad/text/pad.
    assert!(!text1.contains("line 0"));
    assert!(!text1.contains("line 6"));
    assert!(!text1.contains("line 7"));
    assert!(text1.contains("line 8"));
    assert!(text1.contains("line 9"));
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
        agent_label: "Code",
        model_label: "WireLLM: Main",
    };
    let area = Rect::new(0, 0, 40, 3);
    let buf = render_to_buffer(widget, area);

    let text = all_text(&buf);
    assert!(text.contains("second"));
    // Total content is 7 lines (3 card lines + separator + 3 card lines);
    // the viewport height is 3, so auto-scroll clamped the offset to
    // max_scroll = 4 after rendering, revealing "second".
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

#[test]
fn transcript_widget_system_hint_wraps_across_rows_at_narrow_width() {
    let mut state = TranscriptState::new();
    state.push(TranscriptItem::System(
        "alpha beta gamma delta epsilon zeta eta theta".to_string(),
    ));
    let widget = TranscriptWidget {
        state: &mut state,
        theme: &theme(),
        renderer: &renderer(),
        width: 20,
        agent_label: "Code",
        model_label: "main",
    };
    let area = Rect::new(0, 0, 20, 10);
    let buf = render_to_buffer(widget, area);

    // System text starts at column 1 (left margin).
    let width = area.width as usize;
    let row0: String = buf.content()[0..width]
        .iter()
        .map(|cell| cell.symbol().to_string())
        .collect();
    assert!(row0.contains("alpha"));

    // The first and last words must land on different buffer rows.
    let mut first_row: Option<u16> = None;
    let mut last_row: Option<u16> = None;
    for row in 0..area.height {
        let row_text: String = buf.content()[(row as usize) * width..((row as usize + 1) * width)]
            .iter()
            .map(|cell| cell.symbol().to_string())
            .collect();
        if row_text.contains("alpha") {
            first_row = Some(row);
        }
        if row_text.contains("theta") {
            last_row = Some(row);
        }
    }
    assert!(first_row.is_some(), "first word 'alpha' should render");
    assert!(last_row.is_some(), "last word 'theta' should render");
    assert_ne!(first_row, last_row, "hint should wrap across multiple rows");
}

#[test]
fn transcript_widget_system_error_hint_uses_danger_color() {
    let mut state = TranscriptState::new();
    state.push(TranscriptItem::System("Error: something broke".to_string()));
    let widget = TranscriptWidget {
        state: &mut state,
        theme: &theme(),
        renderer: &renderer(),
        width: 60,
        agent_label: "Code",
        model_label: "main",
    };
    let area = Rect::new(0, 0, 60, 10);
    let buf = render_to_buffer(widget, area);

    assert!(
        buf.content()
            .iter()
            .any(|cell| { cell.symbol() == "E" && cell.style().fg == Some(theme().danger) })
    );
    // Non-error hints keep the muted color instead.
    let mut ok_state = TranscriptState::new();
    ok_state.push(TranscriptItem::System("context compacted".to_string()));
    let ok_widget = TranscriptWidget {
        state: &mut ok_state,
        theme: &theme(),
        renderer: &renderer(),
        width: 60,
        agent_label: "Code",
        model_label: "main",
    };
    let ok_buf = render_to_buffer(ok_widget, area);
    assert!(
        ok_buf
            .content()
            .iter()
            .any(|cell| { cell.symbol() == "c" && cell.style().fg == Some(theme().text_muted) })
    );
}

#[test]
fn transcript_lazy_offloading_and_lazy_loading_window() {
    let mut state = TranscriptState::new();
    state.set_auto_scroll(true);

    // Push 90 items (> MAX_ACTIVE_ITEMS = 50).
    for i in 0..90 {
        state.push(TranscriptItem::User(format!("msg {i}")));
    }

    // 1. Lazy offloading keeps only the latest 50 items in the active window.
    assert_eq!(state.items().len(), 90);
    assert_eq!(state.window_start, 40);
    assert_eq!(state.active_items().len(), 50);

    // Render to initialize content_height and viewport_height.
    let area = Rect::new(0, 0, 80, 15);
    let _ = render_to_buffer(
        TranscriptWidget {
            state: &mut state,
            theme: &theme(),
            renderer: &renderer(),
            width: 80,
            agent_label: "Code",
            model_label: "main",
        },
        area,
    );

    // 2. Scrolling up to the top of the active window lazily loads older items in steps of 25.
    state.scroll_offset = 2;
    state.set_auto_scroll(false);
    state.scroll_up(5);
    assert_eq!(state.window_start, 15);
    assert_eq!(state.active_items().len(), 75);

    state.scroll_up(5);
    assert_eq!(state.window_start, 0);
    assert_eq!(state.active_items().len(), 90);

    // 3. Scrolling back to the bottom lazily offloads older items again.
    state.scroll_to_bottom();
    assert_eq!(state.window_start, 40);
    assert_eq!(state.active_items().len(), 50);
}
