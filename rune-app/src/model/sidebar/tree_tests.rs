use std::collections::HashSet;

use super::tree::{
    build_sidebar_tree, inline_workspace, partition_bots, pinned_first, sort_by_order,
    split_visible,
};
use super::types::{Project, SidebarPrefs, Workspace, WorkspaceKind};
use crate::model::overview::types::Session;
use crate::model::types::Bot;

fn project(id: &str, name: &str, sort_order: Option<i64>) -> Project {
    Project {
        id: id.into(),
        name: name.into(),
        sort_order,
        ..Default::default()
    }
}

fn ws(
    id: &str,
    project_id: &str,
    kind: WorkspaceKind,
    name: &str,
    parent: Option<&str>,
) -> Workspace {
    Workspace {
        id: id.into(),
        project_id: project_id.into(),
        kind,
        name: name.into(),
        parent_workspace_id: parent.map(str::to_owned),
        created_at: "2026-12-01T00:00:00Z".into(),
        last_activity_at: "2026-12-01T00:00:00Z".into(),
        ..Default::default()
    }
}

fn session(id: &str, ws_id: &str, hidden: bool, archived: bool, pinned: bool) -> Session {
    Session {
        id: id.into(),
        workspace_id: Some(ws_id.into()),
        hidden: hidden.then_some(true),
        archived_at: archived.then(|| "2026-12-02T00:00:00Z".into()),
        pinned_at: pinned.then(|| "2026-12-02T00:00:00Z".into()),
        created_at: "2026-12-01T00:00:00Z".into(),
        updated_at: "2026-12-01T00:00:00Z".into(),
        ..Default::default()
    }
}

#[test]
fn groups_by_project_nests_worktrees_and_hides_external() {
    let projects = vec![
        project("p2", "Docs", Some(2)),
        project("p1", "App", Some(1)),
    ];
    let workspaces = vec![
        ws("w1", "p1", WorkspaceKind::Primary, "main", None),
        ws("w2", "p1", WorkspaceKind::Managed, "feat-a", Some("w1")),
        ws("w3", "p1", WorkspaceKind::External, "ext", None),
        ws("w4", "p2", WorkspaceKind::Primary, "main", None),
    ];
    let sessions = vec![
        session("s1", "w1", false, false, false),
        session("s2", "w1", true, false, false),
        session("s3", "w1", false, true, false),
        session("s_bot", "w1", false, false, false),
    ];
    let mut bot_sessions = HashSet::new();
    bot_sessions.insert("s_bot");

    let groups = build_sidebar_tree(
        &projects,
        &workspaces,
        &sessions,
        &SidebarPrefs::default(),
        &bot_sessions,
    );
    assert_eq!(groups.len(), 2);
    assert_eq!(groups[0].label, "App");
    assert_eq!(groups[1].label, "Docs");
    assert_eq!(groups[0].workspaces.len(), 1);
    assert!(inline_workspace(&groups[0]).is_some());
    assert_eq!(groups[0].workspaces[0].sessions.len(), 1);
    assert_eq!(groups[0].workspaces[0].sessions[0].id, "s1");
    assert_eq!(groups[0].workspaces[0].children.len(), 1);
    assert_eq!(groups[0].workspaces[0].children[0].label, "feat-a");
}

#[test]
fn sort_by_order_keeps_unlisted_at_end() {
    let items = vec!["a", "b", "c", "d"];
    let order = vec!["c".into(), "a".into()];
    let sorted = sort_by_order(&items, &order, |s| s);
    assert_eq!(sorted, vec!["c", "a", "b", "d"]);
}

#[test]
fn partition_bots_splits_personal_and_project() {
    let b1 = Bot {
        id: "b1".into(),
        kind: "personal".into(),
        ..Default::default()
    };
    let mut b2 = Bot {
        id: "b2".into(),
        ..Default::default()
    };
    b2.details.project_id = "p1".into();
    let bots = [b1, b2];
    let (personal, by_project) = partition_bots(&bots);
    assert_eq!(personal.len(), 1);
    assert_eq!(personal[0].id, "b1");
    assert_eq!(by_project["p1"].len(), 1);
    assert_eq!(by_project["p1"][0].id, "b2");
}

#[test]
fn pinned_first_and_split_visible() {
    let s1 = session("s1", "w1", false, false, false);
    let s2 = session("s2", "w1", false, false, true);
    let s3 = session("s3", "w1", false, false, false);
    let s4 = session("s4", "w1", false, false, false);
    let list = vec![s1, s2, s3, s4];
    let pinned = pinned_first(&list);
    assert_eq!(pinned[0].id, "s2");

    let (vis, hidden, can_collapse) = split_visible(&list, false, 2, |s| s.id == "s4");
    assert_eq!(vis.len(), 3);
    assert_eq!(hidden, 1);
    assert!(!can_collapse);

    let (vis_open, hidden_open, can_collapse_open) =
        split_visible(&list, true, 2, |s| s.id == "s4");
    assert_eq!(vis_open.len(), 4);
    assert_eq!(hidden_open, 0);
    assert!(can_collapse_open);
}
