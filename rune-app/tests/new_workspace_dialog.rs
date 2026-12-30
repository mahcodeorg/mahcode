//! "New workspace": the request, a refusal, Escape, and a reply that comes late.

#[path = "create_support/mod.rs"]
mod create_support;

use create_support::*;
use mahcode_app::model::sidebar::types::WorkspaceKind;
use mahcode_app::ui::ActivePage;
use rune::Key;
use serde_json::json;

const CREATE: &str = "POST /api/projects/p1/workspaces";

fn made() -> serde_json::Value {
    json!({ "workspace": {
        "id": "w3", "project_id": "p1", "kind": "managed", "name": "calm-otter",
    }})
}

fn open(server: &Server, size: (f32, f32)) -> Window {
    let mut w = Window::open(server, size);
    w.update(|s| s.open_new_workspace(Some("p1")));
    w
}

fn fill(w: &mut Window, key: &str, words: &str) {
    w.click(key);
    w.type_text(words);
}

#[test]
fn only_filled_fields_are_sent_and_the_workspace_opens() {
    let server = Server::start();
    server.once(CREATE, 202, made());
    let mut w = open(&server, WIDE);
    fill(&mut w, "new-workspace-branch", "  mahcode/soil  ");
    fill(&mut w, "new-workspace-note", "dry beds");
    w.click("new-workspace-submit");
    w.serve();
    let all = server.all();
    assert_eq!(all[0].line(), CREATE);
    assert_eq!(
        all[0].json(),
        json!({ "branch": "mahcode/soil", "note": "dry beds" })
    );
    assert!(!w.shows("new-workspace-dialog"));
    assert_eq!(w.rt.state.active_page, ActivePage::NewSession);
    let target = w.rt.state.new_session_target().unwrap();
    assert_eq!(target.workspace_id.as_deref(), Some("w3"));
    let listed = w.rt.state.sidebar.store.workspaces_for("p1");
    assert_eq!(listed.iter().filter(|x| x.id == "w3").count(), 1);
}

#[test]
fn return_and_two_presses_make_one_request_and_it_cannot_be_closed() {
    let server = Server::start();
    server.once(CREATE, 202, made());
    let mut w = open(&server, WIDE);
    fill(&mut w, "new-workspace-name", "soil");
    w.press(Key::Enter);
    w.click("new-workspace-submit");
    w.press(Key::Enter);
    w.press(Key::Escape);
    w.click("new-workspace-dialog-close");
    w.update(|s| s.close_new_workspace());
    assert!(w.shows("new-workspace-dialog"), "it waits for the daemon");
    w.serve();
    assert_eq!(server.writes(), [CREATE]);
    assert_eq!(server.all()[0].json(), json!({ "name": "soil" }));
}

#[test]
fn a_refusal_keeps_what_was_typed_and_says_why() {
    let server = Server::start();
    server.once(CREATE, 400, json!({ "error": "not_git" }));
    let mut w = open(&server, WIDE);
    fill(&mut w, "new-workspace-name", "soil");
    w.click("new-workspace-submit");
    w.serve();
    assert!(w.shows("new-workspace-error"));
    let dialog = w.rt.state.sidebar.workspace_dialog.as_ref().unwrap();
    assert_eq!(dialog.name.text, "soil");
    assert_eq!(
        dialog.error.as_deref(),
        Some("This folder is not a Git repository.")
    );
    assert_eq!(w.rt.focused_key(), Some("new-workspace-submit".into()));
    w.press(Key::Escape);
    // The dialog fades out.
    w.settle();
    assert!(!w.shows("new-workspace-dialog"));
}

#[test]
fn a_workspace_listed_before_the_reply_stays_one_row() {
    let server = Server::start();
    server.once(CREATE, 202, made());
    let mut w = open(&server, WIDE);
    w.click("new-workspace-submit");
    w.update(|s| {
        let early = workspace("w3", "calm-otter", WorkspaceKind::Managed);
        let list = s
            .sidebar
            .store
            .workspaces
            .entry("p1".to_owned())
            .or_default();
        list.push(early);
    });
    let request = w.rx.try_recv().expect("the request");
    let reply = mahcode_app::loader::fetch(&w.source, request).expect("reply");
    w.update(|s| s.apply(reply));
    let listed = w.rt.state.sidebar.store.workspaces_for("p1");
    assert_eq!(listed.iter().filter(|x| x.id == "w3").count(), 1);
}

#[test]
fn a_reply_after_the_server_was_left_changes_nothing() {
    let server = Server::start();
    server.once(CREATE, 202, made());
    let mut w = open(&server, WIDE);
    w.click("new-workspace-submit");
    let request = w.rx.try_recv().expect("the request");
    let reply = mahcode_app::loader::fetch(&w.source, request).expect("reply");
    w.update(|s| {
        s.servers.servers.push(mahcode_app::model::servers::Server {
            id: "b".to_owned(),
            name: "other".to_owned(),
            base_url: "http://127.0.0.1:9".to_owned(),
            ..Default::default()
        });
        s.switch_server("b");
    });
    w.update(|s| s.apply(reply));
    assert_eq!(w.rt.state.active_page, ActivePage::Chat);
    assert!(w.rt.state.sidebar.store.workspaces_for("p1").is_empty());
}

#[test]
fn on_a_phone_the_form_fits_and_works_by_keyboard() {
    let server = Server::start();
    server.once(CREATE, 202, made());
    let mut w = open(&server, PHONE);
    let (rect, _) = w.rt.presented("new-workspace-submit").expect("submit");
    assert!(rect[0] >= 0.0 && rect[0] + rect[2] <= PHONE.0);
    assert!(rect[1] + rect[3] <= PHONE.1);
    fill(&mut w, "new-workspace-name", "soil");
    w.press(Key::Enter);
    w.serve();
    assert_eq!(server.writes(), [CREATE]);
}
