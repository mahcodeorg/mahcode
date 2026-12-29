//! The left menu's Projects / Bots / Personal tabs in Rune's headless runtime, driven by real
//! pointer and key events over invented projects and bots.

use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};

use mahcode_app::loader;
use mahcode_app::model::sidebar::worker;
use mahcode_app::model::source::Source;
use mahcode_app::ui::sidebar::Tab;
use mahcode_app::ui::{self, Request, State};
use rune::{App, AppSpec, Env, Key, KeyEvent, Mods, Runtime};
use serde_json::{Value, json};

const WIDE: (f32, f32) = (1200.0, 1600.0);

fn fixtures(name: &str, view: Option<&str>) -> Source {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    std::fs::create_dir_all(&dir).unwrap();
    let write = |file: &str, body: Value| {
        std::fs::write(dir.join(file), body.to_string()).unwrap();
    };
    write(
        "bots.json",
        json!([
            {"id": "b1", "session_id": "bs1", "name": "Gardener", "project_id": "p1"},
            {"id": "b2", "session_id": "bs2", "name": "Waterer", "project_id": "p2"},
            {"id": "b3", "session_id": "bs3", "name": "Cook", "kind": "personal",
             "project_id": "own"}
        ]),
    );
    write(
        "projects.json",
        json!([
            {"id": "p1", "name": "greenhouse"},
            {"id": "p2", "name": "seedlings"}
        ]),
    );
    write(
        "workspaces_p1.json",
        json!([{"id": "w1", "project_id": "p1", "kind": "primary", "name": "greenhouse"}]),
    );
    write(
        "workspaces_p2.json",
        json!([{"id": "w2", "project_id": "p2", "kind": "primary", "name": "seedlings"}]),
    );
    write("sessions.json", json!([]));
    write("m_a.json", json!([]));
    let view = view.map(|v| json!(v));
    write(
        "ui-state.json",
        json!({"revision": 1, "bot_order": ["b1", "b2", "b3"],
               "prefs": {"sidebar": {"view": view}}}),
    );
    Source::Fixtures(dir)
}

struct Harness {
    rt: Runtime<State>,
    #[allow(dead_code)]
    requests: Receiver<Request>,
}

impl Harness {
    fn new(name: &str, view: Option<&str>) -> Harness {
        let source = fixtures(name, view);
        let (send, requests) = mpsc::channel();
        let mut state = State::new(source.name(), send);
        state.retry();
        loader::serve_pending(&mut state, &requests, &source);
        worker::fetch_all_sync(&source, |want, result| state.apply_sidebar(&want, result));
        state.sidebar.seed_collapsed();
        let spec = AppSpec::without_init("test", WIDE, ui::view);
        let rt = App::new(spec)
            .init(move || state)
            .headless_runtime(WIDE, Env::new(true, 1.0));
        let mut h = Harness { rt, requests };
        h.settle();
        h
    }

    fn settle(&mut self) {
        for _ in 0..120 {
            self.rt.frame(1.0 / 60.0);
        }
    }

    fn click(&mut self, key: &str) {
        self.rt.click(key);
        self.settle();
    }

    fn press(&mut self, key: Key) {
        self.rt.key(KeyEvent {
            key,
            mods: Mods::default(),
        });
        self.settle();
    }

    fn shows(&self, key: &str) -> bool {
        self.rt.presented(key).is_some_and(|(r, _)| r[3] > 0.0)
    }

    fn rect(&self, key: &str) -> [f32; 4] {
        self.rt
            .presented(key)
            .unwrap_or_else(|| panic!("missing {key}"))
            .0
    }

    fn text(&self, key: &str) -> String {
        let all = self.rt.elements();
        let el = all
            .iter()
            .find(|e| e.key.as_deref() == Some(key))
            .unwrap_or_else(|| panic!("missing {key}"));
        if let Some(text) = el.text.clone().filter(|t| !t.is_empty()) {
            return text;
        }
        let prefix = format!("{}/", el.path);
        all.iter()
            .filter(|e| e.path.starts_with(&prefix))
            .filter_map(|e| e.text.as_deref().or(e.label.as_deref()))
            .find(|t| !t.is_empty())
            .unwrap_or_default()
            .to_owned()
    }

    fn middle(&self, key: &str) -> (f32, f32) {
        let r = self.rect(key);
        (r[0] + 120.0, r[1] + r[3] / 2.0)
    }

    fn drag_down(&mut self, from: &str, to: &str) {
        let (x, y0) = self.middle(from);
        let (_, y1) = self.middle(to);
        self.rt.pointer_move(x, y0);
        self.rt.pointer_down(x, y0);
        for step in 1..=8 {
            let y = y0 + (y1 + 30.0 - y0) * step as f32 / 8.0;
            self.rt.pointer_move(x, y);
            self.settle();
        }
        self.rt.pointer_up(x, y1 + 30.0);
        self.settle();
    }
}

fn position(order: &[String], id: &str) -> usize {
    order
        .iter()
        .position(|b| b == id)
        .unwrap_or_else(|| panic!("missing {id} in {order:?}"))
}

#[test]
fn the_saved_view_bots_opens_on_the_bots_tab() {
    let h = Harness::new("sidebar_tabs_seed_bots", Some("bots"));
    assert_eq!(h.rt.state.sidebar.tab, Tab::Bots);
    assert!(h.shows("bot-b1") && h.shows("bot-b2"));
    assert!(!h.shows("bot-b3"));
    assert!(!h.shows("project:p1"));

    let h = Harness::new("sidebar_tabs_seed_personal", Some("personal"));
    assert_eq!(h.rt.state.sidebar.tab, Tab::Personal);
    assert!(h.shows("bot-b3"));
    assert!(!h.shows("bot-b1"));

    let h = Harness::new("sidebar_tabs_seed_projects", None);
    assert_eq!(h.rt.state.sidebar.tab, Tab::Projects);
    assert!(h.shows("project:p1"));
    assert!(!h.shows("bot-b3"));
}

#[test]
fn pressing_each_tab_shows_the_right_bots_and_hides_the_others() {
    let mut h = Harness::new("sidebar_tabs_press", None);
    assert!(h.shows("project:p1") && h.shows("bot-b1"));
    assert!(!h.shows("bot-b3"));

    h.click("sidebar-tab-bots");
    assert_eq!(h.rt.state.sidebar.tab, Tab::Bots);
    assert!(h.shows("bot-b1") && h.shows("bot-b2"));
    assert!(!h.shows("bot-b3"));
    assert!(!h.shows("project:p1"));

    h.click("sidebar-tab-personal");
    assert_eq!(h.rt.state.sidebar.tab, Tab::Personal);
    assert!(h.shows("bot-b3"));
    assert!(!h.shows("bot-b1") && !h.shows("bot-b2"));
    assert!(!h.shows("project:p1"));

    h.click("sidebar-tab-projects");
    assert_eq!(h.rt.state.sidebar.tab, Tab::Projects);
    assert!(h.shows("project:p1"));
    assert!(!h.shows("bot-b3"));
}

#[test]
fn the_project_chip_shows_only_on_the_bots_tab() {
    let mut h = Harness::new("sidebar_tabs_chip", None);
    assert!(!h.shows("bot-b1-project"));
    h.click("sidebar-tab-bots");
    let chip = h.rect("bot-b1-project");
    let row = h.rect("bot-b1");
    assert!(chip[2] > 0.0 && chip[0] >= row[0] && chip[0] + chip[2] <= row[0] + row[2] + 0.01);
    assert_eq!(h.text("bot-b1-project"), "greenhouse");
    h.click("sidebar-tab-projects");
    assert!(!h.shows("bot-b1-project"));
}

#[test]
fn moving_a_bot_on_the_bots_tab_crosses_projects_but_on_projects_it_does_not() {
    let mut h = Harness::new("sidebar_tabs_drag", Some("bots"));
    // b1 and b2 are in different projects; drag b1 down past b2.
    h.drag_down("bot-wrap-b1", "bot-wrap-b2");
    let order = h.rt.state.displayed_bot_order();
    assert!(
        position(&order, "b2") < position(&order, "b1"),
        "order {order:?}"
    );

    // On the Projects tab, b1 cannot cross into another project's list.
    let mut h = Harness::new("sidebar_tabs_drag_projects", None);
    h.drag_down("bot-wrap-b1", "bot-wrap-b2");
    assert!(
        h.rt.state.pending_moves.is_empty(),
        "{:?}",
        h.rt.state.pending_moves
    );
    let order = h.rt.state.displayed_bot_order();
    assert!(
        position(&order, "b1") < position(&order, "b2"),
        "order {order:?}"
    );
}

#[test]
fn the_dot_shows_on_the_inactive_tab_only() {
    let mut h = Harness::new("sidebar_tabs_dot", Some("bots"));
    assert!(!h.shows("sidebar-tab-bots-dot"));
    h.rt.update(|s, _| s.bots[0].unread = true);
    h.settle();
    // Bots is active, so no dot there; Projects never has one.
    assert!(!h.shows("sidebar-tab-bots-dot"));
    assert!(!h.shows("sidebar-tab-projects-dot"));
    h.click("sidebar-tab-projects");
    assert!(h.shows("sidebar-tab-bots-dot"));
    // Switching back hides it again.
    h.click("sidebar-tab-bots");
    assert!(!h.shows("sidebar-tab-bots-dot"));
}

#[test]
fn right_arrow_moves_to_the_next_tab_and_focuses_it() {
    let mut h = Harness::new("sidebar_tabs_keys", None);
    h.rt.update(|_, tx| tx.focus("sidebar-tab-projects", true));
    h.settle();
    h.press(Key::Right);
    assert_eq!(h.rt.state.sidebar.tab, Tab::Bots);
    assert_eq!(h.rt.presented_focus_key(), Some("sidebar-tab-bots"));
    h.press(Key::Right);
    assert_eq!(h.rt.state.sidebar.tab, Tab::Personal);
    assert_eq!(h.rt.presented_focus_key(), Some("sidebar-tab-personal"));
    // Wraps round to the first.
    h.press(Key::Right);
    assert_eq!(h.rt.state.sidebar.tab, Tab::Projects);
    assert_eq!(h.rt.presented_focus_key(), Some("sidebar-tab-projects"));
    h.press(Key::Left);
    assert_eq!(h.rt.state.sidebar.tab, Tab::Personal);
    assert_eq!(h.rt.presented_focus_key(), Some("sidebar-tab-personal"));
}

fn center_y(r: [f32; 4]) -> f32 {
    r[1] + r[3] / 2.0
}

#[test]
fn tab_labels_and_the_bots_dot_are_vertically_centred() {
    for (name, view, active) in [
        (
            "sidebar_tabs_center_projects",
            None,
            "sidebar-tab-projects",
        ),
        ("sidebar_tabs_center_bots", Some("bots"), "sidebar-tab-bots"),
        (
            "sidebar_tabs_center_personal",
            Some("personal"),
            "sidebar-tab-personal",
        ),
    ] {
        let mut h = Harness::new(name, view);
        // An unread bot in another tab makes the Bots dots visible while Bots is inactive.
        h.rt.update(|s, _| s.bots[0].unread = true);
        h.settle();
        for key in [
            "sidebar-tab-projects",
            "sidebar-tab-bots",
            "sidebar-tab-personal",
        ] {
            let tab = h.rect(key);
            let label = h.rect(&format!("{key}-label"));
            assert!(
                (center_y(label) - center_y(tab)).abs() <= 1.5,
                "{key}: label centre {} vs tab centre {}",
                center_y(label),
                center_y(tab)
            );
        }
        if active != "sidebar-tab-bots" {
            let tab = h.rect("sidebar-tab-bots");
            let dot = h.rect("sidebar-tab-bots-dot");
            assert!(
                (center_y(dot) - center_y(tab)).abs() <= 1.5,
                "bots dot centre {} vs tab centre {}",
                center_y(dot),
                center_y(tab)
            );
        }
    }
}
