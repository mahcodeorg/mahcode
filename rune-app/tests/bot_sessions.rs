//! Headless runtime tests for managed worker sessions listed under a bot row in the Bots tab.

use std::sync::mpsc;

use mahcode_app::model::overview::api::{Data as OvData, Want as OvWant};
use mahcode_app::model::overview::types::{BotDetails, Session};
use mahcode_app::model::overview::worker::Message;
use mahcode_app::model::sidebar::types::{Project, Workspace, WorkspaceKind};
use mahcode_app::model::types::Bot;
use mahcode_app::ui::sidebar::Tab;
use mahcode_app::ui::{self, Reply, State};
use rune::{App, AppSpec, Env, Runtime};

const WIDE: (f32, f32) = (1200.0, 900.0);
const NARROW_MENU: (f32, f32) = (340.0, 900.0);

fn bot(id: &str, name: &str, created_at: i64) -> Bot {
    Bot {
        id: id.to_owned(),
        session_id: format!("bs-{id}"),
        name: name.to_owned(),
        kind: "project".to_owned(),
        description: "Handles garden tasks".to_owned(),
        created_at,
        details: BotDetails {
            project_id: "p1".to_owned(),
            ..Default::default()
        },
        ..Bot::default()
    }
}

fn session(id: &str, owner: &str, title: &str, status: &str) -> Session {
    Session {
        id: id.to_owned(),
        owner_session_id: Some(owner.to_owned()),
        title: Some(title.to_owned()),
        status: status.to_owned(),
        project_id: "p1".to_owned(),
        workspace_id: Some("w1".to_owned()),
        created_at: "2026-03-01T10:00:00Z".to_owned(),
        updated_at: "2026-03-01T11:00:00Z".to_owned(),
        ..Default::default()
    }
}

struct Harness {
    rt: Runtime<State>,
}

impl Harness {
    fn new(size: (f32, f32), bots: Vec<Bot>, sessions: Vec<Session>, reduced_motion: bool) -> Self {
        let (tx, _rx) = mpsc::channel();
        let mut state = State::new("test".to_owned(), tx);
        state.sidebar.tab = Tab::Bots;
        state.online = true;
        state.sidebar.store.projects = vec![Project {
            id: "p1".to_owned(),
            name: "greenhouse".to_owned(),
            ..Default::default()
        }];
        state.sidebar.store.projects_loaded = true;
        state.sidebar.store.workspaces.insert(
            "p1".to_owned(),
            vec![Workspace {
                id: "w1".to_owned(),
                project_id: "p1".to_owned(),
                kind: WorkspaceKind::Primary,
                name: "greenhouse".to_owned(),
                ..Default::default()
            }],
        );
        state.apply(Reply::Bots(Ok(bots)));
        state.apply_overview(Message::Fetched(
            OvWant::Sessions,
            Ok(OvData::Sessions(sessions)),
        ));
        let mut spec = AppSpec::without_init("bot-sessions", size, ui::view);
        spec.poll = Some(ui::poll);
        let mut rt = App::new(spec)
            .init(move || state)
            .headless_runtime(size, Env::new(true, 1.0));
        rt.set_system_reduced_motion(reduced_motion);
        let mut h = Self { rt };
        h.settle();
        h
    }

    fn settle(&mut self) {
        for _ in 0..90 {
            self.rt.frame(1.0 / 60.0);
        }
    }

    fn rect(&self, key: &str) -> Option<[f32; 4]> {
        self.rt
            .presented(key)
            .map(|(r, _)| [r[0], r[1], r[2], r[3]])
            .filter(|r| r[2] > 0.0)
    }

    fn set_sessions(&mut self, sessions: Vec<Session>) {
        self.rt.update(|state, _| {
            state.apply_overview(Message::Fetched(
                OvWant::Sessions,
                Ok(OvData::Sessions(sessions)),
            ));
        });
        self.settle();
    }
}

#[test]
fn running_session_shows_under_folded_bot_animates_and_leaves_when_idle() {
    let mut h = Harness::new(
        WIDE,
        vec![bot("b1", "Gardener", 1)],
        vec![
            session("s-run", "bs-b1", "Water the ferns", "running"),
            session("s-idle", "bs-b1", "Sort the pots", "idle"),
        ],
        false,
    );

    assert!(h.rect("bot-sess-s-run").is_some(), "running shown folded");
    assert!(h.rect("bot-sess-s-idle").is_none(), "idle hidden folded");
    assert!(
        h.rt.animating(),
        "running session row should animate; reasons={:?}",
        h.rt.animating_reasons()
    );

    // Turning idle hides it from the folded list and stops animation.
    h.set_sessions(vec![
        session("s-run", "bs-b1", "Water the ferns", "idle"),
        session("s-idle", "bs-b1", "Sort the pots", "idle"),
    ]);
    assert!(h.rect("bot-sess-s-run").is_none(), "idle leaves folded");
    assert!(
        !h.rt.animating(),
        "no running sessions should stop animating; reasons={:?}",
        h.rt.animating_reasons()
    );
}

#[test]
fn toggle_shows_idle_without_selecting_bot_and_pressing_row_opens_session() {
    let mut h = Harness::new(
        WIDE,
        vec![bot("b1", "Gardener", 1)],
        vec![session("s-idle", "bs-b1", "Sort the pots", "idle")],
        false,
    );

    assert!(h.rect("bot-sess-s-idle").is_none());
    h.rt.click("bot-sessions-toggle-b1");
    h.settle();

    assert_eq!(
        h.rt.state.selected_bot_id(),
        None,
        "toggle must not select bot"
    );
    assert!(h.rect("bot-sess-s-idle").is_some(), "toggle reveals idle");

    h.rt.click("bot-sess-s-idle");
    h.settle();
    assert_eq!(h.rt.state.managed_session_id(), Some("s-idle"));
}

#[test]
fn bot_without_sessions_has_no_list_or_toggle() {
    let h = Harness::new(WIDE, vec![bot("b1", "Gardener", 1)], vec![], false);
    assert!(h.rect("bot-sessions-b1").is_none());
    assert!(h.rect("bot-sessions-toggle-b1").is_none());
    assert!(!h.rt.animating());
}

#[test]
fn reduced_motion_does_not_animate_running_session_and_narrow_menu_does_not_overflow() {
    let mut h = Harness::new(
        NARROW_MENU,
        vec![bot("b1", "Gardener with a very long name", 1)],
        vec![
            session(
                "s-run",
                "bs-b1",
                "Water all the ferns in the greenhouse right now",
                "running",
            ),
            session("s-idle", "bs-b1", "Sort the pots", "idle"),
        ],
        true,
    );
    h.rt.click("menu");
    h.settle();
    assert!(
        !h.rt.animating(),
        "reduced motion must not animate; reasons={:?}",
        h.rt.animating_reasons()
    );
    let row = h.rect("bot-sess-s-run").expect("running row rect");
    assert!(
        row[0] + row[2] <= NARROW_MENU.0 * 0.9 + 0.5,
        "session row overflowed narrow menu: {row:?}"
    );
}

#[test]
fn drag_starting_on_session_row_moves_nothing() {
    let mut h = Harness::new(
        WIDE,
        vec![bot("b1", "Gardener", 1), bot("b2", "Cook", 2)],
        vec![session("s-run", "bs-b1", "Water the ferns", "running")],
        false,
    );

    let b1_before = h.rect("bot-wrap-b1").expect("b1 wrap");
    let b2_before = h.rect("bot-wrap-b2").expect("b2 wrap");
    let sess = h.rect("bot-sess-s-run").expect("session row");

    let start_x = sess[0] + 100.0;
    let start_y = sess[1] + sess[3] / 2.0;
    h.rt.pointer_down(start_x, start_y);
    h.rt.frame(1.0 / 60.0);
    h.rt.pointer_move(start_x, start_y + 120.0);
    h.rt.frame(1.0 / 60.0);
    h.rt.pointer_up(start_x, start_y + 120.0);
    h.settle();

    assert_eq!(h.rt.state.sidebar.drag, None, "drag must not start");
    let b1_after = h.rect("bot-wrap-b1").expect("b1 wrap after");
    let b2_after = h.rect("bot-wrap-b2").expect("b2 wrap after");
    assert!((b1_before[1] - b1_after[1]).abs() < 0.5);
    assert!((b2_before[1] - b2_after[1]).abs() < 0.5);
}

#[test]
fn working_session_title_is_vertically_centred_and_truncates_before_right_edge() {
    let mut h = Harness::new(
        NARROW_MENU,
        vec![bot("b1", "Gardener", 1)],
        vec![session(
            "s-run",
            "bs-b1",
            "Water all the ferns in the greenhouse and prune the climbing roses right now",
            "running",
        )],
        false,
    );

    h.rt.click("menu");
    h.settle();
    let row = h.rect("bot-sess-s-run").expect("running session row");
    let title = h.rect("bot-sess-s-run-title").expect("shimmering title");
    let row_cy = row[1] + row[3] * 0.5;
    let title_cy = title[1] + title[3] * 0.5;
    assert!(
        (title_cy - row_cy).abs() <= 1.0,
        "title vertical centre {title_cy} not within 1 px of row centre {row_cy} (row={row:?}, title={title:?})"
    );
    assert!(
        title[0] + title[2] <= row[0] + row[2] - 8.0 + 0.5,
        "title right edge {} exceeds row right edge minus 8 ({}) (row={row:?}, title={title:?})",
        title[0] + title[2],
        row[0] + row[2] - 8.0
    );
}
