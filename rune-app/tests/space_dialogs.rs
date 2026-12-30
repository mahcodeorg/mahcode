//! Rename, note, delete and remove dialogs: the requests, refusals, lost connections, late
//! answers and what closes with the workspace or project.

#[path = "create_support/mod.rs"]
mod create_support;
#[path = "space_support/mod.rs"]
mod space_support;

use mahcode_app::model::servers::Server as Saved;
use mahcode_app::model::sidebar::api::{Data, Want};
use mahcode_app::model::socket::Incoming;
use mahcode_app::model::wire::{Event, ServerMessage};
use mahcode_app::ui::ActivePage;
use mahcode_app::ui::sidebar::space_dialogs::{DELETE_KEY, NOTE_KEY, REMOVE_KEY, RENAME_KEY};
use mahcode_app::ui::sidebar::space_menu::Target;
use rune::Key;
use serde_json::json;
use space_support::*;

fn choose(w: &mut Window, target: Target, entry: &str) {
    menu_of(w, target);
    w.click(&format!("space-menu-item-{entry}"));
}

fn on_sensors(w: &mut Window, entry: &str) {
    choose(w, Target::Workspace("w2".to_owned()), entry);
}

fn remove_dialog(w: &mut Window) {
    choose(w, Target::Project("p1".to_owned()), "remove");
}

fn confirm(w: &mut Window, key: &str) {
    w.click(&format!("{key}-confirm"));
}

fn session_workspace(w: &Window) -> Option<String> {
    let session = w.rt.state.overview.store.session("old")?;
    session.workspace_id.clone()
}

#[test]
fn rename_and_note_send_what_was_typed() {
    let server = Server::start();
    server.once(PATCH_W2, 200, saved(json!({ "display_name": "Probes" })));
    server.once(PATCH_W2, 200, saved(json!({ "note": "dry beds" })));
    let mut w = open(&server, WIDE);
    on_sensors(&mut w, "rename");
    assert_eq!(w.rt.presented_focus_key(), Some("space-text-input"));
    w.type_text("  Probes ");
    w.press(Key::Enter);
    assert!(closed(&mut w, RENAME_KEY));
    assert_eq!(w.rt.presented_focus_key(), Some("space-menu-w2"));
    w.serve();
    on_sensors(&mut w, "note");
    w.type_text("dry beds");
    w.click(&format!("{NOTE_KEY}-save"));
    w.serve();
    let sent: Vec<_> = server.all().iter().map(|r| r.json()).collect();
    assert_eq!(
        sent,
        [
            json!({ "display_name": "Probes" }),
            json!({ "note": "dry beds" })
        ]
    );
}

#[test]
fn an_unchanged_or_cancelled_text_sends_nothing() {
    let server = Server::start();
    let mut w = open(&server, WIDE);
    on_sensors(&mut w, "rename");
    w.click(&format!("{RENAME_KEY}-save"));
    on_sensors(&mut w, "note");
    w.type_text("never");
    w.press(Key::Escape);
    assert!(closed(&mut w, NOTE_KEY));
    assert!(server.writes().is_empty());
}

#[test]
fn delete_asks_first_and_two_presses_send_once() {
    let server = Server::start();
    let mut w = open(&server, WIDE);
    w.update(|s| s.open_draft_in_workspace("w2", None));
    on_sensors(&mut w, "delete");
    assert!(says(
        &w,
        DELETE_KEY,
        "Delete ‘sensors’? Its worktree is removed"
    ));
    assert!(server.writes().is_empty());
    confirm(&mut w, DELETE_KEY);
    confirm(&mut w, DELETE_KEY);
    w.serve();
    assert_eq!(server.writes(), [DELETE_W2]);
    assert!(closed(&mut w, DELETE_KEY));
    assert!(w.rt.state.workspace("w2").is_none());
    assert_eq!(w.rt.state.active_page, ActivePage::Chat);
    assert_eq!(session_workspace(&w).as_deref(), Some("w1"));
    // A list read before the delete does not bring it back.
    list(&mut w, vec![checkout(), sensors()]);
    assert!(w.rt.state.workspace("w2").is_none());
}

#[test]
fn the_open_chat_stays_and_moves_to_the_checkout() {
    let server = Server::start();
    let mut w = open(&server, WIDE);
    w.update(|s| s.open_listed("old"));
    on_sensors(&mut w, "delete");
    confirm(&mut w, DELETE_KEY);
    w.serve();
    assert_eq!(w.rt.state.managed_session_id(), Some("old"));
    assert_eq!(session_workspace(&w).as_deref(), Some("w1"));
}

#[test]
fn a_running_session_is_said_and_never_forced() {
    let server = Server::start();
    server.once(
        DELETE_W2,
        409,
        json!({ "error": "session_running", "code": "session_running",
            "message": "a session in this workspace is running" }),
    );
    let mut w = open(&server, WIDE);
    on_sensors(&mut w, "delete");
    confirm(&mut w, DELETE_KEY);
    w.serve();
    assert!(says(
        &w,
        DELETE_KEY,
        "a session in this workspace is running"
    ));
    assert!(!says(&w, DELETE_KEY, "Force delete"));
    assert!(w.rt.state.workspace("w2").is_some());
    confirm(&mut w, DELETE_KEY);
    w.serve();
    assert_eq!(server.writes(), [DELETE_W2, DELETE_W2]);
}

#[test]
fn uncommitted_work_needs_the_second_question_before_force() {
    let server = Server::start();
    server.once(
        DELETE_W2,
        409,
        json!({ "error": "workspace_dirty", "code": "workspace_dirty",
            "message": "contains modified or untracked files" }),
    );
    let mut w = open(&server, WIDE);
    on_sensors(&mut w, "delete");
    confirm(&mut w, DELETE_KEY);
    w.serve();
    assert_eq!(server.writes(), [DELETE_W2]);
    for part in [
        "This worktree has modified or untracked files.",
        "permanently discard those uncommitted changes",
        "contains modified or untracked files",
        "Force delete",
    ] {
        assert!(says(&w, DELETE_KEY, part), "{part}");
    }
    confirm(&mut w, DELETE_KEY);
    w.serve();
    assert_eq!(
        server.writes(),
        [DELETE_W2.to_owned(), format!("{DELETE_W2}?force=true")]
    );
    assert!(closed(&mut w, DELETE_KEY));
}

#[test]
fn a_lost_connection_leaves_the_outcome_open_and_sends_nothing_again() {
    let server = Server::start();
    server.once(DELETE_W2, 0, json!({}));
    let mut w = open(&server, WIDE);
    on_sensors(&mut w, "delete");
    confirm(&mut w, DELETE_KEY);
    w.serve();
    w.serve();
    assert!(says(
        &w,
        DELETE_KEY,
        "not known whether the workspace was deleted"
    ));
    assert!(!says(&w, DELETE_KEY, "Force delete"));
    assert_eq!(server.writes(), [DELETE_W2]);
}

#[test]
fn an_answer_after_a_server_switch_touches_nothing() {
    let server = Server::start();
    let mut w = open(&server, WIDE);
    on_sensors(&mut w, "delete");
    confirm(&mut w, DELETE_KEY);
    let request = w.rx.try_recv().expect("the delete");
    let reply = mahcode_app::loader::fetch(&w.source, request).expect("a reply");
    w.update(|s| {
        s.servers.servers.push(Saved {
            id: "other".into(),
            name: "Other".into(),
            base_url: "http://127.0.0.1:2".into(),
            has_token: false,
            remember_token: false,
            extra: Default::default(),
        });
        s.switch_server_anyway("other");
    });
    w.update(|s| s.apply(reply));
    assert!(closed(&mut w, DELETE_KEY));
    assert!(w.rt.state.toast.is_none());
    assert!(w.rt.state.sidebar.space_dialog.is_none());
}

#[test]
fn a_delete_elsewhere_closes_the_question_and_the_draft() {
    let server = Server::start();
    let mut w = open(&server, WIDE);
    w.update(|s| s.open_draft_in_workspace("w2", None));
    on_sensors(&mut w, "delete");
    w.update(|s| {
        s.live(Incoming::Messages(vec![ServerMessage::Event(
            Event::WorkspaceDeleted {
                workspace_id: "w2".into(),
                project_id: "p1".into(),
            },
        )]));
    });
    assert!(closed(&mut w, DELETE_KEY));
    assert!(w.rt.state.new_session_target().is_none());
    assert!(w.rt.state.workspace("w2").is_none());
}

#[test]
fn removing_a_project_says_what_goes_and_takes_the_draft_and_chats() {
    let server = Server::start();
    server.once(
        DELETE_P1,
        200,
        json!({ "id": "p1", "deleted_sessions": ["old"] }),
    );
    let mut w = open(&server, WIDE);
    w.update(|s| s.open_listed("old"));
    w.update(|s| s.open_draft_in_workspace("w2", None));
    remove_dialog(&mut w);
    assert!(says(
        &w,
        REMOVE_KEY,
        "Remove 'greenhouse' from mahcode? This permanently deletes its 1 session, including \
         subagent history. Files in /work/greenhouse are not touched."
    ));
    assert!(server.writes().is_empty());
    confirm(&mut w, REMOVE_KEY);
    confirm(&mut w, REMOVE_KEY);
    w.press(Key::Escape);
    assert!(w.shows(REMOVE_KEY), "it waits for the daemon");
    assert!(says(&w, REMOVE_KEY, "Removing sessions (0 / 1)…"));
    w.serve();
    assert_eq!(server.writes(), [DELETE_P1]);
    assert!(closed(&mut w, REMOVE_KEY));
    assert!(w.rt.state.sidebar.store.projects.is_empty());
    assert!(w.rt.state.overview.store.session("old").is_none());
    assert_eq!(w.rt.state.managed_session_id(), None);
    assert!(w.rt.state.new_session_target().is_none());
    assert_eq!(
        w.rt.state.toast.as_ref().unwrap().message,
        "Removed greenhouse"
    );
}

#[test]
fn a_busy_project_keeps_the_dialog_with_the_web_words() {
    let server = Server::start();
    server.once(DELETE_P1, 409, json!({ "error": "session_running" }));
    server.once(DELETE_P1, 0, json!({}));
    server.once(DELETE_P1, 404, json!({ "error": "not_found" }));
    let mut w = open(&server, WIDE);
    remove_dialog(&mut w);
    confirm(&mut w, REMOVE_KEY);
    w.serve();
    assert!(says(
        &w,
        REMOVE_KEY,
        "A session in greenhouse is still running. Stop it, then remove the project."
    ));
    confirm(&mut w, REMOVE_KEY);
    w.serve();
    assert!(says(
        &w,
        REMOVE_KEY,
        "not known whether the project was removed"
    ));
    // Already gone, removed by someone else.
    confirm(&mut w, REMOVE_KEY);
    w.serve();
    assert!(closed(&mut w, REMOVE_KEY));
    assert_eq!(server.writes().len(), 3);
}

#[test]
fn the_dialogs_fit_a_phone() {
    let server = Server::start();
    let mut w = open(&server, PHONE);
    w.rt.update(|s, tx| s.open_drawer(tx));
    w.settle();
    long_press(&mut w, "wt-w2");
    w.click("space-menu-item-delete");
    let (rect, _) = w.rt.presented(DELETE_KEY).expect("dialog");
    assert!(rect[0] >= 0.0 && rect[0] + rect[2] <= PHONE.0);
    w.click(&format!("{DELETE_KEY}-cancel"));
    assert!(server.writes().is_empty());
}

#[test]
fn a_reconnect_with_a_delete_pending_says_the_outcome_is_not_known() {
    let server = Server::start();
    let mut w = open(&server, WIDE);
    w.update(|s| {
        s.servers.servers.push(Saved {
            id: "here".into(),
            name: "Here".into(),
            base_url: "http://127.0.0.1:2".into(),
            has_token: false,
            remember_token: false,
            extra: Default::default(),
        });
        s.active_server_id = Some("here".into());
    });
    on_sensors(&mut w, "delete");
    confirm(&mut w, DELETE_KEY);
    let request = w.rx.try_recv().expect("the delete");
    w.update(|s| {
        s.reconnect();
    });
    let toast = w.rt.state.toast.as_ref().expect("a toast");
    assert!(
        toast
            .message
            .contains("not known whether the workspace was deleted")
    );
    let reply = mahcode_app::loader::fetch(&w.source, request).expect("a reply");
    w.update(|s| s.apply(reply));
    assert!(w.rt.state.sidebar.space_dialog.is_none());
    assert_eq!(server.writes(), [DELETE_W2]);
}

#[test]
fn a_project_removed_elsewhere_closes_its_question_and_draft() {
    let server = Server::start();
    let mut w = open(&server, WIDE);
    w.update(|s| s.open_draft_in_workspace("w2", None));
    remove_dialog(&mut w);
    w.update(|s| s.apply_sidebar(&Want::Projects, Ok(Data::Projects(Vec::new()))));
    assert!(closed(&mut w, REMOVE_KEY));
    assert!(w.rt.state.new_session_target().is_none());
    assert_eq!(w.rt.state.active_page, ActivePage::Chat);
}
