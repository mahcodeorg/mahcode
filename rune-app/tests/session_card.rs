//! The overview card of a session that is not a bot's chat, in Rune's headless runtime, with
//! made-up sessions. Nothing is sent anywhere.

use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};

use mahcode_app::loader;
use mahcode_app::model::overview::api::{self, Want};
use mahcode_app::model::overview::types::Automation;
use mahcode_app::model::overview::worker::{Command, Message};
use mahcode_app::model::rows::RowKind;
use mahcode_app::model::sidebar::types::Project;
use mahcode_app::model::source::Source;
use mahcode_app::ui::automations::LoadStatus;
use mahcode_app::ui::{self, ActivePage, Request, State};
use rune::{App, AppSpec, Env, Key, KeyEvent, Mods, Runtime};
use serde_json::{Value, json};

const WIDE: (f32, f32) = (1500.0, 900.0);
const MEDIUM: (f32, f32) = (1000.0, 800.0);
const PHONE: (f32, f32) = (390.0, 760.0);

fn reply(id: &str, calls: Value) -> Value {
    json!({"id": id, "role": "assistant", "content": "Done.",
           "created_at": "2026-03-01T10:00:00Z", "tool_calls": calls})
}

fn call(id: &str, name: &str, args: Value, result: &str, child: Option<&str>) -> Value {
    json!({"id": id, "tool_name": name, "arguments": args, "result": result,
           "is_error": false, "child_session_id": child})
}

fn edits() -> Value {
    json!([
        {"id": "u1", "role": "user", "content": "Tidy the beds.",
         "created_at": "2026-03-01T10:00:00Z"},
        reply("a1", json!([
            call("c1", "write", json!({"path": "garden/beds.md", "content": "one\ntwo\n"}),
                 "ok", None),
            call("c2", "subagent",
                 json!({"agent": "weeder", "description": "Find the weeds"}), "found", Some("kid")),
        ])),
    ])
}

fn fixtures(name: &str) -> Source {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    std::fs::create_dir_all(&dir).unwrap();
    let write = |file: &str, body: Value| {
        std::fs::write(dir.join(file), body.to_string()).unwrap();
    };
    write(
        "bots.json",
        json!([{"id": "b1", "session_id": "s1", "name": "Gardener", "icon": "avatar:201",
                "status": "idle"}]),
    );
    write("m_s1.json", json!([]));
    for id in ["work", "plain", "other", "kid", "owned"] {
        write(&format!("m_{id}.json"), json!([]));
    }
    write("m_work.json", edits());
    write("m_plain.json", edits());
    write(
        "sessions.json",
        json!([
            {"id": "work", "owner_session_id": "s1", "title": "Water the ferns",
             "status": "completed", "updated_at": "2026-03-01T10:00:00Z"},
            {"id": "plain", "title": "Plan the autumn", "status": "idle",
             "project_id": "p1", "automation_id": "au1",
             "updated_at": "2026-03-01T10:00:00Z"},
            {"id": "other", "title": "Nothing yet", "status": "idle",
             "automation_id": "gone", "updated_at": "2026-03-01T10:00:00Z"},
            {"id": "kid", "parent_session_id": "work", "title": "Weeds", "status": "completed",
             "updated_at": "2026-03-01T10:00:00Z"},
            {"id": "owned", "owner_session_id": "plain", "title": "Order seeds",
             "status": "idle", "updated_at": "2026-03-01T10:00:00Z"}
        ]),
    );
    Source::Fixtures(dir)
}

struct Harness {
    rt: Runtime<State>,
    requests: Receiver<Request>,
    commands: Receiver<Command>,
    source: Source,
}

impl Harness {
    fn new(name: &str, size: (f32, f32)) -> Harness {
        let source = fixtures(name);
        let (send, requests) = mpsc::channel();
        let (command, commands) = mpsc::channel();
        let mut state = State::new(source.name(), send);
        state.overview.connect(command);
        state
            .overview
            .store
            .apply(&Want::Sessions, api::fetch(&source, &Want::Sessions));
        state.retry();
        loader::serve_pending(&mut state, &requests, &source);
        state.sidebar.store.projects = vec![Project {
            id: "p1".into(),
            path: "/home/sam/allotment".into(),
            ..Project::default()
        }];
        state.automations.items = vec![Automation {
            id: "au1".into(),
            name: "Morning round".into(),
            ..Automation::default()
        }];
        let mut spec = AppSpec::without_init("test", size, ui::view);
        spec.poll = Some(ui::poll);
        let rt = App::new(spec)
            .init(move || state)
            .headless_runtime(size, Env::new(true, 1.0));
        let mut harness = Harness {
            rt,
            requests,
            commands,
            source,
        };
        harness.serve();
        harness
    }

    fn settle(&mut self) {
        for _ in 0..90 {
            self.rt.frame(1.0 / 60.0);
        }
    }

    fn serve(&mut self) {
        for _ in 0..5 {
            self.settle();
            for request in self.requests.try_iter().collect::<Vec<_>>() {
                if let Some(reply) = loader::fetch(&self.source, request) {
                    self.rt.update(|state, _| state.apply(reply));
                }
            }
            for command in self.commands.try_iter().collect::<Vec<_>>() {
                if let Command::Fetch(want) = command {
                    let result = api::fetch(&self.source, &want);
                    self.rt.update(|state, _| {
                        state.apply_overview(Message::Fetched(want, result));
                    });
                }
            }
        }
    }

    fn open(&mut self, id: &str) {
        self.rt.update(|state, _| state.open_managed(id));
        self.serve();
    }

    fn click(&mut self, key: &str) {
        assert!(self.shows(key), "{key} is not on screen");
        self.rt.click(key);
        self.serve();
    }

    fn click_at(&mut self, key: &str) {
        let r = self
            .rect(key)
            .unwrap_or_else(|| panic!("{key} is not on screen"));
        let (x, y) = (r[0] + r[2] * 0.5, r[1] + r[3] * 0.5);
        self.rt.pointer_down(x, y);
        self.rt.pointer_up(x, y);
        self.settle();
    }

    fn rect(&self, key: &str) -> Option<[f32; 4]> {
        self.rt
            .presented(key)
            .map(|(r, _)| [r[0], r[1], r[2], r[3]])
            .filter(|r| r[2] > 0.0)
    }

    fn shows(&self, key: &str) -> bool {
        self.rect(key).is_some()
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
            .collect::<Vec<_>>()
            .join(" ")
    }

    fn front(&self) -> Option<String> {
        self.rt.state.chat_id()
    }
}

#[test]
fn a_bots_worker_has_no_bar_and_a_card_that_leads_back_to_the_bot() {
    let mut h = Harness::new("card-worker", WIDE);
    h.open("work");
    assert!(!h.shows("session-head-work"), "the tabs are the bar");
    assert!(!h.shows("overview-b1"), "not the bot's panel");
    h.click("session-card-owner");
    assert_eq!(h.front().as_deref(), Some("s1"));
    assert!(h.shows("overview-b1"));
    assert!(!h.shows("chat-head"));
}

#[test]
fn an_automations_run_names_it_and_a_removed_one_has_no_row() {
    let mut h = Harness::new("card-run", WIDE);
    h.open("other");
    assert!(h.shows("session-card-context"));
    assert!(!h.shows("session-card-run-of"));
    assert!(!h.shows("session-card-owner"));
    assert!(!h.shows("session-card-back"));
    h.open("plain");
    assert!(h.shows("session-card-project"));
    h.click("session-card-run-of");
    assert_eq!(h.rt.state.active_page, ActivePage::Automations);
    assert!(!h.shows("session-card-context"));
}

#[test]
fn changes_list_the_files_and_show_their_diff() {
    let mut h = Harness::new("card-changes", WIDE);
    h.open("plain");
    assert!(!h.shows("session-card-file-garden/beds.md"), "folded");
    h.click("session-card-changes");
    h.click("session-card-file-garden/beds.md");
    assert!(h.shows("file-diff"));
    h.click("file-diff-done");
    assert!(!h.shows("file-diff"));
}

#[test]
fn jumping_to_a_change_opens_its_folded_turn_and_scrolls_there() {
    let mut h = Harness::new("card-jump", WIDE);
    // Many turns after the edit, so it is far above the end.
    let mut long = edits().as_array().cloned().unwrap_or_default();
    for i in 0..15 {
        long.push(
            json!({"id": format!("q{i}"), "role": "user", "content": "More?",
                         "created_at": "2026-03-01T11:00:00Z"}),
        );
        long.push(json!({"id": format!("r{i}"), "role": "assistant",
                         "content": "One.\n\nTwo.\n\nThree.",
                         "created_at": "2026-03-01T11:00:00Z"}));
    }
    if let Source::Fixtures(dir) = &h.source {
        std::fs::write(dir.join("m_plain.json"), Value::Array(long).to_string()).unwrap();
    }
    h.open("plain");
    let edit_row = |s: &State| {
        s.chats["plain"]
            .rows
            .iter()
            .find(|r| matches!(&r.kind, RowKind::Tool { call, .. } if call.id == "c1"))
            .map(|r| r.key.clone())
    };
    assert_eq!(edit_row(&h.rt.state), None, "the turn is folded");
    h.click("session-card-changes");
    h.click("session-card-jump-garden/beds.md");
    let key = edit_row(&h.rt.state).expect("the turn opened");
    let row = h.rect(&key).expect("scrolled to it");
    assert!(row[1] >= 0.0 && row[1] < WIDE.1 / 2.0, "{row:?}");
}

#[test]
fn another_session_never_shows_the_last_ones_numbers() {
    let mut h = Harness::new("card-switch", WIDE);
    h.open("plain");
    h.click("session-card-changes");
    assert!(
        h.rt.state
            .session_card
            .summary("plain")
            .is_some_and(|x| x.edits == 1)
    );
    h.open("other");
    assert!(h.rt.state.session_card.summary("plain").is_none());
    assert!(
        h.rt.state
            .session_card
            .summary("other")
            .is_some_and(|x| x.edits == 0)
    );
    assert!(!h.shows("session-card-file-garden/beds.md"));
}

#[test]
fn a_subagent_row_opens_its_view_only_session() {
    let mut h = Harness::new("card-agents", WIDE);
    h.open("work");
    h.click("session-card-subagents");
    h.click("session-card-agent-c2");
    assert_eq!(
        h.rt.state.child_stack.last().map(|c| c.session_id.as_str()),
        Some("kid")
    );
    assert!(h.shows("subagent-overlay-panel"));
    assert!(h.shows("subagent-overlay-footer"));
    // Reaching a child directly from a tab/menu still shows the view-only page.
    h.open("kid");
    assert_eq!(h.front().as_deref(), Some("kid"));
    assert!(h.shows("session-child-view-only"));
}

#[test]
fn an_owned_session_is_listed_and_leads_back() {
    let mut h = Harness::new("card-owned", WIDE);
    h.open("plain");
    h.click("session-card-session-owned");
    assert_eq!(
        h.rt.state.child_stack.last().map(|c| c.session_id.as_str()),
        Some("owned")
    );
    h.click("subagent-overlay-open-session");
    assert_eq!(h.front().as_deref(), Some("owned"));
    h.click("session-card-back");
    assert_eq!(h.front().as_deref(), Some("plain"));
}

#[test]
fn the_context_row_opens_the_telemetry_panel() {
    let mut h = Harness::new("card-telemetry", WIDE);
    h.open("plain");
    h.click("session-card-context");
    assert!(h.rt.state.telemetry.popover);
    assert!(h.shows("telemetry-popover"));
}

#[test]
fn a_collapsed_card_leaves_a_pill_that_brings_it_back() {
    let mut h = Harness::new("card-collapse", WIDE);
    h.open("plain");
    let wide = h.rect("chat-plain").unwrap();
    h.click("session-card-collapse");
    assert!(!h.shows("session-card-context"));
    let free = h.rect("chat-plain").unwrap();
    assert!(free[2] > wide[2], "the chat takes the room back");
    h.open("other");
    assert!(!h.shows("session-card-context"), "remembered");
    h.click("overview-toggle");
    assert!(h.shows("session-card-context"));
}

#[test]
fn a_medium_window_opens_the_card_over_the_chat_and_escape_closes_it() {
    let mut h = Harness::new("card-medium", MEDIUM);
    h.open("plain");
    assert!(!h.shows("session-card-context"));
    let chat = h.rect("chat-plain").unwrap();
    h.click("overview-toggle");
    assert!(h.shows("session-card-context"));
    assert_eq!(h.rect("chat-plain").unwrap(), chat);
    h.rt.key(KeyEvent {
        key: Key::Escape,
        mods: Mods::default(),
    });
    h.serve();
    assert!(!h.shows("session-card-context"));
}

#[test]
fn a_phone_keeps_the_facts_in_its_bar_and_opens_the_card_as_a_sheet() {
    let mut h = Harness::new("card-phone", PHONE);
    h.open("plain");
    assert!(h.shows("session-head-plain"));
    assert!(h.shows("phone-run-of"));
    h.click("overview-toggle");
    assert!(h.shows("overview-sheet"));
    assert!(h.shows("session-card-changes"));
    assert!(!h.shows("session-card-context"), "the bar has the ring");
    h.click("session-card-changes");
    assert!(
        h.shows("session-card-file-garden/beds.md"),
        "counted once the sheet is up"
    );
    h.click("overview-toggle");
    h.open("work");
    h.click("session-back");
    assert_eq!(h.front().as_deref(), Some("s1"));
}

#[test]
fn a_phone_bots_name_opens_its_overview() {
    let mut h = Harness::new("card-bot-title", PHONE);
    h.rt.update(|state, _| state.open_session("s1"));
    h.serve();
    h.click("phone-open-overview");
    assert!(h.shows("overview-b1"));
}

#[test]
fn the_keyboard_reaches_every_row_and_escape_gives_focus_back() {
    let mut h = Harness::new("card-keyboard", MEDIUM);
    h.open("plain");
    h.click("overview-toggle");
    let mut reached = Vec::new();
    for _ in 0..40 {
        h.rt.key(KeyEvent {
            key: Key::Tab,
            mods: Mods::default(),
        });
        h.settle();
        if let Some(key) = h.rt.presented_focus_key() {
            reached.push(key.to_owned());
        }
    }
    for row in [
        "session-card-context",
        "session-card-run-of",
        "session-card-changes",
        "session-card-subagents",
        "session-card-session-owned",
    ] {
        assert!(reached.iter().any(|k| k == row), "{row}: {reached:?}");
    }
    h.rt.key(KeyEvent {
        key: Key::Escape,
        mods: Mods::default(),
    });
    h.serve();
    assert_eq!(h.rt.presented_focus_key(), Some("overview-toggle"));
}

#[test]
fn a_phone_reads_the_automations_again_for_the_next_session() {
    let mut h = Harness::new("card-phone-next", PHONE);
    h.open("work");
    h.rt.update(|state, _| {
        state.automations.items.clear();
        state.automations.status = Default::default();
    });
    h.open("plain");
    assert_eq!(h.rt.state.automations.status, LoadStatus::Loading);
}

#[test]
fn medium_popover_refresh_is_not_covered_by_the_opener() {
    use mahcode_app::model::overview::api::McpMode;

    let mut h = Harness::new("card-medium-refresh", MEDIUM);
    h.open("plain");
    h.click("overview-toggle");
    assert!(h.shows("session-card-refresh"));
    let _ = h.commands.try_iter().count();
    h.click_at("session-card-refresh");
    assert!(
        h.shows("session-card-refresh"),
        "clicking refresh must not hit the opener and close the popover"
    );
    let refreshed = h.commands.try_iter().any(|c| {
        matches!(
            c,
            Command::Fetch(Want::Mcp { ref session, mode: McpMode::Refresh }) if session == "plain"
        )
    });
    assert!(refreshed, "session-card-refresh should trigger MCP refresh");

    h.serve();
    h.rt.update(|state, _| state.open_session("s1"));
    h.serve();
    assert!(h.shows("overview-refresh"));
    let _ = h.commands.try_iter().count();
    h.click_at("overview-refresh");
    assert!(
        h.shows("overview-refresh"),
        "clicking bot panel refresh must not hit the opener and close the popover"
    );
    let bot_refreshed = h.commands.try_iter().any(|c| {
        matches!(
            c,
            Command::Fetch(Want::Mcp { ref session, mode: McpMode::Refresh }) if session == "s1"
        )
    });
    assert!(bot_refreshed, "overview-refresh should trigger MCP refresh");
}

#[path = "session_card/automations_once.rs"]
mod automations_once;
#[path = "session_card/diffs.rs"]
mod diffs;
#[path = "session_card/overlays.rs"]
mod overlays;
#[path = "session_card/reconnect.rs"]
mod reconnect;
#[path = "session_card/rows.rs"]
mod rows;
#[path = "session_card/subagents.rs"]
mod subagents;
