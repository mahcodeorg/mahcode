//! The app on a fixture daemon, served on the test's thread.

#![allow(dead_code)]

use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};

use mahcode_app::loader;
use mahcode_app::model::api::Client;
use mahcode_app::model::onboarding::worker::Asked;
use mahcode_app::model::servers::{Server, ServerList};
use mahcode_app::model::source::Source;
use mahcode_app::ui::{self, Request, State, onboarding};
use rune::{App, AppSpec, Env, Ime, Key, KeyEvent, Mods, Runtime};

pub const WIDE: (f32, f32) = (1280.0, 820.0);
pub const PHONE: (f32, f32) = (390.0, 844.0);

pub struct Harness {
    pub rt: Runtime<State>,
    pub requests: Receiver<Request>,
    pub asked: Receiver<Asked>,
    pub source: Source,
    pub draft: PathBuf,
    size: (f32, f32),
}

pub fn scratch(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

impl Harness {
    /// Connects and serves until nothing is left to answer. `draft` is where the guide's draft
    /// is kept, so a second harness reads what the first one saved.
    pub fn open(url: &str, draft: PathBuf, size: (f32, f32)) -> Harness {
        let source = Source::Daemon(Client::new(url));
        let (send, requests) = mpsc::channel();
        let (setup_tx, asked) = mpsc::channel();
        let mut state = State::new("Fixture".to_owned(), send);
        state.servers = ServerList {
            servers: ["one", "two"]
                .map(|id| Server {
                    id: id.to_owned(),
                    name: id.to_owned(),
                    base_url: url.to_owned(),
                    ..Default::default()
                })
                .to_vec(),
            selected: Some("one".to_owned()),
            ..Default::default()
        };
        state.active_server_id = Some("one".to_owned());
        state.onboarding.connect(setup_tx);
        state.onboarding.draft_path = Some(draft.clone());
        state.retry();
        let mut spec = AppSpec::without_init("test", size, ui::view);
        spec.poll = Some(ui::poll);
        let rt = App::new(spec)
            .init(move || state)
            .headless_runtime(size, Env::new(true, 1.0));
        let mut h = Harness {
            rt,
            requests,
            asked,
            source,
            draft,
            size,
        };
        h.serve();
        h
    }

    pub fn settle(&mut self) {
        for _ in 0..4 {
            self.rt.frame(1.0 / 60.0);
        }
    }

    pub fn serve(&mut self) {
        for _ in 0..4 {
            self.settle();
            let (requests, asked, source) = (&self.requests, &self.asked, &self.source);
            self.rt.update(|state, _| {
                loader::serve_pending(state, requests, source);
                onboarding::serve_pending(state, asked, source);
            });
        }
        self.settle();
    }

    /// Lets `secs` pass, then answers what the timers asked.
    pub fn wait(&mut self, secs: f64) {
        self.settle();
        self.rt.frame(secs);
        self.serve();
    }

    pub fn click(&mut self, key: &str) {
        self.settle();
        assert!(
            self.rt.presented(key).is_some(),
            "no {key}: {}",
            self.text()
        );
        // Scroll to it as a person would: down to the end, then back up.
        let (x, y) = (self.size.0 / 2.0, self.size.1 / 2.0);
        for turn in 0..16 {
            if self.rt.try_click(key).is_ok() {
                self.serve();
                return;
            }
            self.rt.wheel(x, y, if turn < 8 { -400.0 } else { 400.0 });
            self.settle();
        }
        self.rt.click(key);
        self.serve();
    }

    pub fn type_text(&mut self, text: &str) {
        self.rt.ime(Ime::Commit(text.into()));
        self.serve();
    }

    pub fn press(&mut self, key: Key) {
        self.rt.key(KeyEvent {
            key,
            mods: Mods::default(),
        });
        self.serve();
    }

    pub fn text(&self) -> String {
        self.rt
            .elements()
            .into_iter()
            .flat_map(|e| [e.text, e.label])
            .flatten()
            .collect::<Vec<_>>()
            .join("\n")
    }

    pub fn shows(&self, words: &str) -> bool {
        self.text().contains(words)
    }
}
