//! Tests for rendering on [`App`].
//! Tests live in this sibling file per the project's mandatory test-separation
//! rule: never at the bottom of `app.rs`.

use super::App;
use super::app_tests::{buf_text, enter, esc, render_app, type_text, ws_sender};
use crate::app::{SidePanelMode, SubagentInfo};
use crate::{SkillSuggestion, TranscriptItem, TuiModal, TuiTheme, WsServerMessage, modal_rect};
use mahcode_core::{MessageId, SessionId, SystemEvent, TokenUsage};
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier};
use std::time::{Duration, Instant};

#[test]
fn render_draws_body_input_and_status_without_panicking() {
    let mut app = App::new();
    app.cwd = "/work/mahcode".to_string();
    app.git_branch = "main".to_string();
    // Keep enough room in Chat for the full path and right-side status hints
    // now that the sessions column occupies 28 columns.
    let buf = render_app(&app, Rect::new(0, 0, 180, 40));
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
    assert!(text.contains("0.0K session"));
    assert!(text.contains("Code · high"));
    assert!(text.contains("?: help"));
    assert!(text.contains("tab: side panel"));
}

#[test]
fn chat_composer_text_aligns_with_user_message_text_after_sidebar() {
    let mut app = App::new();
    app.active_session_id = Some(SessionId::new());
    app.transcript
        .push(TranscriptItem::User("USERMARKER".into()));
    app.transcript.push(TranscriptItem::Assistant {
        content: "ASSISTANTMARKER".into(),
        thinking: None,
        tools: Vec::new(),
        duration: None,
    });
    app.input.insert_str("COMPOSERMARKER");

    let sidebar_width = 28;
    let chat_x = sidebar_width;
    let text_x = chat_x + 4;
    let buf = render_app(&app, Rect::new(0, 0, 180, 40));

    // The Chat frame and Sessions panel share their top/bottom edges. Message
    // and composer accents align on the Chat inner edge; their text starts in
    // the same column without painting over the frame or Sessions column.
    assert_eq!(buf[(0, 2)].symbol(), "╭");
    assert_eq!(buf[(chat_x, 2)].symbol(), "╭");
    assert_eq!(buf[(0, 39)].symbol(), "╰");
    assert_eq!(buf[(chat_x, 39)].symbol(), "╰");
    assert_eq!(buf[(chat_x + 1, 3)].symbol(), " "); // breathing row below title
    assert_eq!(buf[(chat_x, 4)].symbol(), "│"); // frame border remains intact
    assert_eq!(buf[(chat_x + 1, 4)].symbol(), "│");
    assert_eq!(
        buf[(chat_x + 1, 4)].style().fg,
        Some(Color::Rgb(217, 70, 239))
    );
    let user_text = find_text(&buf, "USERMARKER", 4, 30).expect("user message text");
    let assistant_text = find_text(&buf, "ASSISTANTMARKER", 4, 30).expect("assistant text");
    let composer_text = find_text(&buf, "COMPOSERMARKER", 30, 36).expect("composer text");
    assert_eq!(user_text.0, text_x);
    assert_eq!(assistant_text.0, text_x);
    assert_eq!(composer_text.0, text_x);
    assert_eq!(buf[(text_x - 1, user_text.1)].symbol(), " ");
    assert_eq!(buf[(text_x - 1, assistant_text.1)].symbol(), " ");
    assert_eq!(buf[(text_x - 1, composer_text.1)].symbol(), " ");
    assert_eq!(buf[(chat_x + 1, 34)].symbol(), "│");
    assert_eq!(buf[(chat_x + 1, 34)].style().fg, Some(app.theme.accent));
    assert_eq!(buf[(chat_x, user_text.1)].symbol(), "│");
    assert_eq!(buf[(chat_x, 3)].style().fg, Some(app.theme.border));
}

#[test]
fn unframed_composer_text_aligns_with_transcript_after_inset_reduction() {
    let mut app = App::new();
    app.transcript.push(TranscriptItem::Assistant {
        content: "ASSISTANTMARKER".into(),
        thinking: None,
        tools: Vec::new(),
        duration: None,
    });
    app.input.insert_str("COMPOSERMARKER");

    let buf = render_app(&app, Rect::new(0, 0, 80, 30));
    let transcript_text = find_text(&buf, "ASSISTANTMARKER", 0, 20).unwrap();
    let composer_text = find_text(&buf, "COMPOSERMARKER", 20, 28).unwrap();

    assert_eq!(transcript_text.0, 4);
    assert_eq!(composer_text.0, transcript_text.0);
    assert_eq!(buf[(1, composer_text.1)].symbol(), "│");
}

#[test]
fn assistant_transcript_is_inset_and_wraps_before_the_chat_border() {
    let mut app = App::new();
    let message = "A".repeat(147);
    app.transcript.push(TranscriptItem::Assistant {
        content: message,
        thinking: None,
        tools: Vec::new(),
        duration: None,
    });
    let buf = render_app(&app, Rect::new(0, 0, 180, 40));

    let chat_border_x = 28;
    let content_x = chat_border_x + 4;
    assert_eq!(buf[(chat_border_x, 4)].symbol(), "│");
    assert_eq!(buf[(content_x - 1, 4)].symbol(), " ");
    assert_eq!(buf[(content_x, 4)].symbol(), "A");
    // The 146-column content area ends one cell before the panel border.
    assert_eq!(buf[(content_x + 145, 4)].symbol(), "A");
    assert_eq!(buf[(content_x + 146, 4)].symbol(), " ");
    assert_eq!(buf[(content_x, 5)].symbol(), "A");
}

#[test]
fn transcript_cards_never_paint_over_sessions_or_chat_border() {
    let area = Rect::new(0, 0, 180, 40);
    let mut app = App::new();
    app.transcript.push(TranscriptItem::User(
        "message that must remain in Chat".into(),
    ));
    let rendered = render_app(&app, area);

    let empty = App::new();
    let baseline = render_app(&empty, area);
    let chat_border_x = 28;
    for y in 0..area.height {
        // Include the Chat frame's left border: the previous layout widened
        // the transcript over this cell to place the magenta rail there.
        for x in 0..=chat_border_x {
            assert_eq!(
                rendered[(x, y)].symbol(),
                baseline[(x, y)].symbol(),
                "transcript changed the Sessions symbol at ({x}, {y})"
            );
            assert_eq!(
                rendered[(x, y)].style(),
                baseline[(x, y)].style(),
                "transcript changed the Sessions style at ({x}, {y})"
            );
        }
    }
}

#[test]
fn framed_chat_user_and_composer_wrap_at_the_same_content_width() {
    let mut app = App::new();
    let message = "x".repeat(147);
    app.transcript.push(TranscriptItem::User(message.clone()));
    app.input.insert_str(&message);
    let buf = render_app(&app, Rect::new(0, 0, 180, 40));

    // The transcript viewport clips to the Chat inner rectangle. Its rail is
    // one cell inside the frame, while the card and composer text still align.
    let text_x = 28 + 4;
    let last_text_x = text_x + 145;
    assert_eq!(buf[(28, 4)].symbol(), "│");
    assert_eq!(buf[(29, 4)].symbol(), "│");
    assert_eq!(buf[(29, 4)].style().fg, Some(Color::Rgb(217, 70, 239)));
    assert_eq!(buf[(text_x, 5)].symbol(), "x");
    assert_eq!(buf[(last_text_x, 5)].symbol(), "x");
    assert_eq!(buf[(text_x + 146, 5)].symbol(), " ");
    assert_eq!(buf[(text_x, 35)].symbol(), "x");
    assert_eq!(buf[(last_text_x, 34)].symbol(), "x");
    assert_eq!(buf[(text_x + 146, 34)].symbol(), " ");
}

fn find_text(
    buf: &ratatui::buffer::Buffer,
    text: &str,
    start_y: u16,
    end_y: u16,
) -> Option<(u16, u16)> {
    let chars: Vec<_> = text.chars().collect();
    (start_y..end_y).find_map(|y| {
        (0..buf.area.width.saturating_sub(chars.len() as u16) + 1).find_map(|x| {
            chars
                .iter()
                .enumerate()
                .all(|(offset, ch)| buf[(x + offset as u16, y)].symbol() == ch.to_string())
                .then_some((x, y))
        })
    })
}

#[test]
fn status_line_shows_session_token_metric() {
    let mut app = App::new();
    app.cwd = "/Users/nc/work/mahcode".to_string();
    app.git_branch = "feature-input-box".to_string();
    let session = SessionId::new();
    app.handle_server_message(
        WsServerMessage::Subscribed {
            session_id: Some(session),
        },
        &ws_sender(),
    );
    app.handle_server_message(
        WsServerMessage::Event(SystemEvent::StepProgress {
            session_id: session,
            step_index: 0,
            token_usage: TokenUsage {
                cost_nanos: 0,
                list_cost_nanos: 0,
                input_tokens: 33_500,
                ..Default::default()
            },
            duration_ms: 0,
        }),
        &ws_sender(),
    );

    let buf = render_app(&app, Rect::new(0, 0, 180, 40));
    let text = buf_text(&buf);

    assert!(text.contains("/Users/nc/work/mahcode:feature-input-box"));
    assert!(text.contains("33.5K session"));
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

    assert!(text.contains("0.0K session"));
    assert_eq!(app.session_token_usage.total(), 0);
}

#[test]
fn telemetry_drawer_renders_open_code_readout() {
    let mut app = App::new();
    let session = SessionId::new();
    app.handle_server_message(
        WsServerMessage::Subscribed {
            session_id: Some(session),
        },
        &ws_sender(),
    );
    app.handle_server_message(
        WsServerMessage::Event(SystemEvent::StepProgress {
            session_id: session,
            step_index: 0,
            token_usage: TokenUsage {
                cost_nanos: 0,
                list_cost_nanos: 0,
                input_tokens: 5_000,
                output_tokens: 3_000,
                ..Default::default()
            },
            duration_ms: 0,
        }),
        &ws_sender(),
    );
    app.side_panel = SidePanelMode::Telemetry;
    app.cwd = "/Users/nc/work/mahcode".to_string();
    app.watchdog_enabled = true;
    app.compaction_settings = Some(crate::telemetry::CompactionSettingsInfo {
        model: Some("provider/compact-model".into()),
        context_limit: Some(32_000),
        session_model_context_window: Some(128_000),
        custom_prompt: true,
        settings_valid: true,
    });
    app.mcp_servers = vec![crate::telemetry::McpStatusRow::new(
        "wirellm-gateway",
        "Connected",
        true,
    )];

    let buf = render_app(&app, Rect::new(0, 0, 200, 60));
    let text = buf_text(&buf);

    // Session-title header (bold white).
    assert!(text.contains("Interactive Session"));
    // Cumulative session usage is distinct from current context occupancy.
    assert!(text.contains("Session:"));
    assert!(text.contains("8,000 cumulative tokens") || text.contains("Session: 8,000"));
    assert!(text.contains("Prompt:") || text.contains("Current prompt context"));
    assert!(text.contains("0.5%"));
    assert!(!text.contains("spent"));
    // MCP telemetry remains; Overseer rows are retired.
    assert!(text.contains("▼ MCP & Tools"));
    assert!(!text.contains("Overseer"));
    assert!(!text.contains("watcher"));
    assert!(!text.contains("onstop"));
    assert!(text.contains("Project compaction"));
    assert!(text.contains("Configured: 32,000 tokens") || text.contains("Configured: 32K"));
    assert!(text.contains("Model cap: 128,000 tokens") || text.contains("Model cap: 128K"));
    assert!(text.contains("Effective: 32,000 tokens") || text.contains("Effective: 32K"));
    assert!(text.contains("provider/compact-model"));
    assert!(text.contains("Instructions: custom"));
    assert!(text.contains("● wirellm-gateway"));
    assert!(text.contains("Connected"));
    // Project directory on the bottom row.
    assert!(text.contains("/work/mahcode") || text.contains("~/work/mahcode"));

    // Green dots for Active/Connected rows, gray dot for Idle.
    let theme = TuiTheme::dark();
    let buf = render_app(&app, Rect::new(0, 0, 200, 60));
    assert!(
        buf.content()
            .iter()
            .any(|cell| cell.symbol() == "●" && cell.style().fg == Some(theme.success))
    );
    assert!(!buf.content().iter().any(|cell| {
        cell.symbol() == "●" && cell.style().fg == Some(theme.text_muted)
    }));
}

#[test]
fn status_line_hides_abort_message_when_session_is_idle() {
    let mut app = App::new();
    app.cwd = "/Users/nc/work/mahcode".to_string();
    app.git_branch = "main".to_string();
    app.handle_key_event(esc(), &ws_sender());
    let buf = render_app(&app, Rect::new(0, 0, 120, 40));
    let text = buf_text(&buf);
    assert!(!text.contains("Press ESC"));
    assert!(!text.contains("esc to abort"));
    assert!(text.contains("/Users/nc/work/mahcode:main"));
}

#[test]
fn render_shows_agent_model_reasoning_subline() {
    let mut app = App::new();
    app.input.model_label = "claude-3-7-sonnet".to_string();
    let buf = render_app(&app, Rect::new(0, 0, 100, 40));
    assert!(buf_text(&buf).contains("Code · claude-3-7-sonnet · high"));
}

#[test]
fn skill_suggestion_popup_height_tracks_five_visible_entries() {
    let mut app = App::new();
    app.set_available_skills(
        (0..8)
            .map(|index| SkillSuggestion {
                name: format!("skill-{index}"),
                description: format!("Description {index}"),
                source_dir: format!("/skills/skill-{index}").into(),
            })
            .collect(),
    );
    type_text(&mut app, "@", &ws_sender());

    let buf = render_app(&app, Rect::new(0, 0, 100, 40));
    let text = buf_text(&buf);

    // Five entries occupy ten inner rows plus the popup borders. The popup
    // starts at row 21 in this terminal, instead of reserving space for all
    // eight matches and leaving a blank block beneath the rendered entries.
    assert_eq!(
        buf.content()
            .iter()
            .enumerate()
            .find(|(_, cell)| cell.symbol() == "┌")
            .map(|(index, _)| index / 100),
        Some(21)
    );
    assert_eq!(text.matches("@skill-").count(), 5);
}

#[test]
fn child_context_uses_provider_metadata_for_the_child_model() {
    let mut app = App::new();
    let child_id = SessionId::new();
    app.active_model = Some("openai/parent-model".into());
    app.available_models = vec![
        crate::modals::ModelSummary {
            id: "openai/parent-model".into(),
            provider: "openai".into(),
            name: "Parent model".into(),
            context_window_tokens: Some(128_000),
        },
        crate::modals::ModelSummary {
            id: "anthropic/child-model".into(),
            provider: "anthropic".into(),
            name: "Child model".into(),
            context_window_tokens: Some(200_000),
        },
    ];
    app.subagents.push(SubagentInfo {
        session_id: child_id,
        agent: "coder".into(),
        status: "completed".into(),
    });
    app.side_panel = SidePanelMode::Subagent(0);
    let view = app.subagent_views.entry(child_id).or_default();
    view.model_id = Some("anthropic/child-model".into());
    view.current_prompt_input_tokens = Some(50_000);
    view.token_usage.input_tokens = 70_000;

    let text = buf_text(&render_app(&app, Rect::new(0, 0, 100, 30)));

    assert!(text.contains("50,000 / 200,000 tokens"));
    assert!(text.contains("(25.0%)"));
    assert!(text.contains("70,000 cumulative tokens"));
    assert!(!text.contains("$"));
}

#[test]
fn unknown_explicit_child_model_uses_one_million_fallback_not_parent_limit() {
    let mut app = App::new();
    let child_id = SessionId::new();
    app.active_model = Some("openai/parent-model".into());
    app.available_models.push(crate::modals::ModelSummary {
        id: "openai/parent-model".into(),
        provider: "openai".into(),
        name: "Parent model".into(),
        context_window_tokens: Some(128_000),
    });
    app.subagents.push(SubagentInfo {
        session_id: child_id,
        agent: "coder".into(),
        status: "running".into(),
    });
    app.side_panel = SidePanelMode::Subagent(0);
    let view = app.subagent_views.entry(child_id).or_default();
    view.model_id = Some("vendor/explicit-child-override".into());
    view.current_prompt_input_tokens = Some(50_000);

    let text = buf_text(&render_app(&app, Rect::new(0, 0, 100, 30)));

    assert!(text.contains("50,000 / 1,000,000 tokens"));
    assert!(text.contains("(5.0%)"));
    assert!(!text.contains("50,000 / 128,000 tokens"));
}

#[test]
fn render_shows_transcript_items() {
    let mut app = App::new();
    app.transcript
        .push(TranscriptItem::User("ping".to_string()));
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
fn app_renders_one_fully_painted_modal_frame_without_nested_backdrop() {
    let mut app = App::new();
    app.active_modal = Some(TuiModal::Help);
    let area = Rect::new(0, 0, 100, 40);
    let popup = modal_rect(area, 80, 65, 40, area.width, 10, area.height);
    let buf = render_app(&app, area);

    let inner_cell = buf.cell((popup.x + 1, popup.y + 1)).unwrap();
    assert_eq!(inner_cell.style().bg, Some(app.theme.surface));
    assert_eq!(inner_cell.symbol(), " ");
}

#[test]
fn render_does_not_show_abort_prompt_when_idle() {
    let mut app = App::new();
    app.handle_key_event(esc(), &ws_sender());
    let buf = render_app(&app, Rect::new(0, 0, 100, 40));
    assert!(!buf_text(&buf).contains("Press ESC"));
}

#[test]
fn render_shows_running_animation_in_status_bar() {
    let mut app = App::new();
    app.is_running = true;
    // animation_tick 0: the three compact squares cycle dark purple → magenta
    // in Chat's bottom status bar (`row 38`, starting at `col 29`).
    let buf = render_app(&app, Rect::new(0, 0, 100, 40));
    let text = buf_text(&buf);
    assert!(text.contains("▪▪▪ thinking... · esc to abort"));
    assert!(!text.contains("... █████ esc interrupt"));

    let status_row = 38 * 100;
    let row: Vec<_> = buf.content()[status_row..status_row + 100].iter().collect();
    assert_eq!(row[28].symbol(), "│"); // Chat's outer frame
    assert_eq!(row[29].symbol(), "▪");
    assert_eq!(row[29].style().fg, Some(Color::Rgb(58, 20, 60)));
    assert_eq!(row[30].symbol(), "▪");
    assert_eq!(row[30].style().fg, Some(Color::Rgb(88, 28, 90)));
    assert_eq!(row[31].symbol(), "▪");
    assert_eq!(row[31].style().fg, Some(Color::Rgb(128, 38, 130)));
    assert_eq!(row[32].symbol(), " "); // space before "thinking..."
    assert_eq!(row[33].symbol(), "t");
    assert_eq!(row[47].symbol(), "e"); // "esc" in light cyan
    assert_eq!(row[47].style().fg, Some(Color::Rgb(200, 240, 255)));

    // The input accent aligns with the Chat inner edge; the outer frame stays.
    let outer_border = buf.cell((28, 33)).expect("Chat frame border cell");
    assert_eq!(outer_border.symbol(), "│");
    assert_eq!(outer_border.style().fg, Some(app.theme.border));
    let border_cell = buf.cell((29, 33)).expect("input card border cell");
    assert_eq!(border_cell.symbol(), "│");
    assert_eq!(border_cell.style().fg, Some(Color::Rgb(34, 211, 238)));
    assert!(border_cell.style().add_modifier.contains(Modifier::BOLD));
}

#[test]
fn render_running_animation_cycles_gradient_across_ticks() {
    let mut app = App::new();
    app.is_running = true;

    let buf0 = render_app(&app, Rect::new(0, 0, 100, 40));
    // Compact squares start at Chat column 29 on status row 38.
    let first_block = &buf0.content()[(38 * 100) + 29];
    assert_eq!(first_block.style().fg, Some(Color::Rgb(58, 20, 60)));

    app.animation_tick = 1;
    let buf1 = render_app(&app, Rect::new(0, 0, 100, 40));
    let first_block = &buf1.content()[(38 * 100) + 29];
    assert_eq!(first_block.style().fg, Some(Color::Rgb(88, 28, 90)));

    app.animation_tick = 4;
    let buf4 = render_app(&app, Rect::new(0, 0, 100, 40));
    let first_block = &buf4.content()[(38 * 100) + 29];
    assert_eq!(first_block.style().fg, Some(Color::Rgb(217, 70, 239)));
}

#[test]
fn render_shows_user_message_card() {
    let mut app = App::new();
    app.sidebar_visible = false;
    app.transcript
        .push(TranscriptItem::User("ping".to_string()));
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
    // The sidebar is hidden at this width, so the legacy transcript viewport
    // starts at col 1 on row 2 and the text starts at col 4 on row 3.
    let text_cell = &buf.content()[304];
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
    app.handle_server_message(
        WsServerMessage::Subscribed {
            session_id: Some(session),
        },
        &ws_sender(),
    );
    let message_id = MessageId::new();
    app.handle_server_message(
        WsServerMessage::Event(SystemEvent::ThinkingDelta {
            session_id: session,
            message_id,
            delta: "planning the edit".into(),
        }),
        &ws_sender(),
    );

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
    app.handle_server_message(
        WsServerMessage::Subscribed {
            session_id: Some(session),
        },
        &ws_sender(),
    );
    let message_id = MessageId::new();
    app.handle_server_message(
        WsServerMessage::Event(SystemEvent::TokenDelta {
            session_id: session,
            message_id,
            delta: "Done.".into(),
        }),
        &ws_sender(),
    );
    // Backdate the turn start so the footer shows 1.2s.
    app.pending_assistant
        .as_mut()
        .expect("pending assistant is tracked")
        .started_at = Instant::now() - Duration::from_secs_f64(1.2);
    app.handle_server_message(
        WsServerMessage::Event(SystemEvent::TurnCompleted {
            session_id: session,
            duration_ms: 1200,
        }),
        &ws_sender(),
    );

    let buf = render_app(&app, Rect::new(0, 0, 100, 40));
    let text = buf_text(&buf);
    assert!(text.contains("Done."));
    assert!(text.contains("Code · 1.2s"));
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
fn render_shows_provider_retry_warning_and_countdown_in_orange() {
    let mut app = App::new();
    let session_id = SessionId::new();
    app.handle_server_message(
        WsServerMessage::Subscribed {
            session_id: Some(session_id),
        },
        &ws_sender(),
    );
    app.handle_server_message(
        WsServerMessage::Event(SystemEvent::ProviderRetry {
            session_id,
            message_id: MessageId::new(),
            attempt: 2,
            max_retries: 5,
            error: "connection reset".into(),
            retry_in_seconds: 7,
        }),
        &ws_sender(),
    );
    app.provider_retry
        .as_mut()
        .expect("retry state is active")
        .started_at = Instant::now() - Duration::from_secs(2);
    app.tick();

    assert!(matches!(
        app.transcript.items().last(),
        Some(TranscriptItem::System(notice))
            if notice.starts_with("⚠ Connection failed (connection reset)")
                && notice.contains("retry 2/5 in 5s")
    ));

    let buf = render_app(&app, Rect::new(0, 0, 120, 40));
    let text = buf_text(&buf);
    assert!(text.contains("Connection failed (connection reset)"));
    assert!(text.contains("retry 2/5 in 5s"));
    let warning = buf
        .content()
        .iter()
        .find(|cell| cell.symbol() == "⚠")
        .expect("warning triangle is rendered");
    assert_eq!(warning.style().fg, Some(app.theme.warning));
    assert!(warning.style().add_modifier.contains(Modifier::BOLD));
}

#[test]
fn render_side_drawer_has_subtle_left_border_and_inner_padding() {
    let mut app = App::new();
    app.side_panel = SidePanelMode::Telemetry;
    app.cwd = "/Users/nc/work/mahcode".to_string();
    app.mcp_servers = vec![crate::telemetry::McpStatusRow::new(
        "wirellm-gateway",
        "Connected",
        true,
    )];
    let buf = render_app(&app, Rect::new(0, 0, 100, 40));
    let text = buf_text(&buf);
    assert!(text.contains("Interactive Session"));
    assert!(text.contains("Session:"));

    // Drawer: 30% of 100 columns below the header → x = 70, y = 2, 30
    // columns wide. With the header gap the body is 30 rows tall (rows 2..31).
    // Elevated drawer surface (rgb 16, 16, 18) provides seamless panel separation.
    let drawer_x = 70;
    for row in 2..32 {
        let cell = buf.cell((drawer_x, row)).expect("drawer cell");
        assert_eq!(cell.style().bg, Some(Color::Rgb(16, 16, 18)));
    }
    let top_row: String = buf.content()[200..300]
        .iter()
        .map(|cell| cell.symbol().to_string())
        .collect();
    assert!(!top_row.contains("┌"));
    assert!(!top_row.contains("Telemetry"));

    // 2-col left padding and 1-row top padding: telemetry text starts
    // at col 72, row 3.
    let first_text = buf.cell((72, 3)).expect("first telemetry line cell");
    assert_eq!(first_text.symbol(), "I");
    assert_eq!(buf.cell((70, 3)).unwrap().symbol(), " ");
    assert_eq!(buf.cell((71, 3)).unwrap().symbol(), " ");
}
