use std::fs;
use std::path::PathBuf;

use super::api::{self, Data, Want};
use super::types::WorkspaceKind;
use crate::model::source::Source;

#[test]
fn parses_project_with_missing_and_null_fields() {
    let body = r#"[
        {"id":"p1","name":"Alpha","path":"/work/alpha","parent_project_id":null,"sort_order":2,"extra":"ignored"},
        {"id":"p2"}
    ]"#;
    let Data::Projects(list) = api::parse(&Want::Projects, body).unwrap() else {
        panic!("expected projects");
    };
    assert_eq!(list.len(), 2);
    assert_eq!(list[0].id, "p1");
    assert_eq!(list[0].name, "Alpha");
    assert_eq!(list[0].sort_order, Some(2));
    assert_eq!(list[0].parent_project_id, None);
    assert_eq!(list[1].id, "p2");
    assert_eq!(list[1].name, "");
    assert_eq!(list[1].is_git, None);
}

#[test]
fn parses_workspaces_with_and_without_git() {
    let body = r#"[
        {
            "id":"w1",
            "project_id":"p1",
            "kind":"managed",
            "name":"feat-one",
            "display_name":null,
            "git":{"branch":"feat/one","ahead":2,"behind":0,"dirty_files":3,"insertions":12,"deletions":4}
        },
        {
            "id":"w2",
            "project_id":"p1",
            "kind":"future_kind",
            "name":"other",
            "display_name":"Custom Title"
        }
    ]"#;
    let Data::Workspaces(list) = api::parse(&Want::Workspaces("p1".into()), body).unwrap() else {
        panic!("expected workspaces");
    };
    assert_eq!(list.len(), 2);
    assert_eq!(list[0].kind, WorkspaceKind::Managed);
    assert_eq!(list[0].title(), "feat-one");
    assert_eq!(
        list[0].git.as_ref().and_then(|g| g.branch.as_deref()),
        Some("feat/one")
    );
    assert_eq!(list[1].kind, WorkspaceKind::Other);
    assert_eq!(list[1].title(), "Custom Title");
    assert_eq!(list[1].git, None);
}

#[test]
fn parses_ui_state_with_defaults() {
    let Data::UiState(empty) = api::parse(&Want::UiState, "{}").unwrap() else {
        panic!("expected ui state");
    };
    assert_eq!(empty.revision, 0);
    assert!(empty.prefs.sidebar.show_empty_primary);
    assert!(empty.prefs.sidebar.show_models);
    assert!(empty.bot_order.is_empty());

    let body = r#"{
        "revision": 7,
        "bot_order": ["b2", "b1"],
        "pinned_tabs": [{"id":"pt1","kind":"session","ref":"s1","title":"Pinned"}],
        "prefs": {
            "sidebar": {
                "collapsed": ["project:p1"],
                "show_archived": true,
                "show_models": null
            }
        }
    }"#;
    let Data::UiState(state) = api::parse(&Want::UiState, body).unwrap() else {
        panic!("expected ui state");
    };
    assert_eq!(state.revision, 7);
    assert_eq!(state.bot_order, vec!["b2", "b1"]);
    assert_eq!(state.pinned_tabs[0].target_str(), "s1");
    assert_eq!(state.prefs.sidebar.collapsed, vec!["project:p1"]);
    assert!(state.prefs.sidebar.show_archived);
    assert!(state.prefs.sidebar.show_models);
}

#[test]
fn fixtures_missing_reads_empty_and_error_file_fails() {
    let dir: PathBuf = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../.tmp/rune-app")
        .join(format!("test-sidebar-api-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("projects.error"), "daemon down\n").unwrap();

    let source = Source::Fixtures(dir.clone());
    assert_eq!(
        api::fetch(&source, &Want::Projects).unwrap_err(),
        "daemon down"
    );
    assert_eq!(
        api::fetch(&source, &Want::Sessions).unwrap(),
        Data::Sessions(Vec::new())
    );
    assert_eq!(
        api::fetch(&source, &Want::UiState).unwrap(),
        Data::UiState(Box::default())
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn parses_sessions_with_sidebar_fields() {
    let body = r#"[
        {
            "id":"s1",
            "project_id":"p1",
            "workspace_id":"w1",
            "title":"Refactor",
            "status":"running",
            "hidden":false,
            "unread":true,
            "pinned_at":"2026-12-01T10:00:00Z",
            "context_tokens":42000,
            "context_window":200000,
            "message_count":14,
            "compacting":true
        }
    ]"#;
    let Data::Sessions(list) = api::parse(&Want::Sessions, body).unwrap() else {
        panic!("expected sessions");
    };
    assert_eq!(list[0].project_id, "p1");
    assert_eq!(list[0].workspace_id.as_deref(), Some("w1"));
    assert!(list[0].unread);
    assert!(list[0].compacting);
    assert_eq!(list[0].context_tokens, Some(42000));
    assert_eq!(list[0].context_window, Some(200000));
    assert_eq!(list[0].message_count, Some(14));
}
