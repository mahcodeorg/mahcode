//! Every entry of the workspace and project menus, by real presses: what each asks the daemon,
//! when it is there, and that a refusal puts the old value back.

#[path = "create_support/mod.rs"]
mod create_support;
#[path = "space_support/mod.rs"]
mod space_support;

use mahcode_app::model::sidebar::types::{Workspace, WorkspaceKind};
use mahcode_app::ui::sidebar::space_menu::{MENU_KEY, Target};
use rune::Key;
use serde_json::json;
use space_support::*;

fn sensors_menu(w: &mut Window) {
    menu_of(w, Target::Workspace("w2".to_owned()));
}

fn pick(w: &mut Window, entry: &str) {
    w.click(&format!("space-menu-item-{entry}"));
}

fn target(w: &Window) -> (Option<String>, Option<String>) {
    let t = w.rt.state.new_session_target().expect("a draft");
    (t.project_id.clone(), t.workspace_id.clone())
}

#[test]
fn a_worktree_lists_the_web_entries_in_order() {
    let server = Server::start();
    let mut w = open(&server, WIDE);
    sensors_menu(&mut w);
    assert_eq!(
        words(&w, MENU_KEY),
        [
            "Open",
            "New session here",
            "Rename",
            "Edit note…",
            "Pin",
            "Move up",
            "Move down",
            "Copy path",
            "Copy branch",
            "Archive",
            "Delete…",
        ]
    );
}

#[test]
fn conditions_hide_delete_branch_and_the_moves() {
    let server = Server::start();
    let mut w = open(&server, WIDE);
    // The checkout: no delete, and no branch outside Git.
    menu_of(&mut w, Target::Workspace("w1".to_owned()));
    let shown = words(&w, MENU_KEY);
    assert!(!shown.iter().any(|x| x == "Delete…" || x == "Copy branch"));
    w.press(Key::Escape);
    // Someone else's worktree, pinned and archived.
    let other = Workspace {
        pinned_at: Some("2026-12-30T10:00:00Z".to_owned()),
        archived_at: Some("2026-12-30T11:00:00Z".to_owned()),
        ..workspace("w3", "borrowed", WorkspaceKind::External)
    };
    w.update(|s| {
        let prefs = &mut s.sidebar.store.ui_state.prefs.sidebar;
        prefs.show_external_worktrees = true;
        prefs.show_archived = true;
        prefs.sort = "name".to_owned();
    });
    list(&mut w, vec![checkout(), sensors(), other]);
    menu_of(&mut w, Target::Workspace("w3".to_owned()));
    let shown = words(&w, MENU_KEY);
    for absent in ["Delete…", "Copy branch", "Move up", "Move down"] {
        assert!(!shown.iter().any(|x| x == absent), "{absent} in {shown:?}");
    }
    assert!(shown.iter().any(|x| x == "Unpin"));
    assert!(shown.iter().any(|x| x == "Unarchive"));
}

#[test]
fn right_click_opens_the_same_menu_and_escape_gives_the_focus_back() {
    let server = Server::start();
    let mut w = open(&server, WIDE);
    right_click(&mut w, "wt-w2");
    assert!(w.shows(MENU_KEY));
    w.press(Key::Escape);
    assert!(closed(&mut w, MENU_KEY));
    assert_eq!(w.rt.presented_focus_key(), Some("wt-w2"));
    // By keyboard: the row's button follows it.
    w.press(Key::Tab);
    assert_eq!(w.rt.presented_focus_key(), Some("space-menu-w2"));
    w.press(Key::Enter);
    assert!(w.shows(MENU_KEY));
    w.press(Key::Down);
    assert_eq!(
        w.rt.presented_focus_key(),
        Some("space-menu-item-new-session")
    );
    w.press(Key::Escape);
    assert_eq!(w.rt.presented_focus_key(), Some("space-menu-w2"));
}

#[test]
fn a_held_finger_opens_the_menu_on_a_phone() {
    let server = Server::start();
    let mut w = open(&server, PHONE);
    w.rt.update(|s, tx| s.open_drawer(tx));
    w.settle();
    long_press(&mut w, "wt-w2");
    assert!(w.shows(MENU_KEY));
    assert_eq!(w.rt.state.managed_session_id(), None);
    w.press(Key::Escape);
    // Touch buttons are always there.
    w.click("project-menu-p1");
    assert_eq!(
        words(&w, MENU_KEY),
        ["New session in primary workspace", "Remove project"]
    );
}

#[test]
fn open_and_new_session_here_and_in_primary() {
    let server = Server::start();
    let mut w = open(&server, WIDE);
    sensors_menu(&mut w);
    pick(&mut w, "open");
    assert_eq!(w.rt.state.managed_session_id(), Some("old"));
    sensors_menu(&mut w);
    pick(&mut w, "new-session");
    assert_eq!(target(&w), (some("p1"), some("w2")));
    menu_of(&mut w, Target::Project("p1".to_owned()));
    pick(&mut w, "new-primary");
    assert_eq!(target(&w), (some("p1"), some("w1")));
    assert!(server.writes().is_empty());
}

fn some(text: &str) -> Option<String> {
    Some(text.to_owned())
}

#[test]
fn a_project_without_a_workspace_says_so() {
    let server = Server::start();
    let mut w = open(&server, WIDE);
    list(&mut w, Vec::new());
    w.update(|s| {
        s.open_space_menu(
            Target::Project("p1".to_owned()),
            mahcode_app::ui::kit::MenuAnchor::Point([20.0, 20.0]),
            None,
        );
    });
    pick(&mut w, "new-primary");
    assert!(w.rt.state.new_session_target().is_none());
    let toast = w.rt.state.toast.as_ref().expect("a toast");
    assert_eq!(toast.message, "This project has no workspace yet");
}

#[test]
fn pin_and_archive_send_their_field_and_show_at_once() {
    let server = Server::start();
    let at = "2026-12-30T12:00:00Z";
    server.once(PATCH_W2, 200, saved(json!({ "pinned_at": at })));
    server.once(PATCH_W2, 200, saved(json!({ "archived_at": at })));
    let mut w = open(&server, WIDE);
    sensors_menu(&mut w);
    pick(&mut w, "pin");
    assert!(w.rt.state.workspace("w2").unwrap().pinned_at.is_some());
    w.serve();
    sensors_menu(&mut w);
    pick(&mut w, "archive");
    w.serve();
    let sent: Vec<_> = server.all().iter().map(|r| r.json()).collect();
    assert_eq!(
        sent,
        [json!({ "pinned": true }), json!({ "archived": true })]
    );
    assert_eq!(server.writes(), [PATCH_W2, PATCH_W2]);
}

#[test]
fn a_refused_change_goes_back_and_an_old_list_does_not_undo_a_saved_one() {
    let server = Server::start();
    server.refuse(PATCH_W2, "disk is full");
    server.once(PATCH_W2, 200, saved(json!({ "display_name": "Probes" })));
    let mut w = open(&server, WIDE);
    w.update(|s| s.toggle_pin_workspace("w2"));
    w.serve();
    assert!(w.rt.state.workspace("w2").unwrap().pinned_at.is_none());
    let toast = w.rt.state.toast.as_ref().expect("a toast");
    assert_eq!(toast.message, "Could not update workspace: disk is full");

    w.update(|s| s.rename_workspace("w2", "Probes"));
    // A list read before the answer, and one before the daemon saw the request.
    list(&mut w, vec![checkout(), sensors()]);
    assert_eq!(workspace_name(&w, "w2").as_deref(), Some("Probes"));
    w.serve();
    list(&mut w, vec![checkout(), sensors()]);
    assert_eq!(workspace_name(&w, "w2").as_deref(), Some("Probes"));
    // The next one was asked for after the answer, and is believed.
    list(&mut w, vec![checkout(), sensors()]);
    assert_eq!(workspace_name(&w, "w2").as_deref(), Some("sensors"));
}

#[test]
fn move_down_writes_the_order_and_a_refusal_restores_all_of_it() {
    let server = Server::start();
    let order = |id: &str, name: &str, at: i64| Workspace {
        sort_order: Some(at),
        ..workspace(id, name, WorkspaceKind::Managed)
    };
    server.refuse("PATCH /api/workspaces/w3", "no");
    server.once(PATCH_W2, 200, saved(json!({ "sort_order": 2 })));
    let mut w = open(&server, WIDE);
    list(
        &mut w,
        vec![
            checkout(),
            order("w2", "sensors", 1),
            order("w3", "pumps", 2),
        ],
    );
    sensors_menu(&mut w);
    pick(&mut w, "down");
    let at = |w: &Window, id: &str| w.rt.state.workspace(id).unwrap().sort_order;
    assert_eq!((at(&w, "w2"), at(&w, "w3")), (Some(2), Some(1)));
    w.serve();
    assert_eq!((at(&w, "w2"), at(&w, "w3")), (Some(1), Some(2)));
    let mut sent: Vec<_> = server
        .all()
        .iter()
        .filter(|r| r.method == "PATCH")
        .map(|r| (r.path.clone(), r.json()["sort_order"].as_i64()))
        .collect();
    sent.sort();
    let path = |id: &str| format!("/api/workspaces/{id}");
    // As in the web, the checkout is numbered too.
    assert_eq!(
        sent,
        [
            (path("w1"), None),
            (path("w1"), Some(0)),
            (path("w2"), Some(1)),
            (path("w2"), Some(2)),
            (path("w3"), Some(1)),
            (path("w3"), Some(2)),
        ]
    );
    let toast = w.rt.state.toast.as_ref().expect("a toast");
    assert_eq!(toast.message, "Could not reorder workspaces: no");
}

#[test]
fn copy_path_and_branch() {
    let server = Server::start();
    let mut w = open(&server, WIDE);
    let clipboard = rune::clipboard::memory();
    w.rt.use_clipboard(&clipboard);
    for (entry, text) in [
        ("copy-path", "/work/trees/sensors"),
        ("copy-branch", "mahcode/sensors"),
    ] {
        sensors_menu(&mut w);
        pick(&mut w, entry);
        assert_eq!(clipboard.text().as_deref().map(String::as_str), Some(text));
    }
}
