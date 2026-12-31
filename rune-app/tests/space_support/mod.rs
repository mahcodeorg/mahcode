//! Invented workspaces and helpers for the workspace and project menus.
#![allow(dead_code)]

use mahcode_app::model::sidebar::api::{Data, Want};
use mahcode_app::model::sidebar::types::{Workspace, WorkspaceGitSummary, WorkspaceKind};
use mahcode_app::ui::sidebar::space_menu::Target;
use rune::TouchPhase;
use serde_json::{Value, json};

pub use super::create_support::*;

pub const PATCH_W2: &str = "PATCH /api/workspaces/w2";
pub const DELETE_W2: &str = "DELETE /api/workspaces/w2";
pub const DELETE_P1: &str = "DELETE /api/projects/p1";

/// What the daemon answers to a change of "sensors".
pub fn saved(change: Value) -> Value {
    let mut record = json!({
        "id": "w2", "project_id": "p1", "kind": "managed", "name": "sensors",
        "path": "/work/trees/sensors",
    });
    for (key, value) in change.as_object().expect("fields") {
        record[key] = value.clone();
    }
    record
}

pub fn sensors() -> Workspace {
    Workspace {
        path: "/work/trees/sensors".to_owned(),
        git: Some(WorkspaceGitSummary {
            branch: Some("mahcode/sensors".to_owned()),
            ..Default::default()
        }),
        ..workspace("w2", "sensors", WorkspaceKind::Managed)
    }
}

pub fn checkout() -> Workspace {
    Workspace {
        path: "/work/greenhouse".to_owned(),
        ..workspace("w1", "greenhouse", WorkspaceKind::Primary)
    }
}

pub fn list(w: &mut Window, workspaces: Vec<Workspace>) {
    w.update(|s| {
        s.apply_sidebar(
            &Want::Workspaces("p1".to_owned()),
            Ok(Data::Workspaces(workspaces)),
        );
    });
}

/// A window whose worktree has a folder and a branch.
pub fn open(server: &Server, size: (f32, f32)) -> Window {
    let mut w = Window::open(server, size);
    list(&mut w, vec![checkout(), sensors()]);
    w
}

pub fn menu_of(w: &mut Window, target: Target) {
    let key = match &target {
        Target::Workspace(id) => format!("space-menu-{id}"),
        Target::Project(id) => format!("project-menu-{id}"),
    };
    // The button shows once the pointer is over its row or card header.
    let row = match &target {
        // A lone checkout is the project header's; with others it has a row like them.
        Target::Workspace(id) if id != "w1" || w.shows("wt-wrap-w1") => format!("wt-wrap-{id}"),
        _ => "project:p1-head".to_owned(),
    };
    hover(w, &row);
    w.click(&key);
}

pub fn hover(w: &mut Window, key: &str) {
    let (rect, _) = w.rt.presented(key).unwrap_or_else(|| panic!("no {key}"));
    w.rt.pointer_move(rect[0] + 30.0, rect[1] + rect[3] * 0.5);
    w.settle();
}

pub fn right_click(w: &mut Window, key: &str) {
    let (rect, _) = w.rt.presented(key).unwrap_or_else(|| panic!("no {key}"));
    let (x, y) = (rect[0] + 30.0, rect[1] + rect[3] * 0.5);
    w.rt.pointer_move(x, y);
    w.rt.secondary_down(x, y);
    w.rt.secondary_up(x, y);
    w.settle();
}

pub fn long_press(w: &mut Window, key: &str) {
    let (rect, _) = w.rt.presented(key).unwrap_or_else(|| panic!("no {key}"));
    let (x, y) = (rect[0] + 40.0, rect[1] + rect[3] * 0.5);
    w.rt.touch(0, TouchPhase::Started, x, y, 0.0);
    for _ in 0..45 {
        w.rt.frame(1.0 / 60.0);
    }
    w.rt.touch(0, TouchPhase::Ended, x, y, 0.75);
    w.settle();
}

/// The words under the element keyed `key`, in order.
pub fn words(w: &Window, key: &str) -> Vec<String> {
    let inside = format!("/{key}/");
    w.rt.elements()
        .into_iter()
        .filter(|e| e.path.contains(&inside))
        .filter_map(|e| e.text)
        .collect()
}

pub fn says(w: &Window, key: &str, part: &str) -> bool {
    words(w, key).join("\n").contains(part)
}

pub fn workspace_name(w: &Window, id: &str) -> Option<String> {
    w.rt.state.workspace(id).map(|x| x.title().to_owned())
}

/// Gone from the screen, its way out included.
pub fn closed(w: &mut Window, key: &str) -> bool {
    w.settle();
    w.settle();
    !w.shows(key)
}
