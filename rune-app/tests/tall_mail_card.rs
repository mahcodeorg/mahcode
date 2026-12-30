//! A tall expanded mail card moves only as far as it is scrolled, also when its top reaches the
//! top of the view, and then stands still with no frames asked for. This guards the layout; it
//! does not reproduce the shimmer reported in MAILBOX #316.

use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};

use mahcode_app::loader;
use mahcode_app::model::source::Source;
use mahcode_app::ui::{self, Request, State};
use rune::{App, AppSpec, Env, Runtime};
use serde_json::json;

const CHAT: &str = "chat-s1";
const CARD: &str = "card-mail";

struct Harness {
    rt: Runtime<State>,
    requests: Receiver<Request>,
    source: Source,
}

impl Harness {
    /// `above` rows before the card and `below` after it; `more` says older ones exist.
    fn new(name: &str, size: (f32, f32), above: usize, below: usize, more: bool) -> Self {
        let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let bots = json!([{"id": "b1", "session_id": "s1", "name": "Gardener"}]);
        std::fs::write(dir.join("bots.json"), bots.to_string()).unwrap();
        let ordinary = |i: usize| {
            // Short and long ones, so that no estimate fits them all.
            let text = format!("Note {i} about the tomato beds. ").repeat(1 + (i % 4) * 5);
            json!({"id": format!("m{i}"), "role": if i.is_multiple_of(2) { "user" } else { "assistant" },
                   "content": text,
                   "created_at": format!("2026-03-01T10:{:02}:{:02}Z", i / 60, i % 60)})
        };
        let mut messages: Vec<_> = (0..above).map(ordinary).collect();
        let body = (1..=20)
            .map(|i| format!("> Bed {i} wants water in the morning and shade after noon.\n>"))
            .collect::<Vec<_>>()
            .join("\n");
        messages.push(json!({"id": "mail", "role": "user",
            "content": format!("[From another bot: Nova]\n{body}"),
            "origin_session_id": "s2", "origin_title": "Nova", "via": "mailbox",
            "created_at": "2026-03-01T12:00:00Z"}));
        messages.extend((above..above + below).map(ordinary));
        std::fs::write(dir.join("m_s1.json"), json!(messages).to_string()).unwrap();
        if more {
            std::fs::write(dir.join("m_s1.more"), "true").unwrap();
        }
        let source = Source::Fixtures(dir);
        let (send, requests) = mpsc::channel();
        let mut state = State::new(source.name(), send);
        state.online = true;
        state.retry();
        loader::serve_pending(&mut state, &requests, &source);
        let mut spec = AppSpec::without_init("tall_mail_card", size, ui::view);
        spec.poll = Some(ui::poll);
        let rt = App::new(spec)
            .init(move || state)
            .headless_runtime(size, Env::new(true, 1.0));
        let mut h = Self {
            rt,
            requests,
            source,
        };
        h.rt.frame(0.0);
        h.rt.update(|s, _| s.select("b1"));
        h.step(1.0 / 60.0);
        h.wait(1.0);
        h
    }

    /// One frame, after answering what the view asked for.
    fn step(&mut self, dt: f64) {
        let (requests, source) = (&self.requests, &self.source);
        self.rt
            .update(|s, _| loader::serve_pending(s, requests, source));
        self.rt.frame(dt);
    }

    fn wait(&mut self, secs: f64) {
        for _ in 0..(secs * 60.0).round() as usize {
            self.step(1.0 / 60.0);
        }
    }

    fn card(&self) -> Option<[f32; 4]> {
        self.rt.presented(CARD).map(|c| c.0)
    }

    fn view(&self) -> [f32; 4] {
        self.rt.presented(CHAT).expect("chat").0
    }

    fn offset(&self) -> f64 {
        self.rt.scroll_offset_f64(CHAT).map_or(0.0, |o| o.1)
    }

    fn wheel(&mut self, dy: f32) {
        let [x, y, w, height] = self.view();
        self.rt.wheel(x + w * 0.5, y + height * 0.5, dy);
    }
}

#[test]
fn a_tall_card_scrolled_to_its_top_moves_with_the_wheel_and_then_stands_still() {
    for (at, size) in [("wide", (1280.0, 820.0)), ("phone", (390.0, 844.0))] {
        for (name, above, below, more) in [
            ("older", 120, 10, false),
            ("all_loaded", 30, 10, false),
            ("first_row", 0, 14, false),
            ("first_row_more", 0, 14, true),
        ] {
            let title = format!("{at} {name}");
            let mut h = Harness::new(&format!("tall_{at}_{name}"), size, above, below, more);
            h.rt.update(|s, _| {
                s.expanded.insert("mail".into());
                s.chats.get_mut("s1").unwrap().revision += 1;
            });
            h.wait(0.5);
            let mut previous = None;
            let mut steps = 0;
            loop {
                let top = h.card().map(|c| c[1] - h.view()[1]);
                if top.is_some_and(|t| t >= -20.0) {
                    break;
                }
                assert!(
                    h.offset() > 0.0 && steps < 1000,
                    "{title}: the top is never reached"
                );
                h.wheel(20.0);
                h.wait(2.0 / 60.0);
                let now = h.card().map(|c| c[1]);
                if let (Some(a), Some(b)) = (previous, now) {
                    let moved: f32 = b - a;
                    assert!(
                        (moved - 20.0).abs() < 0.5,
                        "{title}: moved {moved} at {steps}"
                    );
                }
                previous = now;
                steps += 1;
            }
            let card = h.card().expect("card");
            assert!(card[3] > 600.0, "{title}: not tall: {}", card[3]);
            for _ in 0..90 {
                h.step(1.0 / 60.0);
                assert_eq!(h.card(), Some(card), "{title}: moves at rest");
            }
            h.wait(3.0);
            assert_eq!(h.card(), Some(card), "{title}");
            assert!(!h.rt.animating(), "{title}: animates at rest");
            assert!(h.rt.wake_deadline().is_none(), "{title}: asks for frames");
        }
    }
}
