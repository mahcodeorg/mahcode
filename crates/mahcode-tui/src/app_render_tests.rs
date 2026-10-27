//! Tests for rendering on [`App`].
//! Tests live in this sibling file per the project's mandatory test-separation
//! rule: never at the bottom of `app.rs`.

use super::app_tests::{buf_text, enter, esc, render_app, type_text, ws_sender};
use super::App;
use crate::{TuiTheme, TranscriptItem, WsServerMessage};
use crate::app::{OverseerRunInfo, SidePanelMode, SubagentInfo};
use mahcode_core::{MessageId, SessionId, SystemEvent, TokenUsage};
use ratatui::style::{Color, Modifier};
use ratatui::layout::Rect;
use std::time::{Duration, Instant};

#[test]
fn render_draws_body_input_and_status_without_panicking() {
    let mut app = App::new();
    app.cwd = "/work/mahcode".to_string();
    app.git_branch = "main".to_string();
    let buf = render_app(&app, Rect::new(0, 0, 100, 40));
    let text = buf_text(&buf);

    // The top header band is gone: no connection chip, model tag, or
    // overseer pill at the top of the screen.
    assert!(!text.contains("○ Disconnected"));
    assert!(!text.contains("● Connected"));
    assert!(!text.contains("Model:"));
    assert!(!text.contains("Overseer:"));
    // No placeholder text is rendered on the input card.
    assert!(!text.contains("Type a message..."));
    assert!(text.contains("/work/mahcode:main"));
    assert!(text.contains("0.0K (0%)"));
    assert!(text.contains("Code · WireLLM / main · high"));
    assert!(text.contains("?: help"));
    assert!(text.contains("tab: side panel"));
}

#[test]
fn status_line_shows_session_token_metric() {
    let mut app = App::new();
    app.cwd = "/Users/nc/work/mahcode".to_string();
    app.git_branch = "feature-input-box".to_string();
    let session = SessionId::new();
    app.handle_server_message(WsServerMessage::Subscribed { session_id: Some(session) }, &ws_sender());
    app.handle_server_message(WsServerMessage::Event(SystemEvent::StepProgress {
        session_id: session,
        step_index: 0,
        token_usage: TokenUsage {
            input_tokens: 33_500,
            ..Default::default()
        },
        duration_ms: 0,
    }), &ws_sender());

    let buf = render_app(&app, Rect::new(0, 0, 120, 40));
    let text = buf_text(&buf);

    assert!(text.contains("/Users/nc/work/mahcode:feature-input-box"));
    // 33,500 total tokens out of the 1,000,000 context window: "33.5K (3%)".
    assert!(text.contains("33.5K (3%)"));
    assert!(text.contains("ctrl+p commands"));
    assert!(text.contains("?: help"));
    assert!(text.contains("tab: side panel"));
}

#[test]
fn status_line_shows_zero_token_metric_before_any_usage() {
    let mut app = App::new();
    app.cwd = "/Users/nc/work/mahcode".to_string();
    app.git_branch = "main".to_string();
    let buf = render_app(&app, Rect::new(0, 0, 120, 40));
    let text = buf_text(&buf);

    assert!(text.contains("0.0K (0%)"));
    assert_eq!(app.session_token_usage.total(), 0);
}

#[test]
fn telemetry_drawer_renders_open_code_readout() {
    let mut app = App::new();
    let session = SessionId::new();
    app.handle_server_message(WsServerMessage::Subscribed { session_id: Some(session) }, &ws_sender());
    app.handle_server_message(WsServerMessage::Event(SystemEvent::StepProgress {
        session_id: session,
        step_index: 0,
        token_usage: TokenUsage {
            input_tokens: 5_000,
            output_tokens: 3_000,
            ..Default::default()
        },
        duration_ms: 0,
    }), &ws_sender());
    app.side_panel = SidePanelMode::Telemetry;
    app.cwd = "/Users/nc/work/mahcode".to_string();

    let buf = render_app(&app, Rect::new(0, 0, 200, 60));
    let text = buf_text(&buf);

    // Session-title header (bold white).
    assert!(text.contains("Interactive Session"));
    // Context section.
    assert!(text.contains("Context"));
    // 8,000 total tokens / 1,000,000 window = 0%; spend = (5,000*3 + 3,000*15)/1e6 = $0.06.
    assert!(text.contains("8,000 tokens"));
    assert!(text.contains("0% used"));
    assert!(text.contains("$0.06 spent"));
    // Overseer & MCP sections.
    assert!(text.contains("▼ Overseer"));
    assert!(text.contains("▼ MCP & Tools"));
    assert!(!text.contains("▼ Overseer & MCP"));
    assert!(text.contains("● watcher"));
    assert!(text.contains("● onstop"));
    assert!(text.contains("● compact"));
    assert!(text.contains("● wirellm-gateway"));
    // Overseer processes idle/gray by default; only the gateway is connected.
    assert!(!text.contains("Active"));
    assert!(text.contains("Idle"));
    assert!(text.contains("Connected"));
    // Project directory on the bottom row.
    assert!(text.contains("~/work/mahcode"));

    // Green dots for Active/Connected rows, gray dot for Idle.
    let theme = TuiTheme::dark();
    let buf = render_app(&app, Rect::new(0, 0, 200, 60));
    assert!(buf
        .content()
        .iter()
        .any(|cell| cell.symbol() == "●" && cell.style().fg == Some(theme.success)));
    assert!(buf
        .content()
        .iter()
        .any(|cell| cell.symbol() == "●" && cell.style().fg == Some(theme.text_muted)));
}

#[test]
fn status_line_shows_abort_message_instead_of_cwd() {
    let mut app = App::new();
    app.cwd = "/Users/nc/work/mahcode".to_string();
    app.git_branch = "main".to_string();
    app.handle_key_event(esc(), &ws_sender());
    let buf = render_app(&app, Rect::new(0, 0, 120, 40));
    let text = buf_text(&buf);
    assert!(text.contains("Press ESC again to abort"));
    assert!(!text.contains("/Users/nc/work/mahcode:main"));

    app.handle_key_event(esc(), &ws_sender());
    let buf = render_app(&app, Rect::new(0, 0, 120, 40));
    assert!(buf_text(&buf).contains("Run aborted"));
}

#[test]
fn render_shows_agent_model_reasoning_subline() {
    let mut app = App::new();
    app.input.model_label = "claude-3-7-sonnet".to_string();
    let buf = render_app(&app, Rect::new(0, 0, 100, 40));
    assert!(buf_text(&buf).contains("Code · claude-3-7-sonnet · high"));
}

#[test]
fn render_shows_transcript_items() {
    let mut app = App::new();
    app.transcript.push(TranscriptItem::User("ping".to_string()));
    let buf = render_app(&app, Rect::new(0, 0, 100, 40));
    let text = buf_text(&buf);
    // No "You" header; no ">" prompt; the user message lives in its card.
    assert!(!text.contains("You"));
    assert!(!text.contains(">"));
    assert!(text.contains("ping"));
    // The card carries a magenta left border on a dark surface.
    assert!(buf.content().iter().any(|cell| {
        cell.symbol() == "│"
            && cell.style().fg == Some(Color::Rgb(217, 70, 239))
            && cell.style().bg == Some(Color::Rgb(18, 18, 20))
            && cell.style().add_modifier.contains(Modifier::BOLD)
    }));
}

#[test]
fn render_shows_side_drawer() {
    let mut app = App::new();
    app.side_panel = SidePanelMode::Telemetry;
    let buf = render_app(&app, Rect::new(0, 0, 100, 40));
    assert!(buf_text(&buf).contains("Interactive Session"));

    app.subagents.push(SubagentInfo {
        session_id: SessionId::new(),
        agent: "rust-coder".to_string(),
        status: "running".to_string(),
    });
    app.side_panel = SidePanelMode::Subagent(0);
    let buf = render_app(&app, Rect::new(0, 0, 100, 40));
    // The drawer border carries no title; the subagent readout renders as
    // body text inside the padding.
    assert!(buf_text(&buf).contains("rust-coder — running"));

    app.overseer_runs.push(OverseerRunInfo {
        session_id: SessionId::new(),
        recipe: "watcher".to_string(),
        action_taken: "poke".to_string(),
        duration_ms: 100,
    });
    app.side_panel = SidePanelMode::Overseer(Some(0));
    let buf = render_app(&app, Rect::new(0, 0, 100, 40));
    assert!(buf_text(&buf).contains("watcher — poke (100 ms)"));
}

#[test]
fn render_draws_active_modal_overlay() {
    let mut app = App::new();
    type_text(&mut app, "/help", &ws_sender());
    app.handle_key_event(enter(), &ws_sender());
    let buf = render_app(&app, Rect::new(0, 0, 80, 24));
    assert!(buf_text(&buf).contains("Keybindings"));
}

#[test]
fn render_shows_abort_status_line() {
    let mut app = App::new();
    app.handle_key_event(esc(), &ws_sender());
    let buf = render_app(&app, Rect::new(0, 0, 100, 40));
    assert!(buf_text(&buf).contains("Press ESC again to abort"));

    app.handle_key_event(esc(), &ws_sender());
    let buf = render_app(&app, Rect::new(0, 0, 100, 40));
    assert!(buf_text(&buf).contains("Run aborted"));
}

#[test]
fn render_shows_running_animation_at_bottom_of_transcript() {
    let mut app = App::new();
    app.is_running = true;
    // animation_tick 0: the five blocks run dark purple → bright magenta.
    let buf = render_app(&app, Rect::new(0, 0, 100, 40));
    let text = buf_text(&buf);
    assert!(text.contains("... █████ esc interrupt"));

    // The animation lives on the last row of the transcript area. The body
    // is 31 rows tall (rows 2..32), so the animation is on row 32, one row
    // above the gap above the input card (which starts at row 34).
    //
    // Indented by 2 columns from the transcript's left edge: dots at cols
    // 2-4, space at 5, blocks at 6-10, space at 11, "esc interrupt" at
    // col 12+.
    let anim_row = 32 * 100;
    let row: Vec<_> = buf.content()[anim_row..anim_row + 16].iter().collect();
    assert_eq!(row[0].symbol(), " "); // left of the indented animation
    assert_eq!(row[1].symbol(), " ");
    assert_eq!(row[2].symbol(), "."); // first magenta dot col 2
    assert_eq!(row[2].style().fg, Some(Color::Rgb(217, 70, 239))); // magenta dots
    assert_eq!(row[5].symbol(), " "); // space after the dots col 5
    assert_eq!(row[6].symbol(), "█"); // first block col 6
    assert_eq!(row[6].style().fg, Some(Color::Rgb(58, 20, 60))); // gradient start
    assert_eq!(row[10].style().fg, Some(Color::Rgb(217, 70, 239))); // gradient end col 10
    assert_eq!(row[11].symbol(), " "); // space before the hint col 11
    assert_eq!(row[12].symbol(), "e"); // "esc interrupt" col 12
    assert_eq!(row[12].style().fg, Some(Color::Rgb(200, 240, 255))); // light cyan

    // The animation never overlaps the input card's cyan left border: row 34
    // is the card's first row and its left border at column 1 is untouched.
    let border_cell = buf.cell((1, 34)).expect("input card border cell");
    assert_eq!(border_cell.symbol(), "│");
    assert_eq!(border_cell.style().fg, Some(Color::Rgb(34, 211, 238)));
    assert!(border_cell.style().add_modifier.contains(Modifier::BOLD));
}

#[test]
fn render_running_animation_cycles_gradient_across_ticks() {
    let mut app = App::new();
    app.is_running = true;

    let buf0 = render_app(&app, Rect::new(0, 0, 100, 40));
    // The animation is indented by 2 columns: blocks start at column 6, row 32.
    let first_block = &buf0.content()[(32 * 100) + 6];
    assert_eq!(first_block.style().fg, Some(Color::Rgb(58, 20, 60)));

    app.animation_tick = 1;
    let buf1 = render_app(&app, Rect::new(0, 0, 100, 40));
    let first_block = &buf1.content()[(32 * 100) + 6];
    assert_eq!(first_block.style().fg, Some(Color::Rgb(88, 28, 90)));

    app.animation_tick = 4;
    let buf4 = render_app(&app, Rect::new(0, 0, 100, 40));
    let first_block = &buf4.content()[(32 * 100) + 6];
    assert_eq!(first_block.style().fg, Some(Color::Rgb(217, 70, 239)));
}

#[test]
fn render_shows_user_message_card() {
    let mut app = App::new();
    app.transcript.push(TranscriptItem::User("ping".to_string()));
    let buf = render_app(&app, Rect::new(0, 0, 100, 40));
    let text = buf_text(&buf);

    assert!(!text.contains("You"));
    assert!(!text.contains(">"));
    assert!(text.contains("ping"));
    // Single magenta left border on a dark surface card.
    assert!(buf.content().iter().any(|cell| {
        cell.symbol() == "│"
            && cell.style().fg == Some(Color::Rgb(217, 70, 239))
            && cell.style().bg == Some(Color::Rgb(18, 18, 20))
            && cell.style().add_modifier.contains(Modifier::BOLD)
    }));
    // The header bar occupies row 0 and the header gap row 1, so the
    // transcript starts at row 2: top padding row at row 2, the card bar at
    // col 1 (left margin), and the text at col 3 on row 3.
    let text_cell = &buf.content()[303];
    assert_eq!(text_cell.symbol(), "p");
    assert_eq!(text_cell.style().bg, Some(Color::Rgb(18, 18, 20)));
    // Card bar at column 0 of the first transcript row.
    assert!(buf.content().iter().any(|cell| {
        cell.symbol() == "│"
            && cell.style().fg == Some(Color::Rgb(217, 70, 239))
            && cell.style().bg == Some(Color::Rgb(18, 18, 20))
            && cell.style().add_modifier.contains(Modifier::BOLD)
    }));
}

#[test]
fn render_shows_thinking_indicator_while_turn_streams() {
    let mut app = App::new();
    let session = SessionId::new();
    app.handle_server_message(WsServerMessage::Subscribed { session_id: Some(session) }, &ws_sender());
    let message_id = MessageId::new();
    app.handle_server_message(WsServerMessage::Event(SystemEvent::ThinkingDelta {
        session_id: session,
        message_id,
        delta: "planning the edit".into(),
    }), &ws_sender());

    let buf = render_app(&app, Rect::new(0, 0, 100, 40));
    let text = buf_text(&buf);
    assert!(text.contains("+ Thought ·"));
    assert!(buf.content().iter().any(|cell| {
        cell.style().fg == Some(Color::Rgb(234, 179, 8))
            && cell.style().add_modifier.contains(Modifier::BOLD)
    }));
}

#[test]
fn render_shows_turn_footer_after_completion() {
    let mut app = App::new();
    let session = SessionId::new();
    app.handle_server_message(WsServerMessage::Subscribed { session_id: Some(session) }, &ws_sender());
    let message_id = MessageId::new();
    app.handle_server_message(WsServerMessage::Event(SystemEvent::TokenDelta {
        session_id: session,
        message_id,
        delta: "Done.".into(),
    }), &ws_sender());
    // Backdate the turn start so the footer shows 1.2s.
    app.pending_assistant
        .as_mut()
        .expect("pending assistant is tracked")
        .started_at = Instant::now() - Duration::from_secs_f64(1.2);
    app.handle_server_message(WsServerMessage::Event(SystemEvent::TurnCompleted {
        session_id: session,
        duration_ms: 1200,
    }), &ws_sender());

    let buf = render_app(&app, Rect::new(0, 0, 100, 40));
    let text = buf_text(&buf);
    assert!(text.contains("Done."));
    assert!(text.contains("Code · WireLLM / main · 1.2s"));
    assert!(!text.contains("+ Thought ·"));
    // Agent name: magenta bold ("Code").
    assert!(buf.content().iter().any(|cell| {
        cell.symbol() == "C"
            && cell.style().fg == Some(Color::Rgb(217, 70, 239))
            && cell.style().add_modifier.contains(Modifier::BOLD)
    }));
}

#[test]
fn render_header_shows_connection_dot_and_session_title() {
    let buf = render_app(&App::new(), Rect::new(0, 0, 100, 40));
    let text = buf_text(&buf);

    // No model readout and no overseer pill in the top header.
    assert!(!text.contains("Overseer:"));
    assert!(!text.contains("claude-3-7-sonnet"));
    assert!(!text.contains("—"));
    assert!(text.contains("Interactive Session"));

    // Disconnected: red dot at the top-left corner.
    let dot = &buf.content()[0];
    assert_eq!(dot.symbol(), "●");
    assert_eq!(dot.style().fg, Some(Color::Rgb(239, 68, 68)));

    // One space, then the bold readable session title.
    let space = &buf.content()[1];
    assert_eq!(space.symbol(), " ");
    let title = &buf.content()[2];
    assert_eq!(title.symbol(), "I");
    assert_eq!(title.style().fg, Some(Color::Rgb(240, 240, 245)));
    assert!(title.style().add_modifier.contains(Modifier::BOLD));

    // Nothing right-aligned after the title: the rest of the header row is
    // blank. ("Interactive Session" is 19 cells starting at column 2.)
    let tail: String = buf.content()[21..100]
        .iter()
        .map(|cell| cell.symbol().to_string())
        .collect();
    assert_eq!(tail, " ".repeat(79));

    // Connected: green dot.
    let mut app = App::new();
    app.connected = true;
    let buf = render_app(&app, Rect::new(0, 0, 100, 40));
    let dot = &buf.content()[0];
    assert_eq!(dot.symbol(), "●");
    assert_eq!(dot.style().fg, Some(Color::Rgb(74, 222, 128)));
}

#[test]
fn render_side_drawer_has_subtle_left_border_and_inner_padding() {
    let mut app = App::new();
    app.side_panel = SidePanelMode::Telemetry;
    app.cwd = "/Users/nc/work/mahcode".to_string();
    let buf = render_app(&app, Rect::new(0, 0, 100, 40));
    let text = buf_text(&buf);
    assert!(text.contains("Interactive Session"));
    assert!(text.contains("Context"));

    // Drawer: 30% of 100 columns below the header → x = 70, y = 2, 30
    // columns wide. With the header gap and input gap the body is 31 rows tall (rows 2..32),
    // so the drawer border spans rows 2..33.
    let drawer_x = 70;
    // A single vertical left border (`│`) in a subtle dark color — no
    // corner glyphs and no title in the border.
    for row in 2..33 {
        let cell = buf.cell((drawer_x, row)).expect("drawer border cell");
        assert_eq!(cell.symbol(), "│");
        assert_eq!(cell.style().fg, Some(Color::Rgb(40, 40, 48)));
    }
    let top_row: String = buf.content()[200..300]
        .iter()
        .map(|cell| cell.symbol().to_string())
        .collect();
    assert!(!top_row.contains("┌"));
    assert!(!top_row.contains("Telemetry"));

    // 2-col left padding from the divider `│` and 1-row top padding: the
    // divider sits at col 70, padding at cols 71-72, telemetry text starts
    // at col 73, row 3.
    let first_text = buf.cell((73, 3)).expect("first telemetry line cell");
    assert_eq!(first_text.symbol(), "I");
    assert_eq!(buf.cell((71, 3)).unwrap().symbol(), " ");
    assert_eq!(buf.cell((72, 3)).unwrap().symbol(), " ");
}
