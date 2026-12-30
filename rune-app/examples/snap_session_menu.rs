//! Headless screenshot helper for PARITY item 3 (session menu, bulk menu, and dialogs).
//! Run with: `SNAP_SCENE=menu cargo run --example snap_session_menu -- --rune-size 1200x820 --rune-theme dark --rune-at 0.5 --prefer reduce-motion --rune-snap ../.tmp/sessionmenu3/app-menu-dark-wide.png`

use std::sync::mpsc;

use mahcode_app::model::overview::types::Session;
use mahcode_app::model::sidebar::api::{Data, Want};
use mahcode_app::model::sidebar::types::{Project, Workspace, WorkspaceKind};
use mahcode_app::ui::kit::MenuAnchor;
use mahcode_app::ui::{self, State};
use rune::{App, AppSpec, Cx, El};

fn sample_session(id: &str, title: &str, ws_id: &str, pinned: bool, unread: bool) -> Session {
    Session {
        id: id.to_owned(),
        title: Some(title.to_owned()),
        status: "idle".to_owned(),
        selected_model: Some("claude-sonnet-4-5".to_owned()),
        project_id: "p1".to_owned(),
        workspace_id: Some(ws_id.to_owned()),
        pinned_at: pinned.then(|| "2026-12-30T11:00:00Z".to_owned()),
        unread,
        created_at: "2026-12-01T00:00:00Z".to_owned(),
        updated_at: "2026-12-30T12:00:00Z".to_owned(),
        last_message_at: Some("2026-12-30T12:00:00Z".to_owned()),
        context_tokens: Some(42_000),
        context_window: Some(200_000),
        ..Default::default()
    }
}

fn base_state(scene: &str) -> State {
    let (tx, _rx) = mpsc::channel();
    let mut state = State::new("http://127.0.0.1:4141".to_owned(), tx);
    state.bots_loaded = true;
    state.sidebar.store.projects_loaded = true;
    state.apply_sidebar(
        &Want::Projects,
        Ok(Data::Projects(vec![Project {
            id: "p1".into(),
            name: "greenhouse".into(),
            path: "/work/greenhouse".into(),
            ..Default::default()
        }])),
    );
    state.apply_sidebar(
        &Want::Workspaces("p1".into()),
        Ok(Data::Workspaces(vec![
            Workspace {
                id: "w1".into(),
                project_id: "p1".into(),
                kind: WorkspaceKind::Primary,
                name: "greenhouse".into(),
                ..Default::default()
            },
            Workspace {
                id: "w2".into(),
                project_id: "p1".into(),
                kind: WorkspaceKind::Managed,
                name: "feat-session-menu".into(),
                ..Default::default()
            },
        ])),
    );
    state.apply_sidebar(
        &Want::Sessions,
        Ok(Data::Sessions(vec![
            sample_session("s1", "Review sidebar parity", "w1", true, false),
            sample_session("s2", "Fix optimistic rollback", "w1", false, true),
            sample_session("s3", "Add fixture server tests", "w1", false, false),
        ])),
    );
    state.sidebar.store.ui_state_loaded = true;

    match scene {
        "menu" => {
            state.open_session_menu(
                "s1".into(),
                MenuAnchor::Point([180.0, 185.0]),
                Some("sess-s1".into()),
            );
        }
        "bulk-menu" => {
            state.sidebar.session_selection.selected.insert("s1".into());
            state.sidebar.session_selection.selected.insert("s2".into());
            state.sidebar.session_selection.selected.insert("s3".into());
            state.open_session_menu(
                "s1".into(),
                MenuAnchor::Point([180.0, 215.0]),
                Some("sess-s1".into()),
            );
        }
        "rename" => state.open_rename_session_dialog("s1"),
        "move" => state.open_move_session_dialog("s1"),
        "delete" => state.open_delete_session_dialog("s1"),
        "bulk-delete" => {
            state.sidebar.session_selection.selected.insert("s1".into());
            state.sidebar.session_selection.selected.insert("s2".into());
            state.sidebar.session_selection.selected.insert("s3".into());
            state.open_bulk_delete_sessions_dialog();
        }
        _ => {}
    }
    state
}

fn phone_view(state: &State, cx: &mut Cx<State>) -> El {
    ui::view(state, cx).on_mount(|state: &mut State, tx| state.open_drawer(tx))
}

fn main() {
    let scene = std::env::var("SNAP_SCENE").unwrap_or_else(|_| "menu".into());
    let narrow = std::env::var("SNAP_NARROW").is_ok_and(|v| v == "1");
    let size = if narrow {
        (390.0, 844.0)
    } else {
        (1200.0, 820.0)
    };
    let view = if narrow { phone_view } else { ui::view };
    let mut spec = AppSpec::without_init("snap-session-menu", size, view);
    spec.poll = Some(ui::poll);
    App::new(spec)
        .init(move || base_state(&scene))
        .app_id("mahcode-snap-session-menu")
        .run();
}
