//! A headless chat over invented messages, with a clipboard of its own.
#![allow(dead_code)]

use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};

use mahcode_app::loader;
use mahcode_app::model::rows::RowKind;
use mahcode_app::model::socket::Incoming;
use mahcode_app::model::source::Source;
use mahcode_app::model::wire::{Event, ServerMessage};
use mahcode_app::ui::{self, Request, State};
use rune::{App, AppSpec, Env, Key, KeyEvent, Mods, Runtime};
use serde_json::{Value, json};

pub const WIDE: (f32, f32) = (1200.0, 800.0);
pub const PHONE: (f32, f32) = (390.0, 844.0);

pub fn user(id: &str, content: &str) -> Value {
    json!({"id": id, "role": "user", "content": content, "tool_calls": [],
           "created_at": "2026-03-01T10:00:00Z"})
}

pub fn agent(id: &str, content: &str, thinking: Option<&str>, calls: Value) -> Value {
    json!({"id": id, "role": "assistant", "content": content, "thinking": thinking,
           "tool_calls": calls, "created_at": "2026-03-01T10:00:00Z"})
}

pub struct Harness {
    pub rt: Runtime<State>,
    requests: Receiver<Request>,
    source: Source,
    pub mem: rune::clipboard::MemoryClipboard,
}

impl Harness {
    pub fn open(name: &str, messages: Value, size: (f32, f32)) -> Harness {
        Harness::open_as(name, messages, size, "idle")
    }

    pub fn open_as(name: &str, messages: Value, size: (f32, f32), status: &str) -> Harness {
        let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
        std::fs::create_dir_all(&dir).unwrap();
        let bots = json!([{"id": "b1", "session_id": "s1", "name": "Gardener",
                           "icon": "avatar:201", "status": status}]);
        std::fs::write(dir.join("bots.json"), bots.to_string()).unwrap();
        std::fs::write(dir.join("m_s1.json"), messages.to_string()).unwrap();
        let source = Source::Fixtures(dir);
        let mem = rune::clipboard::memory();
        let (tx, requests) = mpsc::channel();
        let mut state = State::new(source.name(), tx);
        state.retry();
        loader::serve_pending(&mut state, &requests, &source);
        state.select("b1");
        loader::serve_pending(&mut state, &requests, &source);
        state.online = true;
        let mut spec = AppSpec::without_init("copy-test", size, ui::view);
        spec.poll = Some(ui::poll);
        let mut rt = App::new(spec)
            .init(move || state)
            .headless_runtime(size, Env::new(true, 1.0));
        rt.use_clipboard(&mem);
        let mut h = Harness {
            rt,
            requests,
            source,
            mem,
        };
        h.serve();
        h.run(0.5);
        h
    }

    /// The turn is over: the daemon now holds `messages` and says the bot rests.
    pub fn finish(&mut self, messages: Value) {
        let Source::Fixtures(dir) = &self.source else {
            unreachable!("made from fixtures");
        };
        let bots = json!([{"id": "b1", "session_id": "s1", "name": "Gardener",
                           "icon": "avatar:201", "status": "idle"}]);
        std::fs::write(dir.join("bots.json"), bots.to_string()).unwrap();
        std::fs::write(dir.join("m_s1.json"), messages.to_string()).unwrap();
        self.send(status("idle"));
        self.serve();
    }

    /// Frames until the diffs prepared in the background have landed.
    pub fn wait_diffs(&mut self) {
        for _ in 0..1000 {
            self.rt.frame(1.0 / 60.0);
            if self.rt.state.diff_ui.cache.borrow().is_idle() {
                self.wait(0.5);
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        panic!("a background diff did not finish");
    }

    pub fn serve(&mut self) {
        let asked: Vec<Request> = self.requests.try_iter().collect();
        for req in asked {
            if let Some(reply) = loader::fetch(&self.source, req) {
                self.rt.update(|s, _| s.apply(reply));
            }
        }
        self.rt.frame(1.0 / 60.0);
    }

    /// Lets `secs` pass, drawing the frames that are asked for. Returns how many were.
    pub fn run(&mut self, secs: f64) -> usize {
        let mut drawn = 0;
        for _ in 0..(secs * 60.0).round() as usize {
            let next = self.rt.clock() + 1.0 / 60.0;
            if self.rt.animating() || self.rt.wake_deadline().is_some_and(|d| d <= next + 1e-9) {
                drawn += 1;
            }
            self.rt.frame(1.0 / 60.0);
        }
        drawn
    }

    /// Passes time whether or not a frame was asked for.
    pub fn wait(&mut self, secs: f64) {
        for _ in 0..(secs * 60.0).round() as usize {
            self.rt.frame(1.0 / 60.0);
        }
    }

    pub fn open_turns(&mut self) {
        self.rt.update(|s, _| {
            let folds: Vec<String> = s.chats["s1"]
                .rows
                .iter()
                .filter_map(|r| match &r.kind {
                    RowKind::Turn {
                        fold, open: false, ..
                    } => Some(fold.clone()),
                    _ => None,
                })
                .collect();
            for fold in folds {
                s.toggle_turn(&fold);
            }
        });
        self.run(0.3);
    }

    pub fn rect(&self, key: &str) -> Option<[f32; 4]> {
        self.rt
            .presented(key)
            .map(|(r, _)| r)
            .filter(|r| r[2] > 0.0)
    }

    /// How strongly `key` is drawn; 0 when it is there and does not show.
    pub fn opacity(&self, key: &str) -> f32 {
        self.rt.presented(key).map_or(0.0, |(_, o)| o)
    }

    pub fn point(&mut self, key: &str) {
        let r = self.rect(key).unwrap_or_else(|| panic!("no {key}"));
        self.rt.pointer_move(r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
        self.run(0.2);
    }

    /// A real click in the middle of `key`.
    pub fn click(&mut self, key: &str) {
        let r = self.rect(key).unwrap_or_else(|| panic!("no {key}"));
        let (x, y) = (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
        self.rt.pointer_move(x, y);
        self.rt.pointer_down(x, y);
        self.rt.frame(1.0 / 60.0);
        self.rt.pointer_up(x, y);
        // The clipboard answers on a later frame.
        self.wait(0.1);
    }

    pub fn press(&mut self, key: Key) {
        self.rt.key(KeyEvent {
            key,
            mods: Mods::default(),
        });
        self.rt.frame(1.0 / 60.0);
    }

    pub fn copied(&self) -> Option<String> {
        self.mem.text().map(|t| t.to_string())
    }

    /// What a screen reader calls the element `key`.
    pub fn label(&self, key: &str) -> String {
        fn find(node: &Value, key: &str) -> Option<String> {
            let named = node["p"]
                .as_str()
                .is_some_and(|k| k == key || k.strip_suffix(key).is_some_and(|p| p.ends_with('/')));
            if named && let Some(label) = node["t"].as_str() {
                return Some(label.to_owned());
            }
            match node {
                Value::Array(items) => items.iter().find_map(|n| find(n, key)),
                Value::Object(map) => map.values().find_map(|n| find(n, key)),
                _ => None,
            }
        }
        let tree: Value = serde_json::from_str(&self.a11y()).unwrap();
        find(&tree, key).unwrap_or_default()
    }

    pub fn a11y(&self) -> String {
        self.rt.a11y_json()
    }

    pub fn send(&mut self, event: Event) {
        let message = ServerMessage::Event(event);
        self.rt
            .update(|s, _| s.live(Incoming::Messages(vec![message])));
        self.serve();
        // A new row's one-off entrance is over.
        self.wait(0.6);
    }

    /// The keys of the rows as they are now.
    pub fn row_keys(&self) -> Vec<String> {
        self.rt.state.chats["s1"]
            .rows
            .iter()
            .map(|r| r.key.clone())
            .collect()
    }
}

pub fn thinking(id: &str, delta: &str) -> Event {
    Event::ThinkingDelta {
        session_id: "s1".into(),
        message_id: id.into(),
        delta: delta.into(),
    }
}

pub fn status(status: &str) -> Event {
    Event::SessionStatusChanged {
        session_id: "s1".into(),
        status: status.into(),
    }
}
