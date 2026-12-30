//! A card with no project (grouped by status, or not at all) is one flat list of workspaces,
//! as the web draws it: no "Sessions" or "Worktrees" headings, each workspace a one-line row,
//! its sessions indented under it, each listed once.

#[path = "create_support/mod.rs"]
mod create_support;
#[path = "space_support/mod.rs"]
mod space_support;

use mahcode_app::model::overview::types::Session;
use mahcode_app::model::sidebar::api::{Data, Want};
use serde_json::Value;
use space_support::*;

fn session(id: &str, title: &str, workspace: &str) -> Session {
    let mut json: Value = session_json(id, Some(workspace), None);
    json["title"] = title.into();
    serde_json::from_value(json).expect("a session")
}

fn grouped(size: (f32, f32), by: &'static str) -> (Server, Window) {
    let server = Server::start();
    let mut w = open(&server, size);
    let sessions = vec![
        session("a", "Water the beds", "w1"),
        session("b", "Prune the vines", "w1"),
        session("c", "Check the sensors", "w2"),
    ];
    w.rt.update(|s, _| {
        s.apply_sidebar(&Want::Sessions, Ok(Data::Sessions(sessions)));
        s.set_sidebar_group_by(by);
    });
    w.settle();
    if size.0 < 600.0 {
        w.click("menu");
    }
    (server, w)
}

fn times(w: &Window, text: &str) -> usize {
    w.rt.elements()
        .iter()
        .filter(|e| e.text.as_deref() == Some(text))
        .count()
}

fn rect(w: &Window, key: &str) -> [f32; 4] {
    w.rt.presented(key).unwrap_or_else(|| panic!("no {key}")).0
}

fn check(w: &Window, by: &str) {
    for heading in ["Sessions", "Worktrees"] {
        assert_eq!(times(w, heading), 0, "{by}: no {heading} heading");
    }
    // Rows in model order: the checkout, then its worktree.
    let (r1, r2) = (rect(w, "wt-wrap-w1"), rect(w, "wt-wrap-w2"));
    // Each workspace's sessions stand under its own row and before the next row.
    for key in ["sess-wrap-a", "sess-wrap-b"] {
        let s = rect(w, key);
        assert!(
            r1[1] + r1[3] <= s[1] && s[1] < r2[1],
            "{by}: {key} under w1"
        );
        assert!(s[0] > r1[0], "{by}: {key} is indented");
    }
    let c = rect(w, "sess-wrap-c");
    assert!(c[1] >= r2[1] + r2[3], "{by}: c under w2");
    assert!(c[0] > r2[0], "{by}: c is indented");
    for title in ["Water the beds", "Prune the vines", "Check the sensors"] {
        assert_eq!(times(w, title), 1, "{by}: {title} once");
    }
    // Name and branch share the line: a row of one line, not two.
    assert!(says(w, "wt-w2", "sensors") && says(w, "wt-w2", "mahcode/sensors"));
    assert!(r2[3] < 30.0, "{by}: the row is one line, {}", r2[3]);
    // The rows are one under the other and the same width.
    assert!((r1[2] - r2[2]).abs() < 0.5, "{by}: same width");
}

#[test]
fn a_flat_list_of_workspaces_with_their_sessions_under_each() {
    for by in ["status", "none"] {
        let (_server, w) = grouped(WIDE, by);
        check(&w, by);
    }
}

#[test]
fn on_a_phone_it_is_the_same_list_and_fits() {
    for by in ["status", "none"] {
        let (_server, w) = grouped(PHONE, by);
        check(&w, by);
        for key in ["wt-wrap-w1", "wt-wrap-w2", "sess-wrap-c"] {
            let r = rect(&w, key);
            assert!(r[0] >= 0.0 && r[0] + r[2] <= PHONE.0, "{by}: {key} {r:?}");
        }
    }
}

#[test]
fn a_worktrees_own_session_is_listed_once_under_it_and_not_under_the_checkout() {
    let (_server, w) = grouped(WIDE, "none");
    assert_eq!(times(&w, "Check the sensors"), 1);
    let (r2, c) = (rect(&w, "wt-wrap-w2"), rect(&w, "sess-wrap-c"));
    assert!(c[1] >= r2[1] + r2[3]);
}
