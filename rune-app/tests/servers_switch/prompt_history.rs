//! Prompt history persistence across restart, server switch, reconnect, and immediate switch.

use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use mahcode_app::connection::{self, StartOptions, Updater};
use mahcode_app::model::api::Client;
use mahcode_app::model::prompt_history;
use mahcode_app::model::servers::{self, Server, ServerList};
use mahcode_app::model::source::Source;
use mahcode_app::model::store;
use mahcode_app::ui::{self, State, SwitchOutcome};
use rune::{App, AppSpec, Env, Ime, Key, KeyEvent, Mods, Runtime};

use super::{PATIENCE, StubServer, UpdateFn, isolated_state_dir, server_entry};

fn history_path_for(url: &str) -> PathBuf {
    let _ = isolated_state_dir();
    prompt_history::history_path(&store::path(url).unwrap())
}

struct SwitchHarness {
    rt: Runtime<State>,
    upd_rx: mpsc::Receiver<UpdateFn>,
}

impl SwitchHarness {
    fn start(servers: Vec<Server>, selected: &str, initial_bot: &str) -> Self {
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
        let bot_id = initial_bot.to_owned();
        this.drain_until(|s| s.bots.iter().any(|b| b.id == bot_id));
        this.select_bot(initial_bot);
        this
    }

    fn drain_until(&mut self, mut done: impl FnMut(&State) -> bool) {
        let deadline = Instant::now() + PATIENCE;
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

    fn select_bot(&mut self, bot_id: &str) {
        let id = bot_id.to_owned();
        self.rt.update(|s, _| s.select(&id));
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

fn wait_for_history_file(path: &std::path::Path, session_id: &str, expected: &[&str]) {
    let deadline = Instant::now() + PATIENCE;
    loop {
        let store = prompt_history::load_file(path);
        let got: Vec<&str> = store
            .get(session_id)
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
fn prompt_history_persists_across_restart() {
    let srv = StubServer::start("bot-a", "Alpha", "sess-a");
    let hist_path = history_path_for(&srv.base_url);

    {
        let mut h = SwitchHarness::start(
            vec![server_entry("a", "Server A", &srv.base_url)],
            "a",
            "bot-a",
        );
        h.send_prompt("remembered prompt");
        wait_for_history_file(&hist_path, "sess-a", &["remembered prompt"]);
        h.rt.update(|s, _| {
            s.connection.take();
        });
    }

    let mut h2 = SwitchHarness::start(
        vec![server_entry("a", "Server A", &srv.base_url)],
        "a",
        "bot-a",
    );
    h2.press_up();
    assert_eq!(h2.rt.state.draft.text, "remembered prompt");
    h2.rt.update(|s, _| {
        s.connection.take();
    });
}

#[test]
fn prompt_history_isolated_across_server_switch() {
    let srv_a = StubServer::start("bot-a", "Alpha", "sess-a");
    let srv_b = StubServer::start("bot-b", "Beta", "sess-b");
    let hist_a = history_path_for(&srv_a.base_url);

    let mut h = SwitchHarness::start(
        vec![
            server_entry("a", "Server A", &srv_a.base_url),
            server_entry("b", "Server B", &srv_b.base_url),
        ],
        "a",
        "bot-a",
    );
    h.send_prompt("only on A");
    wait_for_history_file(&hist_a, "sess-a", &["only on A"]);

    let mut outcome = None;
    h.rt.update(|s, _| {
        outcome = Some(s.switch_server_anyway("b"));
    });
    assert_eq!(outcome, Some(SwitchOutcome::Switched));
    h.drain_until(|s| s.generation == 1 && s.bots.iter().any(|b| b.id == "bot-b"));
    h.select_bot("bot-b");

    h.press_up();
    assert_eq!(h.rt.state.draft.text, "");

    h.rt.update(|s, _| {
        outcome = Some(s.switch_server_anyway("a"));
    });
    assert_eq!(outcome, Some(SwitchOutcome::Switched));
    h.drain_until(|s| s.generation == 2 && s.bots.iter().any(|b| b.id == "bot-a"));
    h.select_bot("bot-a");

    h.press_up();
    assert_eq!(h.rt.state.draft.text, "only on A");
    h.rt.update(|s, _| {
        s.connection.take();
    });
}

#[test]
fn prompt_history_survives_reconnect_and_appends_next_prompt() {
    let srv = StubServer::start("bot-a", "Alpha", "sess-a");
    let hist_path = history_path_for(&srv.base_url);

    let mut h = SwitchHarness::start(
        vec![server_entry("a", "Server A", &srv.base_url)],
        "a",
        "bot-a",
    );
    h.send_prompt("old prompt");
    wait_for_history_file(&hist_path, "sess-a", &["old prompt"]);

    let mut reconnected = false;
    h.rt.update(|s, _| {
        reconnected = s.reconnect();
    });
    assert!(reconnected);
    h.drain_until(|s| s.generation == 1 && s.bots.iter().any(|b| b.id == "bot-a"));
    h.select_bot("bot-a");

    h.press_up();
    assert_eq!(h.rt.state.draft.text, "old prompt");
    h.rt.update(|s, _| s.draft.clear());
    h.settle();

    h.send_prompt("new prompt");
    wait_for_history_file(&hist_path, "sess-a", &["old prompt", "new prompt"]);
    h.rt.update(|s, _| {
        s.connection.take();
    });
}

#[test]
fn prompt_sent_immediately_before_switch_reaches_disk() {
    let srv_a = StubServer::start("bot-a", "Alpha", "sess-a");
    let srv_b = StubServer::start("bot-b", "Beta", "sess-b");
    let hist_a = history_path_for(&srv_a.base_url);

    // Keep the loader thread busy in fetch(/api/skills) so queued Request::SaveHistory
    // cannot be processed before switch_server_anyway calls stop_saving().
    srv_a.delay_skills_ms.store(200, Ordering::Relaxed);

    let mut h = SwitchHarness::start(
        vec![
            server_entry("a", "Server A", &srv_a.base_url),
            server_entry("b", "Server B", &srv_b.base_url),
        ],
        "a",
        "bot-a",
    );

    h.rt.ime(Ime::Commit("@".to_owned()));
    h.rt.frame(1.0 / 60.0);
    let deadline = Instant::now() + Duration::from_secs(2);
    while !srv_a.skills_hit.load(Ordering::Acquire) {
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
        .get("sess-a")
        .map(|v| v.iter().map(String::as_str).collect())
        .unwrap_or_default();
    assert_eq!(got, vec!["last second prompt"]);

    h.rt.update(|s, _| {
        s.connection.take();
    });
}
