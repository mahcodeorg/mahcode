//! Drag-to-reorder bot row tests using real pointer events in Rune's headless runtime.

use std::sync::mpsc;

use mahcode_app::model::overview::types::BotDetails;
use mahcode_app::model::sidebar::types::{Project, UiState, Workspace, WorkspaceKind};
use mahcode_app::model::socket::Incoming;
use mahcode_app::model::types::Bot;
use mahcode_app::model::wire::{Event, ServerMessage};
use mahcode_app::ui::{self, Reply, State};
use rune::{App, AppSpec, Env, Key, KeyEvent, Mods, Runtime};

const WIDE: (f32, f32) = (1200.0, 820.0);

fn bot(id: &str, name: &str, project_id: &str, personal: bool, created_at: i64) -> Bot {
    Bot {
        id: id.to_owned(),
        session_id: format!("s-{id}"),
        name: name.to_owned(),
        kind: if personal { "personal" } else { "project" }.to_owned(),
        created_at,
        details: BotDetails {
            project_id: project_id.to_owned(),
            ..Default::default()
        },
        ..Bot::default()
    }
}

fn harness() -> Runtime<State> {
    let (tx, _rx) = mpsc::channel();
    let mut state = State::new("test".to_owned(), tx);
    state.sidebar.store.projects = vec![Project {
        id: "p1".to_owned(),
        name: "garden".to_owned(),
        ..Project::default()
    }];
    state.sidebar.store.projects_loaded = true;
    state.sidebar.store.workspaces.insert(
        "p1".to_owned(),
        vec![Workspace {
            id: "w1".to_owned(),
            project_id: "p1".to_owned(),
            kind: WorkspaceKind::Primary,
            name: "garden".to_owned(),
            ..Workspace::default()
        }],
    );
    state.apply(Reply::Bots(Ok(vec![
        bot("p-a", "Personal A", "own1", true, 1),
        bot("p-b", "Personal B", "own2", true, 2),
        bot("b1", "Alpha", "p1", false, 3),
        bot("b2", "Beta", "p1", false, 4),
        bot("b3", "Gamma", "p1", false, 5),
    ])));
    let spec = AppSpec::without_init("test", WIDE, ui::view);
    let mut rt = App::new(spec)
        .init(move || state)
        .headless_runtime(WIDE, Env::new(true, 1.0));
    settle(&mut rt);
    rt
}

fn settle(rt: &mut Runtime<State>) {
    for _ in 0..16 {
        rt.frame(1.0 / 60.0);
    }
}

fn center(rt: &Runtime<State>, key: &str) -> (f32, f32) {
    let (rect, _) = rt.presented(key).unwrap_or_else(|| panic!("missing {key}"));
    (rect[0] + rect[2] * 0.5, rect[1] + rect[3] * 0.5)
}

#[test]
fn small_press_still_selects_bot_instead_of_dragging() {
    let mut rt = harness();
    rt.click("bot-b1");
    settle(&mut rt);
    assert_eq!(rt.state.selected.as_deref(), Some("b1"));
    assert!(rt.state.sidebar.drag.is_none());
}

#[test]
fn dragging_bot_down_shows_drop_line_and_commits_reorder() {
    let mut rt = harness();
    let (x, y1) = center(&rt, "bot-wrap-b1");
    let (_, y3) = center(&rt, "bot-wrap-b3");

    rt.pointer_move(x, y1);
    rt.pointer_down(x, y1);
    rt.pointer_move(x, y1 + 12.0);
    settle(&mut rt);
    assert!(rt.state.sidebar.drag.is_some());

    rt.pointer_move(x, y3);
    settle(&mut rt);
    assert!(rt.presented("drop-line-b3").is_some());

    rt.pointer_up(x, y3);
    settle(&mut rt);
    assert!(rt.state.sidebar.drag.is_none());
    let proj_order: Vec<&str> = rt
        .state
        .bots
        .iter()
        .filter(|b| !b.personal())
        .map(|b| b.id.as_str())
        .collect();
    assert_eq!(proj_order, vec!["b2", "b3", "b1"]);
}

#[test]
fn escape_cancels_drag_without_reordering() {
    let mut rt = harness();
    let (x, y1) = center(&rt, "bot-wrap-b1");
    let (_, y3) = center(&rt, "bot-wrap-b3");

    rt.pointer_move(x, y1);
    rt.pointer_down(x, y1);
    rt.pointer_move(x, y3);
    settle(&mut rt);
    assert!(rt.state.sidebar.drag.is_some());

    rt.key(KeyEvent {
        key: Key::Escape,
        mods: Mods::default(),
    });
    settle(&mut rt);
    assert!(rt.state.sidebar.drag.is_none());
    let proj_order: Vec<&str> = rt
        .state
        .bots
        .iter()
        .filter(|b| !b.personal())
        .map(|b| b.id.as_str())
        .collect();
    assert_eq!(proj_order, vec!["b1", "b2", "b3"]);
}

#[test]
fn live_ui_state_update_mid_drag_does_not_break_drop() {
    let mut rt = harness();
    let (x, y1) = center(&rt, "bot-wrap-b1");
    let (_, y2) = center(&rt, "bot-wrap-b2");

    rt.pointer_move(x, y1);
    rt.pointer_down(x, y1);
    rt.pointer_move(x, y2);
    settle(&mut rt);

    // Simulate a live update from the web client while dragging.
    rt.update(|st, _| {
        st.live(Incoming::Messages(vec![ServerMessage::Event(
            Event::UiStateChanged {
                revision: Some(5),
                state: Some(UiState {
                    revision: 5,
                    bot_order: vec![
                        "p-b".into(),
                        "p-a".into(),
                        "b1".into(),
                        "b2".into(),
                        "b3".into(),
                    ],
                    ..UiState::default()
                }),
            },
        )]));
    });
    settle(&mut rt);
    assert!(rt.state.sidebar.drag.is_some());

    rt.pointer_up(x, y2);
    settle(&mut rt);
    assert!(rt.state.sidebar.drag.is_none());
}
