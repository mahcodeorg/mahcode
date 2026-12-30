//! A headless app over invented bots, for the window frame: rail, header bar, phone drawer.
#![allow(dead_code)]

use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};

use mahcode_app::loader;
use mahcode_app::model::source::Source;
use mahcode_app::ui::{self, Request, State};
use rune::{App, AppSpec, Env, Key, KeyEvent, Mods, Runtime, TouchPhase};
use serde_json::{Value, json};

pub fn fixtures(name: &str, icon: &str) -> Source {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    std::fs::create_dir_all(&dir).unwrap();
    let write = |file: &str, body: Value| std::fs::write(dir.join(file), body.to_string()).unwrap();
    write(
        "bots.json",
        json!([
            {"id": "b1", "session_id": "s1", "name": "Gardener", "project_id": "p1",
             "description": "Looks after plants", "icon": icon, "status": "idle",
             "selected_model": "anthropic/claude-opus-5-5-with-an-extremely-long-name#high"},
            {"id": "b2", "session_id": "s2", "name": "Waterer", "project_id": "p1",
             "icon": icon, "status": "idle"}
        ]),
    );
    write("projects.json", json!([{"id": "p1", "name": "greenhouse"}]));
    write(
        "workspaces_p1.json",
        json!([{"id": "w1", "project_id": "p1", "kind": "primary", "name": "greenhouse"}]),
    );
    write("sessions.json", json!([]));
    let messages: Vec<Value> = (0..30)
        .map(|i| {
            json!({"id": format!("m{i:02}"), "role": if i % 2 == 0 {"user"} else {"assistant"},
                   "content": format!("Message {i} about the tomatoes."),
                   "created_at": "2026-03-01T10:00:00Z", "tool_calls": []})
        })
        .collect();
    write("m_s1.json", json!(messages));
    write("m_s2.json", json!(messages));
    write(
        "ui-state.json",
        json!({"revision": 1, "bot_order": ["b1", "b2"], "prefs": {"sidebar": {"view": null}}}),
    );
    Source::Fixtures(dir)
}

pub struct Harness {
    pub rt: Runtime<State>,
    pub requests: Receiver<Request>,
    pub source: Source,
    pub clock: f64,
}

impl Harness {
    pub fn new(name: &str, size: (f32, f32)) -> Harness {
        Harness::build(name, size, "avatar:201", ui::view)
    }

    /// With a picture that does not move, and a view of the caller's.
    pub fn build(
        name: &str,
        size: (f32, f32),
        icon: &str,
        view: fn(&State, &mut rune::Cx<State>) -> rune::El,
    ) -> Harness {
        let source = fixtures(name, icon);
        let (send, requests) = mpsc::channel();
        let mut state = State::new(source.name(), send);
        state.retry();
        loader::serve_pending(&mut state, &requests, &source);
        mahcode_app::model::sidebar::worker::fetch_all_sync(&source, |want, result| {
            state.apply_sidebar(&want, result)
        });
        state.sidebar.seed_collapsed();
        let mut spec = AppSpec::without_init("test", size, view);
        spec.poll = Some(ui::poll);
        let rt = App::new(spec)
            .init(move || state)
            .headless_runtime(size, Env::new(true, 1.0));
        let mut h = Harness {
            rt,
            requests,
            source,
            clock: 0.0,
        };
        h.settle();
        h
    }

    pub fn settle(&mut self) {
        for _ in 0..90 {
            self.clock += 1.0 / 60.0;
            self.rt.frame(1.0 / 60.0);
        }
    }

    /// Answers what the app asked for.
    pub fn serve(&mut self) {
        let asked: Vec<Request> = self.requests.try_iter().collect();
        for request in asked {
            if let Some(reply) = loader::fetch(&self.source, request) {
                self.rt.update(|state, _| state.apply(reply));
            }
        }
        self.settle();
    }

    pub fn click(&mut self, key: &str) {
        self.rt.click(key);
        self.settle();
    }

    /// A finger tap, as on a phone; it also tells the app that fingers are the input.
    pub fn tap(&mut self, key: &str) {
        let [x, y, w, h] = self.rect(key);
        let (x, y) = (x + w / 2.0, y + h / 2.0);
        self.rt.touch(1, TouchPhase::Started, x, y, self.clock);
        self.rt.touch(1, TouchPhase::Ended, x, y, self.clock + 0.05);
        self.settle();
    }

    pub fn key(&mut self, key: Key) {
        self.rt.key(KeyEvent {
            key,
            mods: Mods::default(),
        });
        self.settle();
    }

    pub fn shows(&self, key: &str) -> bool {
        self.rt.presented(key).is_some_and(|(r, _)| r[3] > 0.0)
    }

    pub fn rect(&self, key: &str) -> [f32; 4] {
        self.rt
            .presented(key)
            .unwrap_or_else(|| panic!("missing {key}"))
            .0
    }

    pub fn text(&self, key: &str) -> String {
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

    pub fn state<T>(&mut self, read: impl FnOnce(&State) -> T) -> T {
        let mut out = None;
        let mut read = Some(read);
        self.rt.update(|s, _| out = Some((read.take().unwrap())(s)));
        out.unwrap()
    }

    /// A finger from `from` to `to` in `steps` moves, lasting `secs`, then lets go.
    pub fn swipe(&mut self, from: (f32, f32), to: (f32, f32), steps: u32, secs: f64) {
        self.swipe_hold(from, to, steps, secs, false);
    }

    /// The same, but the finger stays down; `lift` lets go afterwards.
    pub fn swipe_hold(
        &mut self,
        from: (f32, f32),
        to: (f32, f32),
        steps: u32,
        secs: f64,
        hold: bool,
    ) {
        let t0 = self.clock;
        self.rt.touch(1, TouchPhase::Started, from.0, from.1, t0);
        for i in 1..=steps {
            let f = i as f32 / steps as f32;
            let t = t0 + secs * f64::from(f);
            self.rt.touch(
                1,
                TouchPhase::Moved,
                from.0 + (to.0 - from.0) * f,
                from.1 + (to.1 - from.1) * f,
                t,
            );
            self.rt.frame(secs / f64::from(steps));
        }
        self.clock = t0 + secs;
        if !hold {
            self.lift(to);
        }
    }

    pub fn lift(&mut self, at: (f32, f32)) {
        self.rt.touch(1, TouchPhase::Ended, at.0, at.1, self.clock);
        self.settle();
    }

    pub fn drawer(&mut self) -> (bool, bool) {
        self.state(|s| (s.drawer.is_open(), s.drawer.is_mounted()))
    }
}
