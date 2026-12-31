//! The projects sidebar in Rune's headless runtime, driven by real pointer and key events over
//! invented projects, bots and sessions.

use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};

use mahcode_app::loader;
use mahcode_app::model::sidebar::api::Want;
use mahcode_app::model::sidebar::worker::{self, Command};
use mahcode_app::model::socket::Incoming;
use mahcode_app::model::source::Source;
use mahcode_app::model::wire::{Event, ServerMessage, WorkspaceRef};
use mahcode_app::ui::kit::{self, BotNotice, BotRowData, GaugeTone, Theme, avatar};
use mahcode_app::ui::{self, Request, State};
use rune::{App, AppSpec, Cx, El, Env, Key, KeyEvent, Mods, Runtime, col};
use serde_json::{Value, json};

const WIDE: (f32, f32) = (1200.0, 1600.0);
const PHONE: (f32, f32) = (360.0, 1600.0);

fn fixtures(name: &str) -> Source {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    std::fs::create_dir_all(&dir).unwrap();
    let write = |file: &str, body: Value| {
        std::fs::write(dir.join(file), body.to_string()).unwrap();
    };
    write(
        "bots.json",
        json!([
            {"id": "b1", "session_id": "bs1", "name": "Gardener", "project_id": "p1"},
            {"id": "b2", "session_id": "bs2", "name": "Cook", "kind": "personal",
             "project_id": "own"}
        ]),
    );
    write(
        "projects.json",
        json!([
            {"id": "p1", "name": "greenhouse"},
            {"id": "p2", "name": "seedlings", "parent_project_id": "p1"}
        ]),
    );
    write(
        "workspaces_p1.json",
        json!([
            {"id": "w1", "project_id": "p1", "kind": "primary", "name": "greenhouse"},
            {"id": "w2", "project_id": "p1", "kind": "managed", "name": "new-beds"}
        ]),
    );
    write(
        "workspaces_p2.json",
        json!([{"id": "w3", "project_id": "p2", "kind": "primary", "name": "seedlings"}]),
    );
    let session = |id: &str, ws: &str, more: Value| {
        let mut s = json!({
            "id": id, "workspace_id": ws, "project_id": "p1", "title": format!("Task {id}"),
            "status": "idle", "created_at": format!("2026-03-0{}T10:00:00Z", id.len()),
            "updated_at": "2026-03-01T10:00:00Z"
        });
        for (k, v) in more.as_object().unwrap() {
            s[k] = v.clone();
        }
        s
    };
    write(
        "sessions.json",
        json!([
            session("a", "w1", json!({})),
            session("bb", "w1", json!({})),
            session("ccc", "w1", json!({})),
            // Oldest, so past the first three, but it waits for the person.
            session(
                "asks",
                "w1",
                json!({"created_at": "2026-01-01T00:00:00Z",
                                          "attention": "question"})
            ),
            session("old", "w1", json!({"created_at": "2026-01-02T00:00:00Z"})),
            session("secret", "w2", json!({"private": true})),
            session("child", "w1", json!({"parent_session_id": "a"})),
            session("worker", "w1", json!({"owner_session_id": "bs1"})),
            session("sown", "w3", json!({"project_id": "p2"})),
        ]),
    );
    write("m_a.json", json!([]));
    Source::Fixtures(dir)
}

struct Harness {
    rt: Runtime<State>,
    requests: Receiver<Request>,
    reads: Receiver<Command>,
    source: Source,
}

impl Harness {
    fn new(name: &str, size: (f32, f32)) -> Harness {
        let source = fixtures(name);
        let (send, requests) = mpsc::channel();
        let mut state = State::new(source.name(), send);
        state.retry();
        loader::serve_pending(&mut state, &requests, &source);
        worker::fetch_all_sync(&source, |want, result| state.apply_sidebar(&want, result));
        state.sidebar.seed_collapsed();
        let (command, reads) = mpsc::channel();
        state.sidebar.connect(command);
        let mut spec = AppSpec::without_init("test", size, ui::view);
        spec.poll = Some(ui::poll);
        let rt = App::new(spec)
            .init(move || state)
            .headless_runtime(size, Env::new(true, 1.0));
        let mut harness = Harness {
            rt,
            requests,
            reads,
            source,
        };
        harness.settle();
        harness
    }

    fn settle(&mut self) {
        for _ in 0..120 {
            self.rt.frame(1.0 / 60.0);
        }
    }

    /// Clicks with the pointer, then answers what the view asked for.
    fn click(&mut self, key: &str) {
        self.rt.click(key);
        self.settle();
    }

    /// The sessions whose messages were asked for.
    fn serve(&mut self) -> Vec<String> {
        let mut read = Vec::new();
        for request in self.requests.try_iter().collect::<Vec<_>>() {
            if let Request::Messages { session_id, .. } = &request {
                read.push(session_id.clone());
            }
            if let Some(reply) = loader::fetch(&self.source, request) {
                self.rt.update(|state, _| state.apply(reply));
            }
        }
        self.settle();
        read
    }

    /// The height of an element on screen, zero when it is not there.
    fn height(&self, key: &str) -> f32 {
        self.rt.presented(key).map_or(0.0, |(r, _)| r[3])
    }

    /// Left, top, width and height of an element on screen.
    fn rect(&self, key: &str) -> [f32; 4] {
        self.rt
            .presented(key)
            .unwrap_or_else(|| panic!("missing {key}"))
            .0
    }

    fn shows(&self, key: &str) -> bool {
        self.height(key) > 0.0
    }

    fn press(&mut self, key: Key) {
        self.rt.key(KeyEvent {
            key,
            mods: Mods::default(),
        });
        self.settle();
    }

    /// Tabs until `key` has the keyboard.
    fn tab_to(&mut self, key: &str) {
        for _ in 0..80 {
            self.press(Key::Tab);
            let focused = self.rt.presented_focus_key().map(str::to_owned);
            if focused.is_some_and(|f| f.ends_with(key)) {
                return;
            }
        }
        panic!("the keyboard never reached {key}");
    }
}

#[test]
fn a_click_on_a_heading_folds_the_card_and_another_unfolds_it() {
    let mut h = Harness::new("sidebar-fold", WIDE);
    let open = h.height("project:p1");
    h.click("project:p1-head");
    assert!(h.rt.state.sidebar.collapsed.contains("project:p1"));
    assert!(h.height("project:p1") < open / 3.0);
    h.click("project:p1-head");
    assert_eq!(h.height("project:p1"), open);

    // The personal bot now lives on its own tab.
    assert!(!h.shows("bot-b2"));
    h.rt.update(|s, _| {
        s.set_sidebar_tab(mahcode_app::ui::sidebar::Tab::Personal);
    });
    h.settle();
    assert!(h.height("bot-b2") > 0.0);
}

#[test]
fn the_keyboard_folds_and_selects_too() {
    let mut h = Harness::new("sidebar-keys", WIDE);
    h.tab_to("project:p1-head");
    h.press(Key::Enter);
    assert!(h.rt.state.sidebar.collapsed.contains("project:p1"));
    // Space presses as Return does.
    h.press(Key::Text(" ".into()));
    assert!(!h.rt.state.sidebar.collapsed.contains("project:p1"));
    h.tab_to("bot-b1");
    h.press(Key::Enter);
    assert_eq!(h.rt.state.selected_bot_id(), Some("b1"));
    h.tab_to("sess-a");
    h.press(Key::Enter);
    assert_eq!(h.rt.state.managed_session_id(), Some("a"));
}

#[test]
fn clicks_open_bots_sessions_and_worktrees() {
    let mut h = Harness::new("sidebar-open", WIDE);
    h.click("bot-b1");
    assert_eq!(h.rt.state.selected_bot_id(), Some("b1"));
    assert!(h.shows("bot-chat"));
    assert_eq!(h.serve(), ["bs1"]);

    // A session the bot does not run leaves the bot.
    h.click("sess-a");
    assert_eq!(h.rt.state.selected_bot_id(), None);
    assert_eq!(h.rt.state.chat_id().as_deref(), Some("a"));
    assert!(h.shows("overview-toggle"), "its card is one press away");
    assert!(!h.shows("bot-chat"));
    assert!(!h.shows("session-head-a"), "no bar beside the tabs");
    assert_eq!(h.serve(), ["a"]);

    // A worktree opens its session; a private one is never asked for.
    h.click("wt-w2");
    assert_eq!(h.rt.state.managed_session_id(), Some("secret"));
    assert!(h.shows("overview-toggle"), "its card is one press away");
    assert!(h.serve().is_empty());
    assert_eq!(h.rt.state.own_session_id(), None);
}

#[test]
fn a_phone_opens_a_session_and_comes_back() {
    let mut h = Harness::new("sidebar-phone", PHONE);
    h.click("menu");
    h.click("sess-a");
    assert!(h.shows("session-head-a"));
    assert!(!h.shows("project:p1"), "the menu shut behind the pick");
    h.click("menu");
    assert!(h.shows("project:p1"));
    assert_eq!(
        h.rt.state.managed_session_id(),
        Some("a"),
        "the chat stays under the menu"
    );
}

#[test]
fn the_list_follows_the_web() {
    let mut h = Harness::new("sidebar-rules", WIDE);
    // Subagents and a bot's hidden sessions are not listed.
    assert!(!h.shows("sess-child"));
    assert!(!h.shows("sess-worker"));
    // Three, and whatever waits for the person.
    assert!(h.shows("sess-asks"));
    assert!(!h.shows("sess-old"));
    h.click("more-w1");
    assert!(h.shows("sess-old"));
    h.click("more-w1");
    assert!(!h.shows("sess-old"));
    // A workspace of its own and a sub-project.
    assert!(h.shows("wt-w2"));
    assert!(h.shows("project:p2"));
    assert!(h.shows("sess-sown"));
    // A folded Bots section keeps the faces.
    let row = h.height("bot-b1");
    h.click("bots:p1-head");
    assert!(h.height("bot-b1") < row);
    h.click("bot-b1");
    assert_eq!(h.rt.state.selected_bot_id(), Some("b1"));
}

#[test]
fn live_events_ask_for_what_changed() {
    let mut h = Harness::new("sidebar-live", WIDE);
    let event = |e: Event| Incoming::Messages(vec![ServerMessage::Event(e)]);
    let asked = |h: &Harness| -> Vec<Want> {
        h.reads
            .try_iter()
            .filter_map(|c| match c {
                Command::Fetch(want) => Some(want),
                _ => None,
            })
            .collect()
    };
    asked(&h);
    h.rt.update(|s, _| {
        s.live(event(Event::WorkspaceUpdated {
            workspace: WorkspaceRef {
                project_id: "p2".into(),
            },
        }));
    });
    assert_eq!(asked(&h), [Want::Workspaces("p2".into())]);
    h.rt.update(|s, _| {
        s.live(event(Event::UiStateChanged {
            revision: None,
            state: None,
        }))
    });
    assert_eq!(asked(&h), [Want::UiState]);
    h.rt.update(|s, _| {
        s.live(event(Event::SessionStatusChanged {
            session_id: "a".into(),
            status: "running".into(),
        }));
    });
    assert_eq!(asked(&h), [Want::Sessions]);
}

#[test]
fn a_bot_row_has_a_52px_avatar_tile() {
    let h = Harness::new("sidebar-avatar-tile", WIDE);
    let tile = h.rect("bot-b1-avatar");
    assert!((tile[2] - 52.0).abs() < 0.01, "tile width {}", tile[2]);
    assert!((tile[3] - 52.0).abs() < 0.01, "tile height {}", tile[3]);
    let text = h.rect("bot-b1-text");
    let row = h.rect("bot-b1");
    let tile_mid = tile[1] + tile[3] / 2.0;
    let text_mid = text[1] + text[3] / 2.0;
    assert!(
        (text_mid - tile_mid).abs() <= 1.0,
        "text centre {text_mid} vs avatar centre {tile_mid}"
    );
    assert!(
        text[1] >= row[1],
        "text top {} above row top {}",
        text[1],
        row[1]
    );
    assert!(
        text[1] + text[3] <= row[1] + row[3],
        "text bottom {} below row bottom {}",
        text[1] + text[3],
        row[1] + row[3]
    );
}

#[test]
fn a_long_bot_name_truncates_and_the_project_chip_stays_inside_the_row() {
    let long_name = "A bot with a remarkably long name that cannot fit beside its project chip";
    fn view(theme: &Theme, _: &mut Cx<Theme>) -> El {
        col().w(320.0).px(16.0).py(16.0).child(kit::bot_row(
            theme,
            "chip-row",
            BotRowData {
                face: avatar::Face {
                    name: "Long",
                    icon: "avatar:200",
                    color: "purple",
                    mood: avatar::Mood::Idle,
                    lively: false,
                },
                name: "A bot with a remarkably long name that cannot fit beside its project chip",
                project: Some("Garden"),
                status: Some(("Waiting", theme.accent)),
                role: Some("Waters the ferns"),
                gauge_ratio: None,
                gauge_label: "—",
                gauge_tone: GaugeTone::Ok,
                model: None,
                counts: "",
                ago: "1m ago",
                notice: BotNotice::None,
                selected: false,
                menu_room: false,
                sessions_room: false,
            },
            |_: &mut ()| {},
        ))
    }
    let mut rt = App::new(AppSpec::without_init("chip-row", (320.0, 160.0), view))
        .init(move || Theme::new(true))
        .headless_runtime((320.0, 160.0), Env::new(true, 1.0));
    rt.frame(0.0);
    let name = rt.presented("chip-row-name").expect("name").0;
    let chip = rt.presented("chip-row-project").expect("project chip").0;
    let row = rt.presented("chip-row").expect("row").0;
    let status = rt.presented("chip-row-status").expect("status").0;
    let shown = rt
        .element_details("chip-row-name")
        .and_then(|d| d.displayed_text().map(str::to_owned))
        .expect("displayed name");
    assert!(
        shown.len() < long_name.len(),
        "name was not truncated: {shown}"
    );
    assert!(shown.ends_with('…') || shown.ends_with("..."));
    assert!(chip[2] <= 96.0 + 0.01, "chip wider than cap: {}", chip[2]);
    assert!(chip[0] >= row[0] && chip[0] + chip[2] <= row[0] + row[2] + 0.01);
    assert!(name[0] >= row[0] && name[0] + name[2] <= row[0] + row[2] + 0.01);
    assert!(name[0] + name[2] <= chip[0], "name runs under the chip");
    assert!(
        chip[0] + chip[2] <= status[0] + 0.01,
        "chip runs under the status"
    );
    let facts = rt.presented("chip-row-facts").expect("facts").0;
    let avatar = rt.presented("chip-row-avatar").expect("avatar").0;
    assert!(
        facts[1] + facts[3] <= row[1] + row[3] + 0.01,
        "facts bottom {} runs past row bottom {}",
        facts[1] + facts[3],
        row[1] + row[3]
    );
    let text_mid = (name[1] + facts[1] + facts[3]) / 2.0;
    let avatar_mid = avatar[1] + avatar[3] / 2.0;
    assert!(
        (text_mid - avatar_mid).abs() <= 2.0,
        "text middle {text_mid} vs avatar middle {avatar_mid}"
    );
}

#[test]
fn an_unread_bot_badge_is_28px_and_sits_right_of_the_status() {
    let mut h = Harness::new("sidebar-unread-badge", WIDE);
    h.rt.update(|s, _| {
        s.bots[0].unread = true;
        s.bots[0].status = "idle".into();
    });
    h.settle();
    let badge = h.rect("bot-b1-badge");
    assert!((badge[2] - 28.0).abs() < 0.01, "badge width {}", badge[2]);
    assert!((badge[3] - 28.0).abs() < 0.01, "badge height {}", badge[3]);
    let status = h.rect("bot-b1-status");
    assert!(
        badge[0] >= status[0] + status[2] - 0.01,
        "badge {badge:?} is not right of status {status:?}"
    );
}

#[test]
fn a_hovered_unread_bot_keeps_the_menu_button_off_its_badge() {
    let mut h = Harness::new("sidebar-badge-menu", WIDE);
    h.rt.update(|s, _| {
        s.bots[0].unread = true;
        s.bots[0].status = "idle".into();
        s.sidebar.hovered_bot = Some("b1".into());
    });
    h.settle();
    let badge = h.rect("bot-b1-badge");
    let menu = h.rect("bot-menu-b1");
    assert!(
        badge[0] + badge[2] <= menu[0] + 0.01,
        "badge {badge:?} runs under the menu button {menu:?}"
    );
}
