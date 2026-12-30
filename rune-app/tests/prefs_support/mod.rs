//! The headless app the preferences tests drive with real events.
#![allow(dead_code)]

use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};

use mahcode_app::loader;
use mahcode_app::model::overview::api;
use mahcode_app::model::overview::worker::{Command as OvCommand, Message};
use mahcode_app::model::settings::types::{Reply as PrefReply, StampedCommand, StampedReply};
use mahcode_app::model::source::Source;
use mahcode_app::ui::{self, Request, State};
use rune::{App, AppSpec, Env, Runtime};
use serde_json::{Value, json};

pub const WIDE: (f32, f32) = (1500.0, 900.0);
pub const PHONE: (f32, f32) = (360.0, 800.0);

pub fn fixtures(name: &str, bots: Value) -> Source {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let write = |file: &str, body: Value| {
        std::fs::write(dir.join(file), body.to_string()).unwrap();
    };
    write("bots.json", bots);
    write("m_s1.json", json!([]));
    write("m_s2.json", json!([]));
    write("sessions.json", json!([]));
    Source::Fixtures(dir)
}

pub fn single_bot(personal: bool) -> Value {
    if personal {
        json!([{
            "id": "b1", "session_id": "s1", "name": "Gardener", "icon": "avatar:201",
            "status": "idle", "kind": "personal", "folder": "/tmp/fake-gardener",
            "folder_created": true, "auto_compact_tokens": null, "keep_recent_turns": 3,
            "permissions": { "files": true, "files_elsewhere": false }
        }])
    } else {
        json!([{
            "id": "b1", "session_id": "s1", "name": "Builder", "icon": "avatar:202",
            "status": "idle", "kind": "project", "telegram_enabled": false,
            "auto_compact_tokens": 300000, "keep_recent_turns": 3
        }])
    }
}

pub fn two_project_bots() -> Value {
    json!([
        {
            "id": "a", "session_id": "s1", "name": "Alpha", "icon": "avatar:201",
            "status": "idle", "kind": "project", "auto_compact_tokens": 300000, "keep_recent_turns": 3
        },
        {
            "id": "b", "session_id": "s2", "name": "Beta", "icon": "avatar:202",
            "status": "idle", "kind": "project", "auto_compact_tokens": 300000, "keep_recent_turns": 3
        }
    ])
}

pub struct Harness {
    pub rt: Runtime<State>,
    pub requests: Receiver<Request>,
    pub ov_rx: Receiver<OvCommand>,
    pub pref_rx: Receiver<StampedCommand>,
    pub source: Source,
    pub pref_cmds: Vec<StampedCommand>,
}

impl Harness {
    pub fn new(name: &str, size: (f32, f32), bots: Value, select: &str) -> Harness {
        let personal = bots.as_array().is_some_and(|list| {
            list.iter()
                .any(|b| b.get("kind").and_then(Value::as_str) == Some("personal"))
        });
        let source = fixtures(name, bots);
        let (send, requests) = mpsc::channel();
        let (ov_tx, ov_rx) = mpsc::channel();
        let (pref_tx, pref_rx) = mpsc::channel();
        let mut state = State::new(source.name(), send);
        if personal {
            state.set_sidebar_tab(mahcode_app::ui::sidebar::Tab::Personal);
        }
        state.overview.connect(ov_tx);
        state.preferences.connect(pref_tx);
        state.retry();
        loader::serve_pending(&mut state, &requests, &source);
        if personal {
            state.set_sidebar_tab(mahcode_app::ui::sidebar::Tab::Personal);
        }
        let mut spec = AppSpec::without_init("test", size, ui::view);
        spec.poll = Some(ui::poll);
        let rt = App::new(spec)
            .init(move || state)
            .headless_runtime(size, Env::new(true, 1.0));
        let mut h = Harness {
            rt,
            requests,
            ov_rx,
            pref_rx,
            source,
            pref_cmds: Vec::new(),
        };
        h.serve();
        if size.0 < 900.0 {
            // On a phone the bots are in the menu drawer.
            h.click("menu");
        }
        h.click(select);
        h
    }

    pub fn settle(&mut self) {
        for _ in 0..20 {
            self.rt.frame(1.0 / 60.0);
        }
    }

    pub fn serve(&mut self) {
        for _ in 0..3 {
            self.settle();
            for req in self.requests.try_iter().collect::<Vec<_>>() {
                if let Some(reply) = loader::fetch(&self.source, req) {
                    self.rt.update(|state, _| state.apply(reply));
                }
            }
            for cmd in self.ov_rx.try_iter().collect::<Vec<_>>() {
                if let OvCommand::Fetch(want) = cmd {
                    let res = api::fetch(&self.source, &want);
                    self.rt
                        .update(|state, _| state.apply_overview(Message::Fetched(want, res)));
                }
            }
            for cmd in self.pref_rx.try_iter().collect::<Vec<_>>() {
                self.pref_cmds.push(cmd);
            }
        }
    }

    pub fn click(&mut self, key: &str) {
        self.rt.click(key);
        self.serve();
    }

    pub fn deliver(&mut self, generation: u64, reply: PrefReply) {
        self.rt
            .update(|state, _| state.apply_preferences(StampedReply { generation, reply }));
        self.settle();
    }

    pub fn key(&mut self, key: rune::Key) {
        self.rt.key(rune::KeyEvent {
            key,
            mods: rune::Mods::default(),
        });
        self.serve();
    }
}
