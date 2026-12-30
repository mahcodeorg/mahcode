//! "New project" and "New session": picking a project, registering a folder, and late replies.

#[path = "create_support/mod.rs"]
mod create_support;

use create_support::*;
use mahcode_app::model::app_prefs::HealthInfo;
use mahcode_app::model::sidebar::api::{Data, Want};
use mahcode_app::model::sidebar::types::Project;
use mahcode_app::ui::ActivePage;
use rune::Key;
use serde_json::json;

const CREATE: &str = "POST /api/projects";

fn made() -> serde_json::Value {
    json!({ "id": "p9", "name": "orchard", "path": "/srv/orchard", "created_at": "" })
}

fn open(server: &Server, size: (f32, f32), register: bool) -> Window {
    let mut w = Window::open(server, size);
    w.update(|s| s.open_new_project(register));
    w.serve();
    w
}

fn fill(w: &mut Window, key: &str, words: &str) {
    w.click(key);
    w.type_text(words);
}

fn listed(w: &Window, id: &str) -> usize {
    let projects = &w.rt.state.sidebar.store.projects;
    projects.iter().filter(|p| p.id == id).count()
}

fn draft_project(w: &Window) -> Option<String> {
    w.rt.state.new_session_target()?.project_id.clone()
}

fn path_of(w: &mut Window, text: &str) {
    fill(w, "new-project-path", text);
}

#[test]
fn a_quoted_folder_is_registered_under_its_name_and_a_draft_opens() {
    let server = Server::start();
    server.once(CREATE, 201, made());
    let mut w = open(&server, WIDE, true);
    path_of(&mut w, " \"/srv/orchard\" ");
    w.click("new-project-submit");
    w.serve();
    assert_eq!(server.writes(), [CREATE]);
    let post = server.all().into_iter().find(|r| r.line() == CREATE);
    assert_eq!(
        post.unwrap().json(),
        json!({ "path": "/srv/orchard", "name": "orchard" })
    );
    assert!(!w.shows("new-project-dialog"));
    assert_eq!(w.rt.state.active_page, ActivePage::NewSession);
    assert_eq!(draft_project(&w).as_deref(), Some("p9"));
    assert_eq!(listed(&w, "p9"), 1);
}

#[test]
fn picking_a_project_opens_a_draft_without_writing() {
    let server = Server::start();
    let mut w = Window::open(&server, WIDE);
    w.update(|s| {
        let project = |id: &str, name: &str| Project {
            id: id.to_owned(),
            name: name.to_owned(),
            ..Default::default()
        };
        let both = vec![project("p1", "greenhouse"), project("p2", "cellar")];
        s.apply_sidebar(&Want::Projects, Ok(Data::Projects(both)));
        s.open_new_project(false);
    });
    let top = |w: &Window, key: &str| w.rt.presented(key).unwrap().0[1];
    assert!(top(&w, "new-project-option-p2") < top(&w, "new-project-option-p1"));
    assert!(!w.shows("new-project-path"));
    w.click("new-project-option-p1");
    w.click("new-project-submit");
    assert_eq!(draft_project(&w).as_deref(), Some("p1"));
    assert!(server.writes().is_empty());
}

#[test]
fn the_folder_must_be_absolute_for_the_servers_system() {
    let server = Server::start();
    let mut w = open(&server, WIDE, true);
    w.update(|s| {
        s.health = Some(HealthInfo {
            os: "windows".to_owned(),
            ..Default::default()
        });
    });
    path_of(&mut w, "/srv/orchard");
    w.click("new-project-submit");
    assert!(w.shows("new-project-error"));
    assert!(server.writes().is_empty());
    w.update(|s| {
        let dialog = s.sidebar.project_dialog.as_mut().unwrap();
        dialog.path.text = "C:\\code\\orchard".to_owned();
    });
    w.click("new-project-submit");
    assert!(w.rt.state.sidebar.project_pending.is_some());
}

#[test]
fn a_refusal_keeps_what_was_typed_and_escape_closes() {
    let server = Server::start();
    server.refuse(CREATE, "no such directory");
    let mut w = open(&server, WIDE, true);
    path_of(&mut w, "/srv/orchard");
    fill(&mut w, "new-project-name", "Apples");
    w.press(Key::Enter);
    w.serve();
    assert!(w.shows("new-project-error"));
    let dialog = w.rt.state.sidebar.project_dialog.as_ref().unwrap();
    assert_eq!(dialog.path.text, "/srv/orchard");
    assert_eq!(dialog.name.text, "Apples");
    assert!(
        dialog
            .error
            .as_deref()
            .unwrap()
            .contains("no such directory")
    );
    w.press(Key::Escape);
    w.settle();
    assert!(!w.shows("new-project-dialog"));
}

#[test]
fn closed_while_running_it_adds_the_project_and_opens_nothing() {
    let server = Server::start();
    server.once(CREATE, 201, made());
    let mut w = open(&server, WIDE, true);
    path_of(&mut w, "/srv/orchard");
    w.press(Key::Enter);
    w.press(Key::Enter);
    assert!(
        w.shows("new-project-dialog"),
        "a second Return is not a close"
    );
    w.click("new-project-cancel");
    w.update(|s| s.open_new_project(true));
    path_of(&mut w, "/srv/orchard");
    w.press(Key::Enter);
    w.update(|s| s.close_new_project());
    w.serve();
    assert_eq!(server.writes(), [CREATE]);
    assert_eq!(listed(&w, "p9"), 1);
    assert_eq!(w.rt.state.active_page, ActivePage::Chat);
}

#[test]
fn a_project_listed_before_the_reply_stays_one_row() {
    let server = Server::start();
    server.once(CREATE, 201, made());
    let mut w = open(&server, WIDE, true);
    path_of(&mut w, "/srv/orchard");
    w.click("new-project-submit");
    w.update(|s| {
        let early: Project = serde_json::from_value(made()).unwrap();
        s.sidebar.store.projects.push(early);
    });
    w.serve();
    assert!(listed(&w, "p9") <= 1);
}

#[test]
fn a_reply_after_the_server_was_left_changes_nothing() {
    let server = Server::start();
    server.once(CREATE, 201, made());
    let mut w = open(&server, WIDE, true);
    path_of(&mut w, "/srv/orchard");
    w.click("new-project-submit");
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
    assert_eq!(listed(&w, "p9"), 0);
    assert_eq!(w.rt.state.active_page, ActivePage::Chat);
}

#[test]
fn on_a_phone_the_sheet_fits_and_works_by_keyboard() {
    let server = Server::start();
    let mut w = open(&server, PHONE, false);
    let (rect, _) = w.rt.presented("new-project-submit").expect("submit");
    assert!(rect[0] >= 0.0 && rect[0] + rect[2] <= PHONE.0);
    assert!(rect[1] + rect[3] <= PHONE.1);
    for _ in 0..8 {
        if w.rt.focused_key() == Some("new-project-submit".into()) {
            break;
        }
        w.press(Key::Tab);
    }
    w.press(Key::Enter);
    assert_eq!(draft_project(&w).as_deref(), Some("p1"));
}
