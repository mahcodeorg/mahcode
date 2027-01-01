use super::*;
use mahcode_app::model::outbox::{Outgoing, SendState};
use mahcode_app::model::sidebar::selection::ClickModifiers;
use mahcode_app::model::wire::{Command, PermissionDecision};
use mahcode_app::ui::sidebar::Tab;
use mahcode_app::ui::{PendingPermission, PendingQuestion};

fn outgoing(state: SendState) -> Outgoing {
    Outgoing {
        id: "message".into(),
        session_id: "seed".into(),
        text: "Keep these notes".into(),
        created_at: "2026-01-01T00:00:00Z".into(),
        steer: false,
        state,
    }
}

fn connect(state: &mut State) -> Receiver<Command> {
    let (send, receive) = mpsc::channel();
    state.online = true;
    state.link = Some(Box::new(move |command| send.send(command).unwrap()));
    receive
}

fn input_sent(commands: &Receiver<Command>) -> bool {
    commands
        .try_iter()
        .any(|command| matches!(command, Command::SendMessage { .. } | Command::Steer { .. }))
}

#[test]
fn eligibility_names_unsent_work_running_bots_and_other_projects() {
    let (mut state, _) = setup();
    state.outbox.items.push(outgoing(SendState::Queued));
    assert!(state.combine_eligibility().unwrap_err().contains("unsent"));
    state.outbox.items.clear();
    state.overview.store.session_mut("seed").unwrap().status = "running".into();
    assert!(state.combine_eligibility().unwrap_err().contains("running"));
    state.overview.store.session_mut("seed").unwrap().status = "idle".into();
    state.bots.push(mahcode_app::model::types::Bot {
        session_id: "seed".into(),
        ..Default::default()
    });
    assert!(
        state
            .combine_eligibility()
            .unwrap_err()
            .contains("Bot backing")
    );
    state.bots.clear();
    state.overview.store.session_mut("soil").unwrap().project_id = "elsewhere".into();
    assert!(
        state
            .combine_eligibility()
            .unwrap_err()
            .contains("same project")
    );
}

#[test]
fn resend_and_queued_sends_remain_unsent_in_a_background_locked_chat() {
    for send_state in [
        SendState::Failed("Earlier failure".into()),
        SendState::Queued,
        SendState::Sending,
    ] {
        let (mut state, _) = setup();
        let commands = connect(&mut state);
        state.open_listed("soil");
        state.outbox.items.push(outgoing(send_state.clone()));
        updated(&mut state, job("summarizing", 0));
        match send_state {
            SendState::Queued => state.apply(Reply::Bots(Ok(Vec::new()))),
            SendState::Failed(_) => state.resend("message"),
            _ => {}
        }
        assert!(!input_sent(&commands));
        let message = state.outbox.get("message").unwrap();
        assert_eq!(message.text, "Keep these notes");
        assert!(matches!(message.state, SendState::Failed(_)));
    }
}

#[test]
fn pending_upload_keeps_files_and_text_when_combine_locks_the_chat() {
    use mahcode_app::model::{composer_attachments::StoredUpload, uploads::UploadEvent};
    let (mut state, _) = setup();
    let commands = connect(&mut state);
    let (uploads, _pending_uploads) = mpsc::channel();
    state.connect_uploads(uploads);
    state.attach_handles(&[rune::FileHandle::from_bytes(
        "notes.txt",
        b"seed notes".to_vec(),
    )]);
    let id = state.attachments_of("seed")[0].id.clone();
    state.draft = rune::TextEdit::new("Keep these notes");
    state.send();
    assert!(state.has_pending_send("seed"));
    assert!(state.combine_eligibility().unwrap_err().contains("unsent"));
    state.open_listed("soil");
    updated(&mut state, job("summarizing", 0));
    state.apply_upload(UploadEvent::Done {
        session_id: "seed".into(),
        attachment_id: id,
        stored: StoredUpload {
            session_id: "seed".into(),
            name: "notes.txt".into(),
            lines: vec!["[file: notes.txt]".into()],
        },
    });
    assert!(!state.has_pending_send("seed"));
    assert!(!input_sent(&commands));
    assert_eq!(state.attachments_of("seed").len(), 1);
    state.open_listed("seed");
    assert_eq!(state.draft.text, "Keep these notes");
    state.send();
    state.attach_handles(&[rune::FileHandle::from_bytes("extra.txt", b"extra".to_vec())]);
    assert!(!input_sent(&commands));
    assert_eq!(state.attachments_of("seed").len(), 1);
}

#[test]
fn default_delete_and_archive_finish_without_stealing_navigation() {
    for delete in [false, true] {
        for leave in [false, true] {
            let (mut state, requests) = setup();
            updated(&mut state, job("cleaning_up", 2));
            if delete {
                event(&mut state, "session_deleted", json!({"session_id":"seed"}));
                event(&mut state, "session_deleted", json!({"session_id":"soil"}));
            } else {
                for id in ["seed", "soil"] {
                    event(
                        &mut state,
                        "session_metadata_changed",
                        json!({"session_id":id, "archived_at":"2026-01-01T00:00:00Z"}),
                    );
                }
            }
            if leave {
                state.open_memories_page();
            }
            let mut done = job("done", 2);
            done["target_session_id"] = json!("result");
            updated(&mut state, done);
            if leave {
                assert!(!requests.try_iter().any(|r| matches!(
                    r,
                    Request::Combine {
                        query: Query::Target(_),
                        ..
                    }
                )));
                assert_eq!(state.active_page, ActivePage::Memories);
            } else {
                let target = request(&requests, |q| matches!(q, Query::Target(_)));
                let (reply, _) = response(
                    target,
                    "GET /api/sessions/result",
                    "200 OK",
                    json!({"id":"result","project_id":"garden"}),
                );
                state.apply(reply);
                assert_eq!(state.chat_id().as_deref(), Some("result"));
            }
        }
    }
}

#[test]
fn prompts_wait_for_unlock_and_make_a_source_ineligible() {
    let (mut state, _) = setup();
    let commands = connect(&mut state);
    let chat = state.chats.get_mut("seed").unwrap();
    chat.question = Some(PendingQuestion {
        message_id: "question-msg".into(),
        call_id: "question".into(),
        question: "Plant basil?".into(),
        options: vec![mahcode_app::model::wire::QuestionOption {
            label: "Yes".into(),
            description: String::new(),
            recommended: true,
        }],
        multi: false,
        offline_error: false,
    });
    chat.permissions.push(PendingPermission {
        request_id: "permission".into(),
        session_id: "seed".into(),
        prompt_session_id: "seed".into(),
        message_id: "permission-msg".into(),
        call_id: "permit".into(),
        tool_name: "read".into(),
        canonical_target: "seed notes".into(),
        suggested_directory: String::new(),
        capability: mahcode_app::model::wire::PermissionCapability::Read,
        detail: None,
        offline_error: false,
    });
    assert!(state.combine_eligibility().unwrap_err().contains("Answer"));
    updated(&mut state, job("summarizing", 0));
    state.answer_question("seed", "question");
    state.answer_permission("seed", "permission", PermissionDecision::Deny);
    assert!(state.chats["seed"].question.is_some());
    assert_eq!(state.chats["seed"].permissions.len(), 1);
    removed(&mut state);
    state.answer_question("seed", "question");
    // A card that has just moved ignores presses for half a second.
    std::thread::sleep(std::time::Duration::from_millis(600));
    state.answer_permission("seed", "permission", PermissionDecision::Deny);
    let commands: Vec<_> = commands.try_iter().collect();
    assert!(
        commands
            .iter()
            .any(|c| matches!(c, Command::AnswerQuestion { .. }))
    );
    assert!(
        commands
            .iter()
            .any(|c| matches!(c, Command::AnswerPermission { .. }))
    );
}

fn removed(state: &mut State) {
    event(
        state,
        "session_combine_removed",
        json!({"job_id":"garden-job","session_ids":["seed","soil"]}),
    );
}

#[test]
fn removed_and_done_before_start_reply_leave_no_lock() {
    for status in ["removed", "done"] {
        let (mut state, requests) = setup();
        state.open_combine_dialog();
        state.start_combine();
        let start = request(&requests, |q| matches!(q, Query::Start(_)));
        updated(&mut state, job("summarizing", 0));
        if status == "removed" {
            removed(&mut state);
        } else {
            updated(&mut state, job("done", 2));
        }
        updated(&mut state, job("synthesizing", 2));
        let (reply, _) = response(
            start,
            &format!("POST {ROUTE}"),
            "201 Created",
            job("summarizing", 0),
        );
        state.apply(reply);
        assert!(!state.session_locked("seed"));
    }
}

#[test]
fn live_retry_and_queue_and_an_old_daemon_list_are_safe() {
    let (mut state, requests) = setup();
    state.live(Incoming::Up);
    let list = request(&requests, |q| *q == Query::List);
    let (reply, _) = response(list, &format!("GET {ROUTE}"), "404 Not Found", json!({}));
    state.apply(reply);
    assert!(state.combine.job("seed").is_none());
    assert!(state.toast.is_none());
    updated(&mut state, job("summarizing", 0));
    event(
        &mut state,
        "session_combine_retry",
        json!({"job_id":"garden-job","attempt":1,"max_retries":3,"retry_in_seconds":9,"error":"Busy"}),
    );
    assert_eq!(
        state
            .combine
            .job("seed")
            .unwrap()
            .retry
            .as_ref()
            .unwrap()
            .retry_in_seconds,
        9
    );
    event(
        &mut state,
        "session_combine_queued",
        json!({"job_id":"garden-job","waiting":true}),
    );
    let job = state.combine.job("seed").unwrap();
    assert!(job.queued && job.retry.is_none());
}

#[test]
fn phone_back_leaves_selection_then_closes_drawer() {
    let (mut state, _) = setup();
    state.sidebar.session_selection.selected.clear();
    let mut rt = pictures::screen(state, (390.0, 844.0), true);
    rt.update(|s, tx| {
        s.open_drawer(tx);
        s.open_session_menu(
            "seed".into(),
            mahcode_app::ui::kit::MenuAnchor::Point([30.0, 160.0]),
            None,
        );
    });
    rt.frame(0.1);
    rt.click("sess-menu-item-select");
    for still_open in [true, false] {
        rt.key(rune::KeyEvent {
            key: rune::Key::Escape,
            mods: rune::Mods::default(),
        });
        rt.frame(0.1);
        assert_eq!(rt.state.drawer.is_open(), still_open);
        assert!(rt.state.sidebar.session_selection.selected.is_empty());
    }
}

#[test]
fn deleted_source_updates_the_dialog_and_displays_the_reason() {
    let (mut state, _) = setup();
    state.open_combine_dialog();
    event(&mut state, "session_deleted", json!({"session_id":"soil"}));
    let rt = pictures::screen(state, (390.0, 844.0), true);
    let elements = rt.elements();
    let words: Vec<_> = elements
        .iter()
        .filter_map(|element| element.text.as_deref())
        .collect();
    assert!(words.contains(&"Selected sessions (1)"));
    assert!(words.contains(&"Select at least 2 sessions to combine"));
}

#[test]
fn desktop_status_and_phone_ineligibility_are_readable() {
    let (mut state, _) = setup();
    updated(&mut state, job("failed", 1));
    let rt = pictures::screen(state, (1200.0, 800.0), true);
    assert!(
        rt.elements()
            .iter()
            .any(|e| e.text.as_deref() == Some("Failed"))
    );
    // The placeholder is not an element's text, only the accessibility tree has it.
    assert!(
        rt.accessibility_json()
            .to_string()
            .contains("Combining sessions… chat is locked until it finishes or is cancelled")
    );

    let (mut state, _) = setup();
    state.overview.store.session_mut("soil").unwrap().project_id = "elsewhere".into();
    let mut rt = pictures::screen(state, (390.0, 844.0), true);
    rt.update(|s, tx| s.open_drawer(tx));
    rt.frame(0.1);
    assert!(rt.elements().iter().any(|e| e.text.as_deref() == Some("Selected sessions must belong to the same project")));
}

#[test]
fn a_handoff_dialog_cannot_confirm_after_a_combine_lock() {
    let (mut state, requests) = setup();
    state.apply(Reply::Models(Ok(vec![mahcode_app::model::types::Model {
        id: "fixture/utility".into(),
        name: "Utility".into(),
        ..Default::default()
    }])));
    let (actions, receive) = mpsc::channel();
    state.connect_actions(actions);
    state.open_handoff();
    let ticket = requests
        .try_iter()
        .find_map(|r| match r {
            Request::HandoffModel { ticket, .. } => Some(ticket),
            _ => None,
        })
        .unwrap();
    state.apply(Reply::HandoffModel {
        ticket,
        result: Ok(Default::default()),
    });
    state.pick_handoff_model("fixture/utility".into());
    updated(&mut state, job("summarizing", 0));
    state.confirm_handoff();
    assert!(receive.try_recv().is_err());
    assert!(!state.has_open_dialog());
}

#[test]
fn combine_menu_precedes_archive() {
    let (mut state, _) = setup();
    state.open_session_menu(
        "seed".into(),
        mahcode_app::ui::kit::MenuAnchor::Point([30.0, 160.0]),
        None,
    );
    let rt = pictures::screen(state, (1200.0, 800.0), true);
    let (combine, _) = rt.presented("sess-menu-item-combine").unwrap();
    let (archive, _) = rt.presented("sess-menu-item-archive").unwrap();
    assert!(combine[1] < archive[1]);
}

#[test]
fn a_child_deletion_between_source_deletions_keeps_auto_open() {
    let (mut state, requests) = setup();
    updated(&mut state, job("cleaning_up", 2));
    // The daemon deletes a source's whole tree and announces every session of it.
    for id in ["seed", "soil-child", "soil"] {
        event(&mut state, "session_deleted", json!({"session_id":id}));
    }
    let mut done = job("done", 2);
    done["target_session_id"] = json!("result");
    updated(&mut state, done);
    request(&requests, |q| matches!(q, Query::Target(_)));
}

#[test]
fn a_sidebar_tab_change_ends_touch_selection() {
    let (mut state, _) = setup();
    state.sidebar.session_selection.selected.clear();
    let mut rt = pictures::screen(state, (390.0, 844.0), true);
    rt.update(|s, tx| {
        s.open_drawer(tx);
        s.open_session_menu(
            "seed".into(),
            mahcode_app::ui::kit::MenuAnchor::Point([30.0, 160.0]),
            None,
        );
    });
    rt.frame(0.1);
    rt.click("sess-menu-item-select");
    rt.frame(0.1);
    assert!(rt.state.sidebar.session_selection.selected.contains("seed"));
    rt.update(|s, _| {
        s.set_sidebar_tab(Tab::Bots);
        s.set_sidebar_tab(Tab::Projects);
        let order = ["seed".to_owned(), "soil".to_owned()];
        let ctrl = ClickModifiers {
            ctrl: true,
            ..Default::default()
        };
        s.click_session_row("seed", &order, ctrl);
        s.click_session_row("soil", &order, ClickModifiers::default());
        assert!(s.sidebar.session_selection.selected.is_empty());
        assert_eq!(s.chat_id().as_deref(), Some("soil"));
    });
}

#[test]
fn a_starting_dialog_does_not_call_its_own_lock_an_error() {
    let (mut state, _) = setup();
    state.open_combine_dialog();
    state.start_combine();
    updated(&mut state, job("summarizing", 0));
    let rt = pictures::screen(state, (390.0, 844.0), true);
    let elements = rt.elements();
    assert!(
        elements
            .iter()
            .any(|e| e.text.as_deref() == Some("Starting…"))
    );
    assert!(!elements.iter().any(|e| {
        e.text.as_deref() == Some("One or more selected sessions are currently locked")
    }));
}
