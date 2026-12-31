//! Prompt history, draft page, worker/child sessions, and persistence tests.

use std::path::PathBuf;
use std::sync::{OnceLock, mpsc};
use std::time::{Duration, Instant};

use mahcode_app::connection::{self, StartOptions, Updater};
use mahcode_app::model::api::Client;
use mahcode_app::model::prompt_history;
use mahcode_app::model::servers::{self, Server, ServerList};
use mahcode_app::model::source::Source;
use mahcode_app::model::store;
use mahcode_app::ui::{self, State, SwitchOutcome};
use rune::{App, AppSpec, Env, Ime, Key, KeyEvent, Mods, Runtime};

use super::support::{FixtureServer, Harness};

type UpdateFn = Box<dyn FnOnce(&mut State, Option<&mut rune::Tx>) + Send>;

fn isolated_state_dir() -> &'static PathBuf {
    static DIR: OnceLock<PathBuf> = OnceLock::new();
    DIR.get_or_init(|| {
        let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
            .join("composer_history_state")
            .join(uuid::Uuid::new_v4().to_string());
        std::fs::create_dir_all(dir.join("mahcode-app")).unwrap();
        // SAFETY: initialized once per test binary before any store::path calls.
        unsafe { std::env::set_var("XDG_STATE_HOME", &dir) };
        dir
    })
}

fn history_path_for(url: &str) -> PathBuf {
    let _ = isolated_state_dir();
    prompt_history::history_path(&store::path(url).unwrap())
}

fn server_entry(id: &str, name: &str, url: &str) -> Server {
    Server {
        id: id.into(),
        name: name.into(),
        base_url: url.into(),
        has_token: false,
        remember_token: false,
        extra: Default::default(),
    }
}

struct SwitchHarness {
    rt: Runtime<State>,
    upd_rx: mpsc::Receiver<UpdateFn>,
}

impl SwitchHarness {
    fn start(servers: Vec<Server>, selected: &str) -> Self {
        let state_root = isolated_state_dir();
        let servers_path = state_root
            .join("mahcode-app")
            .join(format!("servers-{}.json", uuid::Uuid::new_v4()));
        let list = ServerList {
            selected: Some(selected.to_owned()),
            servers,
            ..Default::default()
        };
        servers::save(&servers_path, &list).unwrap();

        let (unused_tx, _unused_rx) = mpsc::channel();
        let (upd_tx, upd_rx) = mpsc::channel::<UpdateFn>();
        let updater = Updater::from_fn(move |f| {
            let _ = upd_tx.send(f);
        });

        let active = list
            .servers
            .iter()
            .find(|s| s.id == selected)
            .cloned()
            .unwrap();
        let mut state = State::new(active.name.clone(), unused_tx);
        state.persist_in_headless = true;
        state.servers = list;
        state.servers_path = Some(servers_path);
        state.active_server_id = Some(selected.to_owned());
        state.updater = Some(updater.clone());
        state.connection = Some(connection::start_with_updater(
            updater,
            &mut state,
            Source::Daemon(Client::new(&active.base_url)),
            Some(&active),
            0,
            StartOptions {
                headless: true,
                ..Default::default()
            },
        ));

        let mut spec = AppSpec::without_init("test", (1200.0, 900.0), ui::view);
        spec.poll = Some(ui::poll);
        let mut rt = App::new(spec)
            .init(move || state)
            .headless_runtime((1200.0, 900.0), Env::new(true, 1.0));
        rt.frame(1.0 / 60.0);

        let mut this = Self { rt, upd_rx };
        this.drain_until(|s| s.bots.iter().any(|b| b.id == "b1"));
        this.select_b1();
        this
    }

    fn drain_until(&mut self, mut done: impl FnMut(&State) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(5);
        while !done(&self.rt.state) {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                panic!("timed out waiting for expected state");
            }
            match self
                .upd_rx
                .recv_timeout(left.min(Duration::from_millis(20)))
            {
                Ok(f) => self.rt.update(|s, tx| f(s, Some(tx))),
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => panic!("updater disconnected"),
            }
        }
        self.settle();
    }

    fn settle(&mut self) {
        for _ in 0..10 {
            self.rt.frame(1.0 / 60.0);
        }
    }

    fn select_b1(&mut self) {
        self.rt.update(|s, _| s.select("b1"));
        self.settle();
        if let Some((r, _)) = self.rt.presented("draft") {
            let cx = r[0] + 20.0;
            let cy = r[1] + 15.0;
            self.rt.pointer_move(cx, cy);
            self.rt.pointer_down(cx, cy);
            self.rt.pointer_up(cx, cy);
            self.settle();
        }
    }

    fn send_prompt(&mut self, text: &str) {
        self.rt.ime(Ime::Commit(text.to_owned()));
        self.settle();
        self.rt.key(KeyEvent {
            key: Key::Enter,
            mods: Mods::default(),
        });
        self.settle();
    }

    fn press_up(&mut self) {
        self.rt.key(KeyEvent {
            key: Key::Up,
            mods: Mods::default(),
        });
        self.settle();
    }
}

fn wait_for_history_file(path: &std::path::Path, expected: &[&str]) {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let store = prompt_history::load_file(path);
        let got: Vec<&str> = store
            .get("s1")
            .map(|v| v.iter().map(String::as_str).collect())
            .unwrap_or_default();
        if got == expected {
            return;
        }
        if Instant::now() >= deadline {
            panic!(
                "timed out waiting for history {expected:?} in {}, got {got:?}",
                path.display()
            );
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn prompt_history_rewinds_and_restores_unsent_draft() {
    let mut h = Harness::new(1200.0, 900.0);
    h.focus_draft();

    h.type_text("first");
    h.press(Key::Enter);
    h.type_text("second");
    h.press(Key::Enter);

    h.type_text("wip");
    h.rt.update(|s, _| s.draft.set_caret(0));
    h.press(Key::Up);
    assert_eq!(h.rt.state.draft.text, "second");
    h.press(Key::Up);
    assert_eq!(h.rt.state.draft.text, "first");
    h.press(Key::Down);
    assert_eq!(h.rt.state.draft.text, "second");
    h.press(Key::Down);
    assert_eq!(h.rt.state.draft.text, "wip");
}

#[test]
fn prompt_history_persists_across_restart() {
    let srv = FixtureServer::start();
    let hist_path = history_path_for(&srv.addr);

    {
        let mut h = SwitchHarness::start(vec![server_entry("a", "Server A", &srv.addr)], "a");
        h.send_prompt("remembered prompt");
        wait_for_history_file(&hist_path, &["remembered prompt"]);
        h.rt.update(|s, _| {
            s.connection.take();
        });
    }

    let mut h2 = SwitchHarness::start(vec![server_entry("a", "Server A", &srv.addr)], "a");
    h2.press_up();
    assert_eq!(h2.rt.state.draft.text, "remembered prompt");
    h2.rt.update(|s, _| {
        s.connection.take();
    });
}

#[test]
fn prompt_history_isolated_across_server_switch() {
    let srv_a = FixtureServer::start();
    let srv_b = FixtureServer::start();
    let hist_a = history_path_for(&srv_a.addr);

    let mut h = SwitchHarness::start(
        vec![
            server_entry("a", "Server A", &srv_a.addr),
            server_entry("b", "Server B", &srv_b.addr),
        ],
        "a",
    );
    h.send_prompt("only on A");
    wait_for_history_file(&hist_a, &["only on A"]);

    let mut outcome = None;
    h.rt.update(|s, _| {
        outcome = Some(s.switch_server_anyway("b"));
    });
    assert_eq!(outcome, Some(SwitchOutcome::Switched));
    h.drain_until(|s| s.generation == 1 && s.bots.iter().any(|b| b.id == "b1"));
    h.select_b1();

    h.press_up();
    assert_eq!(h.rt.state.draft.text, "");

    h.rt.update(|s, _| {
        outcome = Some(s.switch_server_anyway("a"));
    });
    assert_eq!(outcome, Some(SwitchOutcome::Switched));
    h.drain_until(|s| s.generation == 2 && s.bots.iter().any(|b| b.id == "b1"));
    h.select_b1();

    h.press_up();
    assert_eq!(h.rt.state.draft.text, "only on A");
    h.rt.update(|s, _| {
        s.connection.take();
    });
}

#[test]
fn prompt_history_survives_reconnect_and_appends_next_prompt() {
    let srv = FixtureServer::start();
    let hist_path = history_path_for(&srv.addr);

    let mut h = SwitchHarness::start(vec![server_entry("a", "Server A", &srv.addr)], "a");
    h.send_prompt("old prompt");
    wait_for_history_file(&hist_path, &["old prompt"]);

    let mut reconnected = false;
    h.rt.update(|s, _| {
        reconnected = s.reconnect();
    });
    assert!(reconnected);
    h.drain_until(|s| s.generation == 1 && s.bots.iter().any(|b| b.id == "b1"));
    h.select_b1();

    // History is still in memory after reconnect.
    h.press_up();
    assert_eq!(h.rt.state.draft.text, "old prompt");
    h.rt.update(|s, _| s.draft.clear());
    h.settle();

    // Sending another prompt appends rather than overwriting the file with only the new one.
    h.send_prompt("new prompt");
    wait_for_history_file(&hist_path, &["old prompt", "new prompt"]);
    h.rt.update(|s, _| {
        s.connection.take();
    });
}

#[test]
fn prompt_sent_immediately_before_switch_reaches_disk() {
    let srv_a = FixtureServer::start();
    let srv_b = FixtureServer::start();
    let hist_a = history_path_for(&srv_a.addr);

    // Keep the loader thread busy in fetch(/api/skills) so queued Request::SaveHistory
    // cannot be processed before switch_server_anyway calls stop_saving().
    *srv_a.delay_skills_ms.lock().unwrap() = 200;

    let mut h = SwitchHarness::start(
        vec![
            server_entry("a", "Server A", &srv_a.addr),
            server_entry("b", "Server B", &srv_b.addr),
        ],
        "a",
    );

    // Trigger `@` so the loader thread blocks inside fetch(/api/skills) for 200ms,
    // ensuring queued Request::SaveHistory cannot run before stop_saving().
    h.rt.ime(Ime::Commit("@".to_owned()));
    h.rt.frame(1.0 / 60.0);
    let deadline = Instant::now() + Duration::from_secs(2);
    while !srv_a.recorded().iter().any(|r| r.contains("/api/skills")) {
        assert!(Instant::now() < deadline, "loader never hit /api/skills");
        std::thread::sleep(Duration::from_millis(5));
    }

    h.rt.update(|s, tx| {
        s.draft = rune::TextEdit::new("last second prompt".to_owned());
        s.send_and_follow(tx);
        assert_eq!(s.switch_server_anyway("b"), SwitchOutcome::Switched);
    });

    let store = prompt_history::load_file(&hist_a);
    let got: Vec<&str> = store
        .get("s1")
        .map(|v| v.iter().map(String::as_str).collect())
        .unwrap_or_default();
    assert_eq!(got, vec!["last second prompt"]);

    h.rt.update(|s, _| {
        s.connection.take();
    });
}

#[test]
fn draft_page_worker_session_and_child_session_behavior() {
    let mut h = Harness::new(1200.0, 900.0);

    // Draft page: `/` and `@` do NOT open menus
    h.rt.update(|s, _| s.open_draft_in_workspace("w1", None));
    h.settle();
    h.click_key("new-session-text");
    h.type_text("/");
    assert!(!h.shows("composer-menu"));

    // Worker session: has `/` menu
    h.rt.update(|s, _| s.open_session("worker-1"));
    h.settle();
    h.focus_draft();
    h.type_text("/");
    assert!(h.shows("composer-menu"));

    // Child (subagent) session: view-only, no composer menu
    h.rt.update(|s, _| s.open_session("child-1"));
    h.settle();
    assert!(h.shows("session-child-view-only"));
    assert!(!h.shows("composer-menu"));
}

#[test]
#[ignore = "manual timing harness without a performance assertion"]
fn typing_50_chars_in_500_msg_chat_perf() {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("composer_500_msgs_perf");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let bots = serde_json::json!([
        {"id": "b1", "session_id": "s1", "name": "Builder", "description": "Writes code",
         "icon": "avatar:201", "status": "idle"}
    ]);
    let msgs: Vec<_> = (0..500)
        .map(|i| {
            serde_json::json!({
                "id": format!("m{i}"),
                "role": if i % 2 == 0 { "user" } else { "assistant" },
                "content": format!("Message number {i} with some realistic prose."),
                "created_at": "2026-01-01T00:00:00Z"
            })
        })
        .collect();
    std::fs::write(dir.join("bots.json"), bots.to_string()).unwrap();
    std::fs::write(
        dir.join("m_s1.json"),
        serde_json::Value::Array(msgs).to_string(),
    )
    .unwrap();

    let source = mahcode_app::model::source::Source::Fixtures(dir);
    let (tx, requests) = std::sync::mpsc::channel();
    let mut state = mahcode_app::ui::State::new(source.name(), tx);
    state.retry();
    mahcode_app::loader::serve_pending(&mut state, &requests, &source);
    state.select("b1");
    mahcode_app::loader::serve_pending(&mut state, &requests, &source);

    let mut spec = rune::AppSpec::without_init("test", (1200.0, 900.0), mahcode_app::ui::view);
    spec.poll = Some(mahcode_app::ui::poll);
    let mut rt = rune::App::new(spec)
        .init(move || state)
        .headless_runtime((1200.0, 900.0), rune::Env::new(true, 1.0));
    rt.frame(1.0 / 60.0);
    if let Some((r, _)) = rt.presented("draft") {
        rt.pointer_move(r[0] + 20.0, r[1] + 15.0);
        rt.pointer_down(r[0] + 20.0, r[1] + 15.0);
        rt.pointer_up(r[0] + 20.0, r[1] + 15.0);
        rt.frame(1.0 / 60.0);
    }
    for _ in 0..50 {
        rt.ime(rune::Ime::Commit("a".to_owned()));
        rt.frame(1.0 / 60.0);
    }
    assert_eq!(rt.state.draft.text.len(), 50);
}
