//! A project card lists its workspaces as the web does: a lone checkout is absorbed by the
//! header (its sessions straight under "Sessions"); anything else is a flat list of lines, the
//! checkout among them, with no "Worktrees" heading. Worktrees of a workspace nest under it.

#[path = "create_support/mod.rs"]
mod create_support;
#[path = "space_support/mod.rs"]
mod space_support;

use mahcode_app::model::overview::types::Session;
use mahcode_app::model::sidebar::api::{Data, Want};
use mahcode_app::model::sidebar::types::{Project, Workspace, WorkspaceGitSummary, WorkspaceKind};
use mahcode_app::ui::sidebar::space_menu::MENU_KEY;
use rune::Key;
use serde_json::Value;
use space_support::*;

fn session(id: &str, title: &str, workspace: &str) -> Session {
    let mut json: Value = session_json(id, Some(workspace), None);
    json["title"] = title.into();
    serde_json::from_value(json).expect("a session")
}

fn sessions() -> Vec<Session> {
    vec![
        session("a", "Water the beds", "w1"),
        session("c", "Check the sensors", "w2"),
    ]
}

fn child_of(id: &str, parent: &str) -> Workspace {
    Workspace {
        parent_workspace_id: Some(parent.to_owned()),
        ..workspace(id, id, WorkspaceKind::Managed)
    }
}

fn show(size: (f32, f32), workspaces: Vec<Workspace>) -> (Server, Window) {
    let server = Server::start();
    let mut w = open(&server, size);
    list(&mut w, workspaces);
    w.rt.update(|s, _| s.apply_sidebar(&Want::Sessions, Ok(Data::Sessions(sessions()))));
    w.settle();
    if size.0 < 600.0 {
        w.click("menu");
    }
    (server, w)
}

fn rect(w: &Window, key: &str) -> [f32; 4] {
    w.rt.presented(key).unwrap_or_else(|| panic!("no {key}")).0
}

fn times(w: &Window, text: &str) -> usize {
    w.rt.elements()
        .iter()
        .filter(|e| e.text.as_deref() == Some(text))
        .count()
}

fn lit(w: &Window, key: &str) -> bool {
    w.rt.elements()
        .iter()
        .find(|e| e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("no {key}"))
        .fill
        .a
        > 0.0
}

#[test]
fn a_lone_checkout_has_no_line_and_the_header_holds_its_menu() {
    let (_server, mut w) = show(WIDE, vec![checkout()]);
    assert!(!w.shows("wt-wrap-w1"), "no line of its own");
    assert_eq!(times(&w, "Worktrees"), 0);
    assert_eq!(times(&w, "Water the beds"), 1);
    hover(&mut w, "project:p1-head");
    assert!(w.shows("space-menu-w1"), "its menu is on the header");
}

#[test]
fn with_worktrees_the_checkout_is_a_line_among_them_and_the_header_has_no_branch_menu() {
    let (_server, mut w) = show(WIDE, vec![checkout(), sensors()]);
    assert_eq!(times(&w, "Worktrees"), 0);
    let (r1, r2) = (rect(&w, "wt-wrap-w1"), rect(&w, "wt-wrap-w2"));
    for (key, own) in [("sess-wrap-a", r1), ("sess-wrap-c", r2)] {
        let s = rect(&w, key);
        assert!(
            s[1] >= own[1] + own[3] && s[0] > own[0],
            "{key} under its line"
        );
    }
    assert_eq!(times(&w, "Check the sensors"), 1);
    hover(&mut w, "project:p1-head");
    assert!(w.shows("project-menu-p1"));
    assert!(!w.shows("space-menu-w1"), "not on the header any more");
    hover(&mut w, "wt-wrap-w1");
    assert!(w.shows("space-menu-w1"), "on its own line");
    // The moves of the manual order are in the menu of a line.
    hover(&mut w, "wt-wrap-w2");
    w.click("space-menu-w2");
    let entries = words(&w, MENU_KEY);
    assert!(entries.iter().any(|x| x == "Move up"), "{entries:?}");
}

#[test]
fn a_worktree_of_a_workspace_nests_twelve_in_and_in_a_lone_checkout_not_at_all() {
    let (_server, w) = show(WIDE, vec![checkout(), sensors(), child_of("w5", "w2")]);
    let (parent, child) = (rect(&w, "wt-wrap-w2"), rect(&w, "wt-wrap-w5"));
    assert!(
        (child[0] - parent[0] - 12.0).abs() < 0.5,
        "{parent:?} {child:?}"
    );
    assert!(child[1] > parent[1]);
    assert_eq!(times(&w, "Worktrees"), 0);

    let (_server, w) = show(WIDE, vec![checkout(), child_of("w6", "w1")]);
    // Under the header's heading, level with the sessions.
    let (child, session) = (rect(&w, "wt-wrap-w6"), rect(&w, "sess-wrap-a"));
    assert!((child[0] - session[0]).abs() < 0.5, "{child:?} {session:?}");
}

#[test]
fn a_nested_project_keeps_its_own_card() {
    let server = Server::start();
    let mut w = open(&server, WIDE);
    let seedlings = Project {
        id: "p2".to_owned(),
        name: "seedlings".to_owned(),
        parent_project_id: Some("p1".to_owned()),
        ..Default::default()
    };
    let p1 = Project {
        id: "p1".to_owned(),
        name: "greenhouse".to_owned(),
        ..Default::default()
    };
    w.rt.update(|s, _| {
        s.apply_sidebar(&Want::Projects, Ok(Data::Projects(vec![p1, seedlings])));
        s.apply_sidebar(
            &Want::Workspaces("p2".to_owned()),
            Ok(Data::Workspaces(vec![Workspace {
                project_id: "p2".to_owned(),
                ..workspace("w9", "seedlings", WorkspaceKind::Primary)
            }])),
        );
    });
    w.settle();
    assert!(w.shows("project:p2-head"));
    assert!(!w.shows("wt-wrap-w9"), "its lone checkout is in its header");
    assert!(w.shows("wt-wrap-w2"), "the parent's own lines stay");
}

#[test]
fn an_empty_checkout_shows_only_when_the_setting_says_so() {
    for (on, shown) in [(true, true), (false, false)] {
        let (_server, mut w) = show(WIDE, vec![checkout(), sensors()]);
        w.rt.update(|s, _| {
            s.apply_sidebar(
                &Want::Sessions,
                Ok(Data::Sessions(vec![session(
                    "c",
                    "Check the sensors",
                    "w2",
                )])),
            )
        });
        w.update(|s| s.sidebar.store.ui_state.prefs.sidebar.show_empty_primary = on);
        w.settle();
        assert_eq!(w.shows("wt-wrap-w1"), shown, "show_empty_primary={on}");
        assert!(w.shows("wt-wrap-w2"));
    }
}

#[test]
fn the_line_of_the_open_chat_is_lit_and_no_other() {
    let (_server, mut w) = show(WIDE, vec![checkout(), sensors()]);
    assert!(!lit(&w, "wt-w1") && !lit(&w, "wt-w2"));
    w.click("sess-c");
    w.settle();
    assert!(lit(&w, "wt-w2"), "the chat's workspace");
    assert!(!lit(&w, "wt-w1"));
}

#[test]
fn on_a_phone_a_held_finger_opens_the_menu_of_a_line() {
    let (_server, mut w) = show(PHONE, vec![checkout(), sensors()]);
    long_press(&mut w, "wt-wrap-w2");
    assert!(w.shows(MENU_KEY));
    for key in ["wt-wrap-w1", "wt-wrap-w2", "sess-wrap-c"] {
        let r = rect(&w, key);
        assert!(r[0] >= 0.0 && r[0] + r[2] <= PHONE.0, "{key} {r:?}");
    }
}

/// Where the words of a branch end, inside the line keyed `line`.
fn branch_end(w: &Window, line: &str, branch: &str) -> f32 {
    let inside = format!("/{line}/");
    let found =
        w.rt.elements()
            .into_iter()
            .find(|e| e.path.contains(&inside) && e.text.as_deref() == Some(branch))
            .unwrap_or_else(|| panic!("no {branch} in {line}"));
    found.rect[0] + found.rect[2]
}

#[test]
fn a_short_and_a_long_branch_end_at_the_same_place() {
    let main = Workspace {
        git: Some(WorkspaceGitSummary {
            branch: Some("m".to_owned()),
            ..Default::default()
        }),
        ..checkout()
    };
    for size in [WIDE, PHONE] {
        let (_server, w) = show(size, vec![main.clone(), sensors()]);
        let short = branch_end(&w, "wt-w1", "m");
        let long = branch_end(&w, "wt-w2", "mahcode/sensors");
        assert!((short - long).abs() < 0.5, "{size:?}: {short} {long}");
    }
}

/// Presses Tab until `key` has the focus.
fn tab_to(w: &mut Window, key: &str) {
    for _ in 0..200 {
        if w.rt.focused_key().as_deref() == Some(key) {
            return;
        }
        w.press(Key::Tab);
    }
    panic!("Tab never reached {key}");
}

#[test]
fn the_keyboard_reaches_a_line_and_opens_its_menu_from_the_button() {
    let (_server, mut w) = show(WIDE, vec![checkout(), sensors()]);
    assert!(!w.shows("space-menu-w2"));
    tab_to(&mut w, "wt-w2");
    assert!(w.shows("space-menu-w2"), "the button shows on focus");
    w.press(Key::Tab);
    assert_eq!(w.rt.focused_key().as_deref(), Some("space-menu-w2"));
    w.press(Key::Enter);
    assert!(w.shows(MENU_KEY));
    w.press(Key::Escape);
    assert!(closed(&mut w, MENU_KEY));
    assert_eq!(w.rt.focused_key().as_deref(), Some("space-menu-w2"));
}
