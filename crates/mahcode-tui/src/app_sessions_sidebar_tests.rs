//! Focused tests for project grouping, filtering, input, deletion, and status updates.

use super::*;
use crossterm::event::{KeyEvent, MouseButton, MouseEvent, MouseEventKind};
use mahcode_core::{MessageId, SessionStatus, SystemEvent};
use ratatui::layout::Rect;

fn session(title: &str, project: &str, status: &str) -> SessionSummary {
    SessionSummary {
        id: SessionId::new(),
        title: title.into(),
        project: project.into(),
        status: status.into(),
    }
}

fn key(code: KeyCode, modifiers: KeyModifiers) -> KeyEvent {
    KeyEvent::new(code, modifiers)
}

fn sender() -> crate::TuiWsSender {
    let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
    crate::TuiWsSender::test_new(tx)
}

fn project_headings(rows: &[SidebarRow]) -> Vec<&str> {
    rows.iter()
        .filter_map(|r| match r {
            SidebarRow::Project(l) => Some(l.as_str()),
            SidebarRow::Session(_) | SidebarRow::Blank => None,
        })
        .collect()
}

fn is_delete_modal(app: &App) -> bool {
    matches!(app.active_modal, Some(TuiModal::Question(ref state)) if state.title == DELETE_CONFIRM_TITLE)
}

#[test]
fn same_named_projects_are_grouped_by_full_path_and_disambiguated() {
    let left = session("left session", "/Users/nc/work/alpha", "idle");
    let left_again = session("second in alpha", "/Users/nc/work/alpha", "idle");
    let right = session("right session", "/Users/nc/work/beta", "idle");
    let all = [&left, &left_again, &right];
    let rows = grouped_rows(&all);
    assert_eq!(project_headings(&rows), vec!["alpha", "beta"]);

    let same_basename = session("other", "/tmp/alpha", "idle");
    let rows = grouped_rows(&[&left, &same_basename]);
    let headings = project_headings(&rows);
    assert!(headings[0].contains("work #1"));
    assert!(headings[1].contains("tmp #2"));
    assert_ne!(
        truncate_project_label(headings[0], 10),
        truncate_project_label(headings[1], 10)
    );
}

#[test]
fn duplicate_project_paths_count_once_and_labels_are_terminal_safe() {
    let first = session("first", "/tmp/one/alpha", "idle");
    let second = session("second", "/tmp/one/alpha", "idle");
    let rows = grouped_rows(&[&first, &second]);
    assert_eq!(project_headings(&rows), vec!["alpha"]);

    assert_eq!(project_label("/tmp/unsafe\u{1b}[31m"), "unsafe [31m");
    let unsafe_title = session("bad\u{1b}[2Jname", "/tmp/safe", "idle");
    assert_eq!(display_title(&unsafe_title), "bad [2Jname");
}

#[test]
fn sidebar_search_matches_titles_and_full_project_paths_case_insensitively() {
    let sessions = vec![
        session("Fix renderer", "/Users/nc/work/mahcode", "idle"),
        session("Write docs", "/tmp/other", "idle"),
    ];
    assert_eq!(filtered_sessions(&sessions, "RENDER").len(), 1);
    assert_eq!(filtered_sessions(&sessions, "/WORK/MAH").len(), 1);
    assert!(filtered_sessions(&sessions, "no match").is_empty());
}

#[test]
fn non_active_status_events_update_catalog_metadata() {
    let mut app = App::new();
    let active = session("active", "/p", "idle");
    let mut other = session("other", "/p", "idle");
    app.active_session_id = Some(active.id);
    app.available_sessions = vec![active, other.clone()];

    app.handle_server_message(
        crate::WsServerMessage::Event(SystemEvent::SessionStatusChanged {
            session_id: other.id,
            status: SessionStatus::Running,
        }),
        &sender(),
    );

    other.status = "running".into();
    assert_eq!(app.available_sessions[1], other);
}

#[test]
fn switching_sessions_discards_old_pending_assistant_before_new_deltas() {
    let mut app = App::new();
    let first = SessionId::new();
    let second = SessionId::new();
    let first_message = MessageId::new();
    let second_message = MessageId::new();
    let sender = sender();
    app.active_session_id = Some(first);

    let token_event = |session_id, message_id, delta: &str| {
        crate::WsServerMessage::Event(SystemEvent::TokenDelta {
            session_id,
            message_id,
            delta: delta.into(),
        })
    };

    app.handle_server_message(
        token_event(first, first_message, "partial response from A"),
        &sender,
    );
    app.compaction_settings = Some(crate::telemetry::CompactionSettingsInfo {
        model: Some("provider/a-model".into()),
        context_limit: Some(20_000),
        session_model_context_window: None,
        custom_prompt: false,
        settings_valid: true,
    });
    assert!(app.pending_assistant.is_some());
    assert!(!app.transcript.items().is_empty());

    prepare_session_switch(&mut app, second, "session B");
    assert!(app.pending_assistant.is_none());
    assert!(app.compaction_settings.is_none());
    assert!(app.transcript.items().is_empty());

    // A late event is filtered by the active-session guard, and B starts with
    // a fresh pending assistant instead of refreshing A's transcript row.
    app.handle_server_message(
        token_event(first, first_message, "late response from A"),
        &sender,
    );
    app.handle_server_message(
        token_event(second, second_message, "response from B"),
        &sender,
    );

    let pending = app
        .pending_assistant
        .as_ref()
        .expect("B response is pending");
    assert_eq!(pending.message_id, second_message);
    assert_eq!(pending.content, "response from B");
    assert_eq!(app.transcript.items().len(), 1);
    assert!(matches!(
        &app.transcript.items()[0],
        crate::TranscriptItem::Assistant { content, .. } if content == "response from B"
    ));
}

#[test]
fn switching_sessions_closes_subagent_inspector() {
    let mut app = App::new();
    let first = session("session A", "/workspace/alpha", "idle");
    let second = session("session B", "/workspace/beta", "idle");
    app.available_sessions = vec![first.clone(), second.clone()];
    app.active_session_id = Some(first.id);
    app.cwd = first.project.clone();
    app.git_branch = "alpha-branch".into();
    app.side_panel = crate::SidePanelMode::Subagent(0);

    prepare_session_switch(&mut app, second.id, "session B");

    assert_eq!(app.active_session_id, Some(second.id));
    assert_eq!(app.cwd, second.project);
    assert!(app.git_branch.is_empty());
    assert_eq!(app.side_panel, crate::SidePanelMode::None);
}

#[test]
fn switching_back_restores_live_parent_transcript_and_tool_cards() {
    let mut app = App::new();
    let first = SessionId::new();
    let second = SessionId::new();
    let message_id = MessageId::new();
    let child_id = SessionId::new();
    let sender = sender();
    app.active_session_id = Some(first);
    app.handle_server_message(
        crate::WsServerMessage::Event(SystemEvent::TokenDelta {
            session_id: first,
            message_id,
            delta: "parent is delegating".into(),
        }),
        &sender,
    );
    app.is_running = true;
    app.handle_server_message(
        crate::WsServerMessage::Event(SystemEvent::SubagentSpawned {
            parent_session_id: first,
            child_session_id: child_id,
            agent: "typescript-coder".into(),
            model_id: None,
            call_id: None,
        }),
        &sender,
    );
    app.restore_child_summary(
        child_id,
        "typescript-coder".into(),
        "running".into(),
        Some("persist localStorage".into()),
    );
    let revision_a = app.session_view_revision();

    prepare_session_switch(&mut app, second, "session B");
    assert!(app.pending_assistant.is_none());
    assert!(app.transcript.items().is_empty());
    assert!(!app.is_running);

    prepare_session_switch(&mut app, first, "session A");

    assert!(app.is_running);
    assert_eq!(
        app.pending_assistant.as_ref().unwrap().content,
        "parent is delegating"
    );
    assert_eq!(app.subagents[0].session_id, child_id);
    assert!(app.transcript.items().iter().any(|item| matches!(
        item,
        crate::TranscriptItem::Assistant { tools, .. }
            if tools.iter().any(|tool| tool.subagent_session_id == Some(child_id))
    )));
    assert_ne!(app.session_view_revision(), revision_a);
    assert!(app.is_current_session_view(first, app.session_view_revision()));
    assert!(!app.is_current_session_view(first, revision_a));
}

#[test]
fn stale_session_history_revision_is_rejected_after_switching_away_and_back() {
    let mut app = App::new();
    let first = SessionId::new();
    let second = SessionId::new();
    prepare_session_switch(&mut app, first, "session A");
    let old_revision = app.session_view_revision();
    prepare_session_switch(&mut app, second, "session B");
    prepare_session_switch(&mut app, first, "session A");

    assert!(app.is_current_session_view(first, app.session_view_revision()));
    assert!(!app.is_current_session_view(first, old_revision));
    assert!(!app.is_current_session_view(second, app.session_view_revision()));
}

#[test]
fn terminal_history_settles_a_restored_live_parent_view() {
    let mut app = App::new();
    let first = SessionId::new();
    let second = SessionId::new();
    let message_id = MessageId::new();
    let sender = sender();
    app.active_session_id = Some(first);
    app.is_running = true;
    app.handle_server_message(
        crate::WsServerMessage::Event(SystemEvent::TokenDelta {
            session_id: first,
            message_id,
            delta: "still streaming".into(),
        }),
        &sender,
    );
    app.awaiting_terminal_idle = true;
    app.abort_state = crate::AbortState::Armed;
    app.provider_retry = Some(crate::app::ProviderRetryStatus {
        attempt: 1,
        max_retries: 2,
        error: "temporary failure".into(),
        started_at: std::time::Instant::now(),
        retry_in_seconds: 1,
    });

    prepare_session_switch(&mut app, second, "session B");
    prepare_session_switch(&mut app, first, "session A");
    let revision = app.session_view_revision();
    app.transcript.clear();
    app.transcript.push(crate::TranscriptItem::Assistant {
        content: "Persisted final response".into(),
        thinking: None,
        tools: Vec::new(),
        duration: Some(std::time::Duration::from_secs(3)),
    });

    assert!(app.settle_session_view_from_history(first, revision));
    assert!(!app.is_running);
    assert!(app.pending_assistant.is_none());
    assert!(!app.awaiting_terminal_idle);
    assert_eq!(app.abort_state, crate::AbortState::Idle);
    assert!(app.provider_retry.is_none());
    assert!(matches!(
        app.transcript.items().first(),
        Some(crate::TranscriptItem::Assistant { content, .. })
            if content == "Persisted final response"
    ));
    assert!(!app.settle_session_view_from_history(second, revision));
}

#[test]
fn queued_messages_and_cards_survive_switching_away_and_back() {
    let mut app = App::new();
    let first = SessionId::new();
    let second = SessionId::new();
    let queued_id = 41;
    app.active_session_id = Some(first);
    app.queued_messages.push(crate::QueuedMessage {
        id: queued_id,
        content: "keep this for A".into(),
        session_id: first,
    });
    app.transcript.push(crate::TranscriptItem::QueuedUser {
        text: "keep this for A".into(),
        id: queued_id,
    });

    prepare_session_switch(&mut app, second, "session B");
    assert_eq!(app.queued_messages.len(), 1);
    assert!(app.transcript.items().is_empty());

    prepare_session_switch(&mut app, first, "session A");
    app.restore_queued_transcript(first);

    assert_eq!(app.queued_messages.len(), 1);
    assert!(matches!(
        app.transcript.items().first(),
        Some(crate::TranscriptItem::QueuedUser { id, text })
            if *id == queued_id && text == "keep this for A"
    ));
}

#[test]
fn ctrl_f_search_then_enter_selects_matching_session() {
    let mut app = App::new();
    let first = session("first", "/one", "idle");
    let target = session("Gamma task", "/two", "idle");
    app.available_sessions = vec![first, target.clone()];
    *app.sidebar_area.lock().unwrap() = Some(Rect::new(0, 0, 28, 20));
    let sender = sender();

    app.handle_key_event(key(KeyCode::Char('f'), KeyModifiers::CONTROL), &sender);
    for ch in ['g', 'A', 'M', 'M', 'A'] {
        app.handle_key_event(key(KeyCode::Char(ch), KeyModifiers::NONE), &sender);
    }
    app.handle_key_event(key(KeyCode::Enter, KeyModifiers::NONE), &sender);

    assert_eq!(app.active_session_id, Some(target.id));
    assert_eq!(app.pending_session_switch, Some(target.id));
    assert!(!app.sidebar_search_focused);
    assert!(app.sidebar_list_focused);
}

#[test]
fn clicking_a_sidebar_session_row_selects_it_and_consumes_sidebar_clicks() {
    let mut app = App::new();
    let first = session("first", "/p", "idle");
    let second = session("second", "/p", "idle");
    app.available_sessions = vec![first, second.clone()];
    *app.sidebar_area.lock().unwrap() = Some(Rect::new(0, 0, 28, 20));

    app.handle_mouse_event(MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: 3,
        row: 5,
        modifiers: KeyModifiers::NONE,
    });

    assert_eq!(app.active_session_id, Some(second.id));
    assert_eq!(app.pending_session_switch, Some(second.id));
    assert!(!app.sidebar_search_focused);
    assert!(app.sidebar_list_focused);
}

#[test]
fn composer_delete_keys_preserve_text_and_empty_plain_delete_triggers_delete() {
    let mut app = App::new();
    let target = session("to delete", "/p", "idle");
    app.available_sessions.push(target.clone());
    app.sidebar_selected_session = Some(target.id);
    *app.sidebar_area.lock().unwrap() = Some(Rect::new(0, 0, 28, 20));
    let sender = sender();

    app.sidebar_list_focused = true;
    app.handle_key_event(key(KeyCode::Char('x'), KeyModifiers::NONE), &sender);
    assert_eq!(app.pending_delete_confirmation, Some(target.id));
    assert!(is_delete_modal(&app));

    app.active_modal = None;
    app.pending_delete_confirmation = None;
    app.sidebar_list_focused = false;
    app.input.insert_str("x");
    app.handle_key_event(key(KeyCode::Backspace, KeyModifiers::NONE), &sender);
    assert!(app.active_modal.is_none());
    assert!(app.input.buffer.is_empty());

    app.handle_key_event(key(KeyCode::Delete, KeyModifiers::NONE), &sender);
    assert!(app.pending_delete_confirmation.is_none());
    assert!(app.active_modal.is_none());
}

#[test]
fn list_focus_command_backspace_opens_delete_confirmation() {
    let mut app = App::new();
    let target = session("selected session", "/p", "idle");
    app.available_sessions.push(target.clone());
    app.sidebar_selected_session = Some(target.id);
    app.sidebar_visible = true;
    app.sidebar_list_focused = true;
    *app.sidebar_area.lock().unwrap() = Some(Rect::new(0, 0, 28, 20));
    app.handle_key_event(key(KeyCode::Backspace, KeyModifiers::SUPER), &sender());

    assert!(is_delete_modal(&app));
    assert_eq!(app.pending_delete_confirmation, Some(target.id));
    assert_eq!(app.modal_selected, 0, "Yes remains the default choice");
    assert!(app.input.buffer.is_empty());
}

#[test]
fn empty_chat_delete_fallback_preserves_composer_text_and_search_backspace() {
    let target = session("selected session", "/p", "idle");
    let mut composer = App::new();
    composer.available_sessions.push(target.clone());
    composer.sidebar_selected_session = Some(target.id);
    composer.sidebar_visible = true;
    *composer.sidebar_area.lock().unwrap() = Some(Rect::new(0, 0, 28, 20));
    composer.input.insert_str("keep this");
    composer.handle_key_event(key(KeyCode::Backspace, KeyModifiers::NONE), &sender());
    assert!(composer.active_modal.is_none());
    assert_eq!(composer.input.buffer, "keep thi");

    let mut search = App::new();
    search.available_sessions.push(target);
    search.sidebar_visible = true;
    search.sidebar_search_focused = true;
    search.sidebar_filter = "query".into();
    *search.sidebar_area.lock().unwrap() = Some(Rect::new(0, 0, 28, 20));
    search.handle_key_event(key(KeyCode::Backspace, KeyModifiers::NONE), &sender());
    assert!(search.active_modal.is_none());
    assert_eq!(search.sidebar_filter, "quer");
}

#[test]
fn backspace_cancels_selected_queued_card_with_rendered_sidebar() {
    let mut app = App::new();
    let session_id = SessionId::new();
    let queued_id = 17;
    app.active_session_id = Some(session_id);
    app.available_sessions
        .push(session("active session", "/p", "running"));
    app.queued_messages.push(crate::QueuedMessage {
        id: queued_id,
        content: "cancel this queued message".into(),
        session_id,
    });
    app.transcript.push(crate::TranscriptItem::QueuedUser {
        text: "cancel this queued message".into(),
        id: queued_id,
    });
    app.transcript.selected = Some(0);
    app.sidebar_visible = true;
    app.sidebar_selected_session = Some(session_id);
    *app.sidebar_area.lock().unwrap() = Some(Rect::new(0, 0, 28, 20));

    app.handle_key_event(key(KeyCode::Backspace, KeyModifiers::NONE), &sender());

    assert!(app.queued_messages.is_empty());
    assert!(app.transcript.items().is_empty());
    assert!(app.active_modal.is_none());
    assert_eq!(app.status_hint.as_deref(), Some("Queued message removed"));
}

#[test]
fn focused_sidebar_cmd_backspace_deletes_selected_session_even_when_queued_card_is_selected() {
    let mut app = App::new();
    let active_session_id = SessionId::new();
    let target = session("selected session", "/p", "idle");
    let queued_id = 23;
    app.active_session_id = Some(active_session_id);
    app.available_sessions
        .push(session("active session", "/p", "running"));
    app.available_sessions.push(target.clone());
    app.sidebar_selected_session = Some(target.id);
    app.queued_messages.push(crate::QueuedMessage {
        id: queued_id,
        content: "keep this queued message".into(),
        session_id: active_session_id,
    });
    app.transcript.push(crate::TranscriptItem::QueuedUser {
        text: "keep this queued message".into(),
        id: queued_id,
    });
    // The transcript selection remains on the queued message, but the user's
    // explicit list focus means Cmd+Backspace should act on the highlighted row.
    app.transcript.selected = Some(0);
    app.sidebar_visible = true;
    app.sidebar_list_focused = true;
    *app.sidebar_area.lock().unwrap() = Some(Rect::new(0, 0, 28, 20));

    app.handle_key_event(key(KeyCode::Backspace, KeyModifiers::SUPER), &sender());

    assert!(is_delete_modal(&app));
    assert_eq!(app.pending_delete_confirmation, Some(target.id));
    assert_eq!(app.queued_messages.len(), 1);
    assert_eq!(app.transcript.items().len(), 1);
}

#[test]
fn command_backspace_with_composer_text_keeps_line_delete_behavior() {
    let mut app = App::new();
    let target = session("selected session", "/p", "idle");
    app.available_sessions.push(target);
    app.sidebar_visible = true;
    *app.sidebar_area.lock().unwrap() = Some(Rect::new(0, 0, 28, 20));
    app.input.insert_str("delete this composer line");
    app.handle_key_event(key(KeyCode::Backspace, KeyModifiers::SUPER), &sender());
    assert!(app.active_modal.is_none());
    assert!(app.pending_delete_confirmation.is_none());
    assert!(app.input.buffer.is_empty());
}

#[test]
fn empty_composer_shortcuts_do_not_trigger_delete() {
    let mut app = App::new();
    let target = session("active session", "/p", "idle");
    app.active_session_id = Some(target.id);
    app.available_sessions.push(target.clone());
    app.sidebar_visible = false;
    app.sidebar_list_focused = false;

    app.handle_key_event(key(KeyCode::Backspace, KeyModifiers::SUPER), &sender());
    assert_eq!(app.pending_delete_confirmation, None);
    assert!(app.active_modal.is_none());

    app.handle_key_event(key(KeyCode::Char('u'), KeyModifiers::CONTROL), &sender());
    assert_eq!(app.pending_delete_confirmation, None);
    assert!(app.active_modal.is_none());
}

#[test]
fn request_delete_falls_back_to_session_title_when_session_not_in_catalog() {
    let mut app = App::new();
    let target = SessionId::new();
    app.active_session_id = Some(target);
    app.session_title = "Active Work Session".into();
    app.sidebar_visible = false;

    super::request_delete(&mut app, target);

    assert_eq!(app.pending_delete_confirmation, Some(target));
    if let Some(TuiModal::Question(question)) = &app.active_modal {
        assert!(question.prompt.contains("Active Work Session"));
        assert_eq!(question.mode, crate::modals::QuestionMode::Confirmation);
    } else {
        panic!("expected Question modal");
    }
}

#[test]
fn plain_backspace_and_plain_delete_do_not_delete_from_empty_composer() {
    let mut app = App::new();
    let target = session("focused session", "/p", "idle");
    app.available_sessions.push(target.clone());
    app.sidebar_selected_session = Some(target.id);
    app.sidebar_visible = true;
    *app.sidebar_area.lock().unwrap() = Some(Rect::new(0, 0, 28, 20));

    app.sidebar_list_focused = false;
    app.handle_key_event(key(KeyCode::Backspace, KeyModifiers::NONE), &sender());
    assert_eq!(app.pending_delete_confirmation, None);
    assert!(app.active_modal.is_none());

    app.handle_key_event(key(KeyCode::Delete, KeyModifiers::NONE), &sender());
    assert_eq!(app.pending_delete_confirmation, None);
    assert!(app.active_modal.is_none());

    // In session list: Backspace and 'd' trigger delete
    app.sidebar_list_focused = true;
    app.handle_key_event(key(KeyCode::Backspace, KeyModifiers::NONE), &sender());
    assert_eq!(app.pending_delete_confirmation, Some(target.id));
    app.active_modal = None;
    app.pending_delete_confirmation = None;

    app.handle_key_event(key(KeyCode::Char('d'), KeyModifiers::NONE), &sender());
    assert_eq!(app.pending_delete_confirmation, Some(target.id));
}

#[test]
fn command_backspace_edits_focused_session_search_without_deleting_session() {
    let mut app = App::new();
    let target = session("selected session", "/p", "idle");
    app.available_sessions.push(target);
    app.sidebar_visible = true;
    app.sidebar_search_focused = true;
    app.sidebar_filter = "selected".into();
    *app.sidebar_area.lock().unwrap() = Some(Rect::new(0, 0, 28, 20));

    app.handle_key_event(key(KeyCode::Backspace, KeyModifiers::SUPER), &sender());

    assert_eq!(app.sidebar_filter, "selecte");
    assert!(app.active_modal.is_none());
    assert!(app.pending_delete_confirmation.is_none());
}

#[test]
fn focused_list_delete_survives_missing_cached_geometry_and_cmd_backspace() {
    let mut app = App::new();
    let target = session("focused session", "/p", "idle");
    app.available_sessions.push(target.clone());
    app.sidebar_selected_session = Some(target.id);
    app.sidebar_visible = true;
    app.sidebar_list_focused = true;
    *app.sidebar_area.lock().unwrap() = None;

    app.handle_key_event(key(KeyCode::Backspace, KeyModifiers::SUPER), &sender());

    assert!(is_delete_modal(&app));
    assert_eq!(app.pending_delete_confirmation, Some(target.id));
    assert!(app.input.buffer.is_empty());
}

#[test]
fn control_h_backspace_encoding_does_not_delete_with_empty_chat_focus() {
    let mut app = App::new();
    let target = session("focused session", "/p", "idle");
    app.active_session_id = Some(target.id);
    app.available_sessions.push(target.clone());
    app.sidebar_visible = true;
    *app.sidebar_area.lock().unwrap() = Some(Rect::new(0, 0, 28, 20));
    app.handle_key_event(key(KeyCode::Char('h'), KeyModifiers::SUPER), &sender());
    assert_eq!(app.pending_delete_confirmation, None);
    assert!(app.active_modal.is_none());

    let mut composer = App::new();
    composer.input.insert_str("preserve this");
    composer.handle_key_event(key(KeyCode::Char('h'), KeyModifiers::CONTROL), &sender());
    assert!(composer.active_modal.is_none());
    assert_eq!(composer.input.buffer, "preserve this");
}

#[test]
fn sidebar_focus_outline_stays_muted_when_list_or_search_has_focus() {
    let theme = TuiTheme::dark();
    let area = Rect::new(0, 0, 28, 12);
    let state = |focused| SidebarRenderState {
        theme: &theme,
        sessions: &[],
        filter: "",
        selected: None,
        active: None,
        focused,
        tick: 0,
        scroll: 0,
    };

    for search_focused in [true, false] {
        let mut buffer = Buffer::empty(area);
        render(area, &mut buffer, state(search_focused));
        assert_eq!(buffer[(0, 0)].symbol(), "╭");
        assert_eq!(buffer[(0, 0)].style().fg, Some(theme.border));
    }
}

#[test]
fn full_sidebar_keeps_both_shortcut_hints_visible_at_twenty_rows() {
    let theme = TuiTheme::dark();
    let area = Rect::new(0, 0, 100, 20);
    let sessions: Vec<_> = (0..20)
        .map(|index| session(&format!("visible session {index}"), "/project", "idle"))
        .collect();
    let mut buffer = Buffer::empty(area);

    render(
        area,
        &mut buffer,
        SidebarRenderState {
            theme: &theme,
            sessions: &sessions,
            filter: "",
            selected: sessions.first().map(|session| session.id),
            active: None,
            focused: false,
            tick: 0,
            scroll: 0,
        },
    );

    let line = |y| (1..99).map(|x| buffer[(x, y)].symbol()).collect::<String>();
    assert!(line(17).contains("ctrl+f search · ctrl+b"));
    assert!(line(18).contains("cmd+bksp: delete selected"));
    assert!(!line(18).contains("visible session"));

    let mut app = App::new();
    app.available_sessions = sessions.clone();
    app.sidebar_visible = true;
    app.sidebar_selected_session = sessions.first().map(|session| session.id);
    *app.sidebar_area.lock().unwrap() = Some(area);
    assert!(handle_mouse(&mut app, 4, 17));
    assert_eq!(
        app.sidebar_selected_session,
        sessions.first().map(|session| session.id)
    );
}

#[test]
fn compact_sidebar_keeps_delete_hint_when_list_viewport_collapses() {
    let theme = TuiTheme::dark();
    let area = Rect::new(0, 0, 40, 5);
    let mut buffer = Buffer::empty(area);

    render(
        area,
        &mut buffer,
        SidebarRenderState {
            theme: &theme,
            sessions: &[],
            filter: "",
            selected: None,
            active: None,
            focused: false,
            tick: 0,
            scroll: 0,
        },
    );

    let line = |y| (1..39).map(|x| buffer[(x, y)].symbol()).collect::<String>();
    assert!(line(2).contains("ctrl+f search · ctrl+b"));
    assert!(line(3).contains("cmd+bksp: delete selected"));
}

#[test]
fn list_focused_delete_requires_confirmation_with_yes_selected_by_default() {
    let mut app = App::new();
    let target = session("to delete", "/p", "idle");
    app.available_sessions.push(target.clone());
    app.sidebar_selected_session = Some(target.id);
    app.sidebar_visible = true;
    app.sidebar_list_focused = true;
    *app.sidebar_area.lock().unwrap() = Some(Rect::new(0, 0, 28, 20));
    let sender = sender();

    app.handle_key_event(key(KeyCode::Delete, KeyModifiers::SUPER), &sender);
    assert!(is_delete_modal(&app));
    assert_eq!(app.modal_selected, 0);
    assert_eq!(app.pending_session_delete, None);

    app.handle_key_event(key(KeyCode::Enter, KeyModifiers::NONE), &sender);
    assert_eq!(app.pending_session_delete, Some(target.id));
    assert!(app.active_modal.is_none());
}

#[test]
fn cmd_backspace_deletes_the_active_focused_session_without_raw_selection() {
    let mut app = App::new();
    let target = session("active session", "/p", "idle");
    app.active_session_id = Some(target.id);
    app.available_sessions.push(target.clone());
    app.sidebar_visible = true;
    app.sidebar_list_focused = true;
    *app.sidebar_area.lock().unwrap() = Some(Rect::new(0, 0, 28, 20));

    app.handle_key_event(key(KeyCode::Backspace, KeyModifiers::SUPER), &sender());

    assert!(is_delete_modal(&app));
    assert_eq!(app.pending_delete_confirmation, Some(target.id));
    assert_eq!(app.modal_selected, 0);
    assert!(app.input.buffer.is_empty());
}

#[test]
fn ctrl_backspace_is_a_delete_alias_only_while_the_session_list_is_focused() {
    let mut app = App::new();
    let target = session("active session", "/p", "idle");
    app.active_session_id = Some(target.id);
    app.available_sessions.push(target.clone());
    app.sidebar_visible = true;
    app.sidebar_list_focused = true;
    *app.sidebar_area.lock().unwrap() = Some(Rect::new(0, 0, 28, 20));

    app.handle_key_event(key(KeyCode::Backspace, KeyModifiers::CONTROL), &sender());
    assert_eq!(app.pending_delete_confirmation, Some(target.id));

    app.active_modal = None;
    app.pending_delete_confirmation = None;
    app.sidebar_list_focused = false;
    app.input.insert_str("keep this composer text");
    app.handle_key_event(key(KeyCode::Backspace, KeyModifiers::CONTROL), &sender());
    assert!(app.active_modal.is_none());
    assert_eq!(app.input.buffer, "keep this composer tex");
}

#[test]
fn successful_delete_switches_to_most_recent_remaining_session_in_project() {
    let mut app = App::new();
    let deleted = session("active", "/p", "idle");
    let fallback = session("recent", "/p", "idle");
    let other = session("other project", "/q", "idle");
    app.active_session_id = Some(deleted.id);
    app.available_sessions = vec![deleted.clone(), fallback.clone(), other];

    app.complete_session_delete(deleted.id, Ok(()));

    assert_eq!(app.active_session_id, Some(fallback.id));
    assert_eq!(app.pending_session_switch, Some(fallback.id));
    assert!(
        !app.available_sessions
            .iter()
            .any(|item| item.id == deleted.id)
    );
}

#[test]
fn deleting_session_removes_only_its_queued_messages() {
    let mut app = App::new();
    let deleted = session("active", "/p", "idle");
    let fallback = session("remaining", "/p", "idle");
    app.active_session_id = Some(deleted.id);
    app.available_sessions = vec![deleted.clone(), fallback.clone()];
    app.queued_messages = vec![
        crate::QueuedMessage {
            id: 1,
            content: "remove with A".into(),
            session_id: deleted.id,
        },
        crate::QueuedMessage {
            id: 2,
            content: "keep with B".into(),
            session_id: fallback.id,
        },
    ];

    app.complete_session_delete(deleted.id, Ok(()));

    assert_eq!(app.queued_messages.len(), 1);
    assert_eq!(app.queued_messages[0].session_id, fallback.id);
    assert_eq!(app.queued_messages[0].content, "keep with B");
}

#[test]
fn sidebar_keyboard_selection_follows_project_sorted_display_order() {
    let mut app = App::new();
    let z_project = session("z folder", "/z", "idle");
    let a_project = session("a folder", "/a", "idle");
    app.available_sessions = vec![z_project.clone(), a_project.clone()];
    app.sidebar_selected_session = Some(z_project.id);
    app.sidebar_list_focused = true;
    *app.sidebar_area.lock().unwrap() = Some(Rect::new(0, 0, 28, 20));

    app.handle_key_event(key(KeyCode::Up, KeyModifiers::NONE), &sender());

    assert_eq!(app.sidebar_selected_session, Some(a_project.id));
}

#[test]
fn outside_click_and_hidden_sidebar_clear_focus_and_ctrl_b_toggles() {
    let mut app = App::new();
    let target = session("target", "/p", "idle");
    app.available_sessions.push(target.clone());
    *app.sidebar_area.lock().unwrap() = Some(Rect::new(0, 0, 28, 20));
    let sender = sender();
    app.handle_key_event(key(KeyCode::Char('f'), KeyModifiers::CONTROL), &sender);
    assert!(app.sidebar_search_focused);
    app.handle_mouse_event(MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: 40,
        row: 10,
        modifiers: KeyModifiers::NONE,
    });
    assert!(!app.sidebar_search_focused);

    app.sidebar_list_focused = true;
    app.handle_key_event(key(KeyCode::Char('b'), KeyModifiers::CONTROL), &sender);
    assert!(!app.sidebar_visible);
    assert!(!app.sidebar_list_focused);
    app.handle_key_event(key(KeyCode::Char('b'), KeyModifiers::NONE), &sender);
    assert_eq!(app.input.buffer, "b");
    app.handle_key_event(key(KeyCode::Char('b'), KeyModifiers::CONTROL), &sender);
    assert!(app.sidebar_visible);
    assert!(app.sidebar_list_focused);

    *app.sidebar_area.lock().unwrap() = None;
    app.sidebar_search_focused = true;
    app.handle_terminal_resize(80);
    assert!(!app.sidebar_search_focused);
    app.sidebar_search_focused = true;
    app.handle_key_event(key(KeyCode::Char('x'), KeyModifiers::NONE), &sender);
    assert!(!app.sidebar_search_focused);
    assert_eq!(app.sidebar_filter, "");
    assert_eq!(app.input.buffer, "bx");
}

#[test]
fn deleting_last_project_session_clears_active_transcript_and_model() {
    let mut app = App::new();
    let deleted = session("only one", "/p", "idle");
    app.active_session_id = Some(deleted.id);
    app.session_history_loading = true;
    app.active_model = Some("provider/model".into());
    app.compaction_settings = Some(crate::telemetry::CompactionSettingsInfo {
        settings_valid: true,
        ..Default::default()
    });
    app.side_panel = crate::SidePanelMode::Subagent(0);
    app.transcript
        .push(crate::TranscriptItem::User("old history".into()));
    app.available_sessions.push(deleted.clone());

    app.complete_session_delete(deleted.id, Ok(()));

    assert_eq!(app.active_session_id, None);
    assert!(app.pending_session_create);
    assert_eq!(app.pending_session_switch, None);
    assert!(app.transcript.items().is_empty());
    assert_eq!(app.active_model, None);
    assert!(app.compaction_settings.is_none());
    assert_eq!(app.side_panel, crate::SidePanelMode::None);
    assert!(!app.session_history_loading);
}

#[test]
fn failed_delete_keeps_session_and_shows_error() {
    let mut app = App::new();
    let target = session("still here", "/p", "idle");
    app.active_session_id = Some(target.id);
    app.available_sessions.push(target.clone());

    app.complete_session_delete(target.id, Err("server returned 409 Conflict".into()));

    assert_eq!(app.available_sessions, vec![target]);
    assert!(app.status_hint.as_deref().unwrap().contains("409"));
}

#[test]
fn running_session_delete_is_disabled_in_sidebar() {
    let mut app = App::new();
    let target = session("busy", "/p", "running");
    app.available_sessions.push(target.clone());
    app.sidebar_selected_session = Some(target.id);
    app.sidebar_list_focused = true;
    *app.sidebar_area.lock().unwrap() = Some(Rect::new(0, 0, 28, 20));

    app.handle_key_event(key(KeyCode::Delete, KeyModifiers::SUPER), &sender());

    assert!(app.active_modal.is_none());
    assert!(app.status_hint.as_deref().unwrap().contains("running"));
}

#[test]
fn restored_selection_is_visible_in_short_sidebar_and_manual_scroll_is_respected() {
    let mut app = App::new();
    app.available_sessions = (0..20)
        .map(|i| session(&format!("Session {i:02}"), "/project", "idle"))
        .collect();
    let target = app.available_sessions[15].id;
    app.active_session_id = Some(target);
    app.sidebar_selected_session = Some(target);
    app.reveal_sidebar_selection(); // Before the first frame has established a height.
    let area = Rect::new(0, 0, 40, 10);
    let mut buffer = Buffer::empty(area);
    let draw = |app: &App, buffer: &mut Buffer| {
        render(
            area,
            buffer,
            SidebarRenderState {
                theme: &app.theme,
                sessions: &app.available_sessions,
                filter: &app.sidebar_filter,
                selected: app.sidebar_selected_session,
                active: app.active_session_id,
                focused: false,
                tick: 0,
                scroll: app.sidebar_scroll,
            },
        )
    };
    let text = |b: &Buffer| b.content().iter().map(|c| c.symbol()).collect::<String>();
    draw(&app, &mut buffer);
    assert!(
        text(&buffer).contains("Session 15"),
        "restored session should be visible"
    );

    app.sidebar_scroll = 0; // User deliberately browses to the beginning.
    let mut buffer = Buffer::empty(area);
    draw(&app, &mut buffer);
    assert!(
        text(&buffer).contains("Session 00"),
        "manual scrolling should remain in place"
    );
}
