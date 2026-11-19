//! Session lifecycle and keyboard tests for the telemetry drawer.

use super::*;
use super::app_tests::{render_app, ws_sender};
use crossterm::event::{MouseEvent, MouseEventKind};
use ratatui::layout::Rect;
use super::app_modal::start_new_session;
use crate::modals::SessionSummary;
use mahcode_core::SessionId;

fn scroll_position(app: &App) -> usize {
    app.telemetry_drawer
        .lock()
        .expect("telemetry drawer lock not poisoned")
        .scroll
}

fn set_scroll_position(app: &App, scroll: usize) {
    app.telemetry_drawer
        .lock()
        .expect("telemetry drawer lock not poisoned")
        .scroll = scroll;
}

#[test]
fn session_switch_resets_telemetry_drawer_scroll() {
    let mut app = App::new();
    let old = SessionId::new();
    let next = SessionSummary {
        id: SessionId::new(),
        title: "next".into(),
        project: "/project".into(),
        status: "idle".into(),
    };
    app.active_session_id = Some(old);
    app.available_sessions.push(next.clone());
    set_scroll_position(&app, 17);

    app_sessions_sidebar::prepare_session_switch(&mut app, next.id, &next.title);

    assert_eq!(scroll_position(&app), 0);
}

#[test]
fn starting_new_session_resets_telemetry_drawer_scroll() {
    let mut app = App::new();
    set_scroll_position(&app, 17);

    start_new_session(&mut app);

    assert_eq!(scroll_position(&app), 0);
}

#[test]
fn deleting_last_session_resets_telemetry_drawer_scroll() {
    let mut app = App::new();
    let last = SessionSummary {
        id: SessionId::new(),
        title: "last".into(),
        project: "/project".into(),
        status: "idle".into(),
    };
    app.active_session_id = Some(last.id);
    app.available_sessions.push(last.clone());
    set_scroll_position(&app, 17);

    app.complete_session_delete(last.id, Ok(()));

    assert_eq!(scroll_position(&app), 0);
}

#[test]
fn page_down_scrolls_transcript_when_telemetry_drawer_is_not_rendered() {
    let mut app = App::new();
    app.side_panel = SidePanelMode::Telemetry;
    for index in 0..30 {
        app.transcript.push(TranscriptItem::Assistant {
            content: format!("transcript line {index}"),
            thinking: None,
            tools: Vec::new(),
            duration: None,
        });
    }
    let _ = app_tests::render_app(&app, ratatui::layout::Rect::new(0, 0, 80, 24));
    assert!(
        app.telemetry_drawer
            .lock()
            .expect("telemetry drawer lock not poisoned")
            .area
            .is_none()
    );
    app.transcript.scroll_offset = 0;
    app.transcript.set_auto_scroll(false);

    app.handle_key_event(
        crossterm::event::KeyEvent::new(
            crossterm::event::KeyCode::PageDown,
            crossterm::event::KeyModifiers::NONE,
        ),
        &app_tests::ws_sender(),
    );

    assert!(app.transcript.scroll_offset > 0);
}

#[test]
fn initial_telemetry_drawer_shows_builtin_compaction_settings_without_loading_state() {
    let mut app = App::new();
    app.side_panel = SidePanelMode::Telemetry;
    app.active_model = Some("provider/session-model".into());
    app.available_models = vec![crate::modals::ModelSummary {
        id: "provider/session-model".into(),
        provider: "provider".into(),
        name: "Session Model".into(),
        context_window_tokens: Some(128_000),
    }];

    let buffer = render_app(&app, Rect::new(0, 0, 180, 28));
    let text = telemetry_drawer_text(&app, &buffer);

    assert!(!text.contains("Loading project settings"), "{text}");
    assert!(text.contains("Model cap: 128,000 tokens"), "{text}");
    assert!(text.contains("Effective (80%): 102,400 tokens"), "{text}");
    assert!(text.contains("Model: active session model"), "{text}");
    assert!(text.contains("Instructions: built-in"), "{text}");
}

#[test]
fn compact_settings_show_in_narrow_drawer_and_scroll_reveals_mcp_and_path() {
    let mut app = App::new();
    app.side_panel = SidePanelMode::Telemetry;
    app.session_title = "Preference Testing".into();
    app.cwd = "/Users/nc/work/project".into();
    app.current_prompt_input_tokens = Some(26_495);
    app.session_token_usage.input_tokens = 516_116;
    app.watchdog_enabled = true;
    app.compaction_settings = Some(crate::telemetry::CompactionSettingsInfo {
        model: Some("provider/very-long-compaction-synthesis-model-identifier".into()),
        context_limit: Some(200_000),
        session_model_context_window: Some(128_000),
        custom_prompt: true,
        settings_valid: true,
    });
    app.mcp_servers = vec![
        crate::telemetry::McpStatusRow::new("node_repl", "Connected; discovered 4 tools", true),
        crate::telemetry::McpStatusRow::new("yab-browser", "Connected; discovered 79 tools", true),
    ];

    let short_buf = render_app(&app, Rect::new(0, 0, 120, 24));
    let short = telemetry_drawer_text(&app, &short_buf);
    assert!(short.contains("Preference Testing"), "{short}");
    assert!(short.contains("Limit: 200,000; cap 128,000"), "{short}");
    assert!(short.contains("Effective: 128,000"), "{short}");
    assert!(short.contains("Model:"), "{short}");
    assert!(short.contains("provider/very-long-co"), "{short}");
    assert!(short.contains("mpaction-synthesis-model-ide"), "{short}");
    assert!(short.contains("ntifier"), "{short}");
    assert!(short.contains("Instructions: custom"), "{short}");
    assert!(short.contains("Prompt:"), "{short}");
    assert!(short.contains("Session: 516,116"), "{short}");
    assert!(short.contains("PgUp/Dn: drawer"), "{short}");
    assert!(short.contains("▼ MCP"), "{short}");
    let initial_rows = visible_drawer_content_rows(&short);
    let (page_step, max_scroll) = {
        let drawer = app
            .telemetry_drawer
            .lock()
            .expect("telemetry drawer lock not poisoned");
        (
            usize::from(drawer.content_height.saturating_sub(1).max(1)),
            drawer.max_scroll,
        )
    };

    app.handle_key_event(
        crossterm::event::KeyEvent::new(
            crossterm::event::KeyCode::PageDown,
            crossterm::event::KeyModifiers::NONE,
        ),
        &ws_sender(),
    );
    assert_eq!(
        app.telemetry_drawer
            .lock()
            .expect("telemetry drawer lock not poisoned")
            .scroll,
        page_step.min(max_scroll)
    );
    let scrolled_buf = render_app(&app, Rect::new(0, 0, 120, 24));
    let scrolled = telemetry_drawer_text(&app, &scrolled_buf);
    let scrolled_rows = visible_drawer_content_rows(&scrolled);
    assert!(
        initial_rows
            .iter()
            .any(|row| scrolled_rows.contains(row)),
        "PageDown should overlap at least one content row\ninitial: {short}\nscrolled: {scrolled}"
    );
    assert!(scrolled.contains("node_repl"), "{scrolled}");
    assert!(scrolled.contains("yab-browser"), "{scrolled}");
    assert!(scrolled.contains("/work/project"), "{scrolled}");

    app.telemetry_drawer
        .lock()
        .expect("telemetry drawer lock not poisoned")
        .scroll = 0;
    let taller_buf = render_app(&app, Rect::new(0, 0, 120, 28));
    let taller = telemetry_drawer_text(&app, &taller_buf);
    assert!(taller.contains("yab-browser"), "{taller}");
    assert!(taller.contains("/work/project"), "{taller}");
}

#[test]
fn telemetry_drawer_wheel_scrolls_overflow_without_stealing_transcript_scroll() {
    let mut app = App::new();
    app.side_panel = SidePanelMode::Telemetry;
    app.cwd = "/work/drawer-tail".into();
    app.compaction_settings = Some(crate::telemetry::CompactionSettingsInfo {
        model: Some("provider/long-synthesis-model-name".into()),
        context_limit: Some(200_000),
        session_model_context_window: Some(128_000),
        custom_prompt: true,
        settings_valid: true,
    });
    app.mcp_servers = (0..24)
        .map(|index| {
            crate::telemetry::McpStatusRow::new(
                format!("overflow-mcp-{index}"),
                "Connected; discovered 79 tools",
                true,
            )
        })
        .collect();
    for index in 0..30 {
        app.transcript.push(TranscriptItem::Assistant {
            content: format!("transcript line {index}"),
            thinking: None,
            tools: Vec::new(),
            duration: None,
        });
    }

    let initial = render_app(&app, Rect::new(0, 0, 120, 20));
    let top = telemetry_drawer_text(&app, &initial);
    assert!(top.contains("PgUp/Dn: drawer"), "{top}");
    assert!(top.contains("Project compaction"), "{top}");
    assert!(!top.contains("drawer-tail"), "{top}");
    let area = app
        .telemetry_drawer
        .lock()
        .expect("telemetry drawer lock not poisoned")
        .area
        .expect("telemetry drawer rendered");
    let max_scroll = app
        .telemetry_drawer
        .lock()
        .expect("telemetry drawer lock not poisoned")
        .max_scroll;
    assert!(max_scroll > 0, "drawer content should overflow");
    let page_step = {
        let drawer = app
            .telemetry_drawer
            .lock()
            .expect("telemetry drawer lock not poisoned");
        usize::from(drawer.content_height.saturating_sub(1).max(1))
    };
    app.transcript.scroll_offset = 0;
    app.transcript.set_auto_scroll(false);

    app.handle_key_event(
        crossterm::event::KeyEvent::new(
            crossterm::event::KeyCode::PageDown,
            crossterm::event::KeyModifiers::NONE,
        ),
        &ws_sender(),
    );
    assert_eq!(
        app.telemetry_drawer
            .lock()
            .expect("telemetry drawer lock not poisoned")
            .scroll,
        page_step.min(max_scroll)
    );
    assert_eq!(app.transcript.scroll_offset, 0);

    app.handle_key_event(
        crossterm::event::KeyEvent::new(
            crossterm::event::KeyCode::Down,
            crossterm::event::KeyModifiers::NONE,
        ),
        &ws_sender(),
    );
    assert!(app.transcript.scroll_offset > 0);

    for _ in 0..=max_scroll.div_ceil(3) {
        app.handle_mouse_event(MouseEvent {
            kind: MouseEventKind::ScrollDown,
            column: area.x + 2,
            row: area.y + 2,
            modifiers: crossterm::event::KeyModifiers::NONE,
        });
    }
    let bottom_buf = render_app(&app, Rect::new(0, 0, 120, 20));
    let bottom = telemetry_drawer_text(&app, &bottom_buf);
    assert!(bottom.contains("overflow-mcp-23"), "{bottom}");
    assert!(bottom.contains("drawer-tail"), "{bottom}");
    assert_eq!(
        app.telemetry_drawer
            .lock()
            .expect("telemetry drawer lock not poisoned")
            .scroll,
        max_scroll
    );

    app.transcript.scroll_offset = 0;
    app.handle_mouse_event(MouseEvent {
        kind: MouseEventKind::ScrollDown,
        column: 40,
        row: 10,
        modifiers: crossterm::event::KeyModifiers::NONE,
    });
    assert!(app.transcript.scroll_offset > 0);
    assert_eq!(
        app.telemetry_drawer
            .lock()
            .expect("telemetry drawer lock not poisoned")
            .scroll,
        max_scroll
    );
}

fn telemetry_drawer_text(app: &App, buf: &ratatui::buffer::Buffer) -> String {
    let area = app
        .telemetry_drawer
        .lock()
        .expect("telemetry drawer lock not poisoned")
        .area
        .expect("telemetry drawer rendered");
    (area.y..area.y.saturating_add(area.height))
        .map(|y| {
            (area.x..area.x.saturating_add(area.width))
                .map(|x| buf[(x, y)].symbol().to_string())
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn visible_drawer_content_rows(text: &str) -> Vec<&str> {
    text.lines()
        .skip(2) // fixed session title and keyboard hint
        .filter(|line| !line.trim().is_empty())
        .collect()
}
