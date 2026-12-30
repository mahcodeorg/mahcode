//! Where a new session, workspace or project is started from: every button, by its own key.

#[path = "create_support/mod.rs"]
mod create_support;

use create_support::*;
use mahcode_app::model::sidebar::api::{Data, Want};
use mahcode_app::model::sidebar::types::WorkspaceKind;
use mahcode_app::model::types::Model;
use mahcode_app::ui::ActivePage;
use rune::Key;

fn target(w: &Window) -> (Option<String>, Option<String>) {
    let target = w.rt.state.new_session_target().expect("a draft");
    (target.project_id.clone(), target.workspace_id.clone())
}

fn some(text: &str) -> Option<String> {
    Some(text.to_owned())
}

#[test]
fn the_sidebar_header_and_the_project_card_ask_for_a_workspace() {
    let server = Server::start();
    let mut w = Window::open(&server, WIDE);
    for key in ["new-workspace", "add-workspace:p1"] {
        w.click(key);
        let dialog = w.rt.state.sidebar.workspace_dialog.as_ref().expect(key);
        assert_eq!(dialog.project_id, "p1");
        w.click("new-workspace-cancel");
        w.settle();
    }
}

#[test]
fn the_sessions_heading_starts_a_draft_in_its_project() {
    let server = Server::start();
    let mut w = Window::open(&server, WIDE);
    w.click("add-session:p1");
    assert_eq!(target(&w).0, some("p1"));
    assert!(server.writes().is_empty());
}

#[test]
fn a_worktree_without_sessions_opens_a_draft_in_it() {
    let server = Server::start();
    let mut w = Window::open(&server, WIDE);
    w.update(|s| {
        let list = vec![
            workspace("w1", "greenhouse", WorkspaceKind::Primary),
            workspace("w3", "compost", WorkspaceKind::Managed),
        ];
        s.apply_sidebar(
            &Want::Workspaces("p1".to_owned()),
            Ok(Data::Workspaces(list)),
        );
    });
    w.click("wt-w3");
    assert_eq!(target(&w), (some("p1"), some("w3")));
}

#[test]
fn the_footer_adds_a_project_and_closes_the_drawer_on_a_phone() {
    let server = Server::start();
    for size in [WIDE, PHONE] {
        let mut w = Window::open(&server, size);
        if size == PHONE {
            w.click("menu");
            w.settle();
        }
        w.click("footer-add-project");
        w.settle();
        assert!(w.shows("new-project-path"), "{size:?}");
        assert!(!w.shows("footer-add-project") || size == WIDE);
    }
}

#[test]
fn the_empty_pane_offers_a_session_and_a_first_bot() {
    let server = Server::start();
    for size in [WIDE, PHONE] {
        let mut w = Window::open(&server, size);
        w.click("empty-new-session");
        assert!(w.shows("new-project-dialog"), "{size:?}");
        w.click("new-project-cancel");
        w.settle();
        w.click("empty-first-bot");
        assert!(w.rt.state.sidebar.bot_dialog.is_some(), "{size:?}");
    }
    let mut w = Window::open(&server, WIDE);
    w.update(|s| s.bots = vec![Default::default()]);
    w.settle();
    assert!(w.shows("empty-new-session") && !w.shows("empty-first-bot"));
}

#[test]
fn the_tab_strip_starts_a_draft_beside_the_open_chat() {
    let server = Server::start();
    let mut w = Window::open(&server, WIDE);
    w.update(|s| {
        s.models.push(Model {
            id: "claude-cli/default".to_owned(),
            name: "Claude Code".to_owned(),
            ..Default::default()
        });
        s.open_listed("old");
    });
    w.click("tab-new");
    w.click("tab-new-opt-1");
    assert_eq!(target(&w), (some("p1"), some("w2")));
    assert_eq!(w.rt.state.draft_model(), some("claude-cli/default"));
    assert!(w.shows("draft-tab"));
    w.click("close-draft-tab");
    w.settle();
    assert_eq!(w.rt.state.active_page, ActivePage::Chat);
    assert!(!w.shows("draft-tab"));
    assert!(server.writes().is_empty());
}

#[test]
fn escape_closes_the_menu_of_the_tab_strip() {
    let server = Server::start();
    let mut w = Window::open(&server, WIDE);
    w.update(|s| s.open_listed("old"));
    w.click("tab-new");
    assert!(w.shows("tab-new-opt-0"));
    w.press(Key::Escape);
    w.settle();
    assert!(!w.rt.state.tab_ui.new_menu);
    assert_eq!(w.rt.state.active_page, ActivePage::Chat);
}

#[test]
fn a_server_without_projects_offers_to_add_one() {
    let server = Server::start();
    let mut w = Window::open(&server, WIDE);
    w.update(|s| s.apply_sidebar(&Want::Projects, Ok(Data::Projects(Vec::new()))));
    w.settle();
    w.click("projects-empty-new");
    let dialog =
        w.rt.state
            .sidebar
            .project_dialog
            .as_ref()
            .expect("a dialog");
    assert!(dialog.register && dialog.choice.is_none());
}
