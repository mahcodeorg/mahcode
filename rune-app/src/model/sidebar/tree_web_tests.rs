//! The cases of the web's `workspaceTreeModel.test.ts`, over the same shapes of data.

use std::collections::HashSet;

use super::status::SessionUiState;
use super::tree::{SidebarGroup, build_sidebar_tree};
use super::types::{Project, SidebarPrefs, Workspace, WorkspaceKind};
use crate::model::overview::types::Session;

fn projects() -> Vec<Project> {
    [("p1", "mahcode"), ("p2", "docs")]
        .map(|(id, name)| Project {
            id: id.into(),
            name: name.into(),
            ..Default::default()
        })
        .into()
}

fn ws(id: &str, project: &str, kind: WorkspaceKind, order: i64, parent: Option<&str>) -> Workspace {
    Workspace {
        id: id.into(),
        project_id: project.into(),
        kind,
        name: id.into(),
        sort_order: Some(order),
        parent_workspace_id: parent.map(str::to_owned),
        created_at: "2026-12-01T00:00:00Z".into(),
        last_activity_at: "2026-12-20T18:00:00Z".into(),
        ..Default::default()
    }
}

fn child(id: &str, parent: &str) -> Workspace {
    ws(id, "p1", WorkspaceKind::Managed, 1, Some(parent))
}

fn workspaces() -> Vec<Workspace> {
    let mut archived = ws("w4", "p2", WorkspaceKind::Primary, 0, None);
    archived.archived_at = Some("2026-12-18T00:00:00Z".into());
    vec![
        ws("w1", "p1", WorkspaceKind::Primary, 0, None),
        child("w2", "w1"),
        ws("w3", "p1", WorkspaceKind::External, 2, None),
        archived,
    ]
}

fn running() -> Session {
    Session {
        id: "s1".into(),
        project_id: "p1".into(),
        workspace_id: Some("w2".into()),
        status: "running".into(),
        ..Default::default()
    }
}

fn tree(workspaces: &[Workspace], sessions: &[Session], prefs: SidebarPrefs) -> Vec<SidebarGroup> {
    build_sidebar_tree(&projects(), workspaces, sessions, &prefs, &HashSet::new())
}

fn ids(nodes: &[super::tree::WorkspaceNode]) -> Vec<&str> {
    nodes.iter().map(|n| n.workspace.id.as_str()).collect()
}

fn group<'a>(groups: &'a [SidebarGroup], label: &str) -> &'a SidebarGroup {
    groups.iter().find(|g| g.label == label).unwrap()
}

#[test]
fn archived_and_external_are_hidden_until_asked_for() {
    let groups = tree(&workspaces(), &[running()], SidebarPrefs::default());
    assert_eq!(groups.len(), 1);
    assert_eq!(ids(&groups[0].workspaces), ["w1"]);
    assert_eq!(ids(&groups[0].workspaces[0].children), ["w2"]);

    let all = tree(
        &workspaces(),
        &[running()],
        SidebarPrefs {
            show_external_worktrees: true,
            show_archived: true,
            ..Default::default()
        },
    );
    assert_eq!(all.len(), 2);
    assert_eq!(ids(&all[0].workspaces), ["w4"]);
    assert_eq!(ids(&all[1].workspaces), ["w1", "w3"]);
}

#[test]
fn status_groups_keep_a_parent_whose_child_works() {
    let groups = tree(
        &workspaces(),
        &[running()],
        SidebarPrefs {
            group_by: "status".into(),
            filter: "active".into(),
            ..Default::default()
        },
    );
    assert_eq!(groups.len(), 1);
    assert_eq!(groups[0].status, Some(SessionUiState::Working));
    assert_eq!(ids(&groups[0].workspaces), ["w1"]);
    assert_eq!(ids(&groups[0].workspaces[0].children), ["w2"]);
}

#[test]
fn an_empty_primary_can_be_hidden() {
    let groups = tree(
        &workspaces(),
        &[running()],
        SidebarPrefs {
            show_empty_primary: false,
            ..Default::default()
        },
    );
    assert_eq!(ids(&groups[0].workspaces), ["w2"]);
}

#[test]
fn grandchildren_sit_one_level_under_the_top_and_orphans_stay_on_top() {
    let mut list = workspaces();
    list.push(child("w5", "w2"));
    list.push(child("orphan", "missing"));
    let groups = tree(&list, &[], SidebarPrefs::default());
    let top = &groups[0].workspaces;
    assert_eq!(ids(top), ["w1", "orphan"]);
    let kids = &top[0].children;
    assert_eq!(kids.len(), 2);
    assert!(kids.iter().all(|k| k.children.is_empty()));
}

#[test]
fn an_archived_or_foreign_parent_takes_no_children() {
    let mut list = workspaces();
    let mut archived = ws("arch", "p1", WorkspaceKind::Managed, 1, None);
    archived.archived_at = Some("2026-12-19T00:00:00Z".into());
    list.push(archived);
    list.push(child("of-arch", "arch"));
    list.push(ws("cross", "p2", WorkspaceKind::Managed, 1, Some("w1")));
    let groups = tree(
        &list,
        &[],
        SidebarPrefs {
            show_archived: true,
            ..Default::default()
        },
    );
    let own = &group(&groups, "mahcode").workspaces;
    assert!(ids(own).contains(&"of-arch"));
    let arch = own.iter().find(|n| n.workspace.id == "arch").unwrap();
    assert!(arch.children.is_empty());
    assert!(ids(&group(&groups, "docs").workspaces).contains(&"cross"));
}

#[test]
fn a_child_that_needs_you_wins_the_rollup() {
    let mut list = workspaces();
    list.push(child("needs", "w1"));
    let asks = Session {
        id: "s2".into(),
        workspace_id: Some("needs".into()),
        status: "idle".into(),
        attention: Some(serde_json::json!("question")),
        ..Default::default()
    };
    let groups = tree(&list, &[running(), asks], SidebarPrefs::default());
    assert_eq!(groups[0].workspaces.len(), 1);
    assert_eq!(groups[0].workspaces[0].state, SessionUiState::NeedsYou);
}

#[test]
fn cycles_drop_no_workspace() {
    let prefs = SidebarPrefs {
        sort: "name".into(),
        ..Default::default()
    };
    let two = [child("a", "b"), child("b", "a")];
    let groups = tree(&two, &[], prefs.clone());
    assert_eq!(ids(&groups[0].workspaces), ["a", "b"]);

    let three = [
        child("c-child", "c2"),
        child("c1", "c3"),
        child("c2", "c1"),
        child("c3", "c2"),
    ];
    let groups = tree(&three, &[], prefs);
    assert_eq!(ids(&groups[0].workspaces), ["c-child", "c1", "c2", "c3"]);
    assert!(groups[0].workspaces.iter().all(|n| n.children.is_empty()));
}
