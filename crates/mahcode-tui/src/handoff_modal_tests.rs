use super::*;
use crate::app::App;
use crate::modals::{ModalWidget, ModelSummary, TuiModal};
use crate::{TuiWsSender, WsCommand};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use mahcode_core::SessionId;
use ratatui::Terminal;
use ratatui::backend::TestBackend;

fn ws_sender() -> TuiWsSender {
    let (tx, _rx) = tokio::sync::mpsc::unbounded_channel::<WsCommand>();
    TuiWsSender::test_new(tx)
}

fn type_text(app: &mut App, text: &str, sender: &TuiWsSender) {
    for ch in text.chars() {
        app.handle_key_event(KeyEvent::new(KeyCode::Char(ch), KeyModifiers::NONE), sender);
    }
}

fn enter(app: &mut App, sender: &TuiWsSender) {
    app.handle_key_event(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE), sender);
}

fn esc(app: &mut App, sender: &TuiWsSender) {
    app.handle_key_event(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE), sender);
}

fn sample_models() -> Vec<ModelSummary> {
    vec![
        ModelSummary {
            id: "claude-code/sonnet".into(),
            provider: "claude-code".into(),
            name: "Sonnet".into(),
            context_window_tokens: Some(200_000),
        },
        ModelSummary {
            id: "antigravity/gemini".into(),
            provider: "antigravity".into(),
            name: "Gemini".into(),
            context_window_tokens: Some(1_000_000),
        },
        ModelSummary {
            id: "wirellm/main".into(),
            provider: "wirellm".into(),
            name: "Main".into(),
            context_window_tokens: Some(128_000),
        },
        ModelSummary {
            id: "opencode-go/glm-5.3-flash#high".into(),
            provider: "opencode-go".into(),
            name: "GLM 5.3 Flash".into(),
            context_window_tokens: Some(128_000),
        },
    ]
}

#[test]
fn native_handoff_models_filters_out_external_cli_engines() {
    let filtered = native_handoff_models(&sample_models());
    let ids: Vec<&str> = filtered.iter().map(|m| m.id.as_str()).collect();
    assert_eq!(ids, vec!["wirellm/main", "opencode-go/glm-5.3-flash#high"]);
}

#[test]
fn slash_handoff_opens_modal_and_confirm_queues_pending_handoff() {
    let mut app = App::new();
    let session_id = SessionId::new();
    app.active_session_id = Some(session_id);
    app.available_models = sample_models();
    app.active_model = Some("claude-code/sonnet".into());

    type_text(&mut app, "/handoff", &ws_sender());
    enter(&mut app, &ws_sender());

    let Some(TuiModal::Handoff(state)) = &app.active_modal else {
        panic!("expected Handoff modal to open");
    };
    assert!(state.confirm_focused);
    // Should never preselect external CLI model even if active_model is claude-code/sonnet.
    assert!(
        state
            .selected_model
            .as_deref()
            .is_some_and(|m| !is_external_cli_model_id(m))
    );

    // Move down to second native model and confirm.
    answer(&mut app, false, None);
    app.handle_key_event(KeyEvent::new(KeyCode::Down, KeyModifiers::NONE), &ws_sender());
    app.handle_key_event(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE), &ws_sender());

    let Some(TuiModal::Handoff(progress)) = &app.active_modal else {
        panic!("expected Handoff modal to remain open in progress state");
    };
    assert!(progress.in_progress);
    let (queued_sid, queued_model, override_current) =
        app.pending_handoff.expect("pending_handoff should be set");
    assert_eq!(queued_sid, session_id);
    assert!(!is_external_cli_model_id(&queued_model));
    assert!(!override_current);
}

#[test]
fn handoff_modal_space_toggles_override_current_checkbox() {
    let mut app = App::new();
    let session_id = SessionId::new();
    app.active_session_id = Some(session_id);
    app.available_models = sample_models();

    type_text(&mut app, "/handoff", &ws_sender());
    enter(&mut app, &ws_sender());

    app.handle_key_event(KeyEvent::new(KeyCode::Char(' '), KeyModifiers::NONE), &ws_sender());
    let Some(TuiModal::Handoff(state)) = &app.active_modal else {
        panic!("expected Handoff modal");
    };
    assert!(state.override_current);
    assert!(app.modal_filter.is_empty());

    answer(&mut app, false, None);
    app.handle_key_event(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE), &ws_sender());
    let (queued_sid, _, override_current) =
        app.pending_handoff.expect("pending_handoff should be set");
    assert_eq!(queued_sid, session_id);
    assert!(override_current);
}

#[test]
fn handoff_modal_tab_switches_to_cancel_and_esc_closes() {
    let mut app = App::new();
    app.active_session_id = Some(SessionId::new());
    app.available_models = sample_models();

    type_text(&mut app, "/handoff", &ws_sender());
    enter(&mut app, &ws_sender());

    app.handle_key_event(KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE), &ws_sender());
    if let Some(TuiModal::Handoff(state)) = &app.active_modal {
        assert!(!state.confirm_focused);
    } else {
        panic!("expected Handoff modal");
    }

    esc(&mut app, &ws_sender());
    assert!(app.active_modal.is_none());
    assert!(app.pending_handoff.is_none());
}

#[test]
fn handoff_modal_renders_confirm_and_cancel_buttons() {
    let models = sample_models();
    let state = HandoffModalState {
        selected_model: Some("wirellm/main".into()),
        confirm_focused: true,
        in_progress: false,
        stage: String::new(),
        streamed_text: String::new(),
        override_current: true,
        ..Default::default()
    };
    let modal = TuiModal::Handoff(state);
    let backend = TestBackend::new(90, 28);
    let mut terminal = Terminal::new(backend).unwrap();
    terminal
        .draw(|f| {
            let widget = ModalWidget {
                modal: &modal,
                filter: "",
                selected: 0,
                available_sessions: &[],
                available_models: &models,
                favorite_models: &[],
                cwd: "/tmp",
                show_current_project_only: true,
                theme: &crate::TuiTheme::dark(),
                tick: 0,
                chat_area: None,
            };
            f.render_widget(widget, f.area());
        })
        .unwrap();

    let buf = terminal.backend().buffer();
    let mut text = String::new();
    for y in 0..buf.area.height {
        for x in 0..buf.area.width {
            text.push_str(buf.cell((x, y)).unwrap().symbol());
        }
        text.push('\n');
    }
    assert!(text.contains("Handoff session"));
    assert!(text.contains("[x] Override current session instead of creating a new one"));
    assert!(text.contains("[ Confirm ]"));
    assert!(text.contains("[ Cancel ]"));
    assert!(!text.contains("claude-code/sonnet"));
}

#[test]
fn handoff_modal_renders_live_streaming_progress() {
    let models = sample_models();
    let state = HandoffModalState {
        selected_model: Some("wirellm/main".into()),
        confirm_focused: true,
        in_progress: true,
        stage: "Summarizing with wirellm/main...".into(),
        streamed_text: "### Objective\nKeep streaming".into(),
        override_current: false,
        ..Default::default()
    };
    let modal = TuiModal::Handoff(state);
    let backend = TestBackend::new(90, 28);
    let mut terminal = Terminal::new(backend).unwrap();
    terminal
        .draw(|f| {
            let widget = ModalWidget {
                modal: &modal,
                filter: "",
                selected: 0,
                available_sessions: &[],
                available_models: &models,
                favorite_models: &[],
                cwd: "/tmp",
                show_current_project_only: true,
                theme: &crate::TuiTheme::dark(),
                tick: 2,
                chat_area: None,
            };
            f.render_widget(widget, f.area());
        })
        .unwrap();

    let buf = terminal.backend().buffer();
    let mut text = String::new();
    for y in 0..buf.area.height {
        for x in 0..buf.area.width {
            text.push_str(buf.cell((x, y)).unwrap().symbol());
        }
        text.push('\n');
    }
    assert!(text.contains("Handoff in progress"));
    assert!(text.contains("Summarizing with wirellm/main..."));
    assert!(text.contains("Keep streaming"));
}

#[test]
fn codex_cli_models_are_not_handoff_targets() {
    assert!(is_external_cli_model_id("codex/gpt-6-luna#high"));
    assert!(is_external_cli_model_id("Codex-CLI/default"));
    assert!(!is_external_cli_model_id("chatgpt/gpt-6-luna"));
}

fn open_modal(app: &mut App) {
    app.available_models = sample_models();
    app.active_session_id = Some(SessionId::new());
    type_text(app, "/handoff", &ws_sender());
    enter(app, &ws_sender());
}

fn modal(app: &App) -> HandoffModalState {
    match &app.active_modal {
        Some(TuiModal::Handoff(state)) => state.clone(),
        other => panic!("no handoff dialog: {other:?}"),
    }
}

fn answer(app: &mut App, private: bool, model: Option<&str>) {
    let Some(TuiModal::Handoff(state)) = &mut app.active_modal else {
        panic!("no handoff dialog");
    };
    state.apply_section(private, model.map(String::from));
}

#[test]
fn handoff_waits_for_the_section_and_preselects_the_private_model() {
    let sender = ws_sender();
    let mut app = App::new();
    open_modal(&mut app);
    assert_eq!(app.pending_handoff_lookup, app.active_session_id);
    enter(&mut app, &sender);
    assert!(app.pending_handoff.is_none());

    answer(&mut app, true, Some("opencode-go/glm-5.3-flash#high"));
    enter(&mut app, &sender);
    let (_, model, _) = app.pending_handoff.take().expect("confirmed");
    assert_eq!(model, "opencode-go/glm-5.3-flash#high");
}

#[test]
fn a_late_section_answer_keeps_a_model_the_user_picked() {
    let sender = ws_sender();
    let mut app = App::new();
    open_modal(&mut app);
    app.handle_key_event(KeyEvent::new(KeyCode::Down, KeyModifiers::NONE), &sender);
    let picked = modal(&app).selected_model;
    answer(&mut app, true, Some("private/model"));
    assert_eq!(modal(&app).selected_model, picked);
}

#[test]
fn a_private_chat_without_a_private_model_preselects_nothing() {
    let sender = ws_sender();
    let mut app = App::new();
    open_modal(&mut app);
    answer(&mut app, true, None);
    enter(&mut app, &sender);
    assert!(app.pending_handoff.is_none());
}
