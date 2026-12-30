//! The entrance of a message on the path the app really takes: typed into the box and sent with
//! Enter (or arriving live), measured frame by frame against the visible part of the chat.

use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};

use mahcode_app::loader;
use mahcode_app::model::socket::Incoming;
use mahcode_app::model::source::Source;
use mahcode_app::model::wire::{Event, ServerMessage};
use mahcode_app::ui::transcript::bubble_key;
use mahcode_app::ui::transcript::entrance::{self, ENTER_SLIDE_PX};
use mahcode_app::ui::{self, Request, State};
use rune::{App, AppSpec, Env, Ime, Key, KeyEvent, Mods, Runtime};
use serde_json::json;

pub(crate) const WIDE: (f32, f32) = (1280.0, 820.0);
pub(crate) const PHONE: (f32, f32) = (390.0, 780.0);
const CHAT: &str = "chat-s1";

pub(crate) struct Harness {
    pub(crate) rt: Runtime<State>,
    requests: Receiver<Request>,
    source: Source,
}

impl Harness {
    pub(crate) fn new(name: &str, size: (f32, f32), history: usize) -> Self {
        let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let bots = json!([{
            "id": "b1", "session_id": "s1", "name": "Gardener",
            "description": "Looks after plants", "icon": "avatar:201", "status": "idle"
        }]);
        std::fs::write(dir.join("bots.json"), bots.to_string()).unwrap();
        let messages: Vec<_> = (0..history)
            .map(|i| {
                json!({
                    "id": format!("m{i}"),
                    "role": if i % 2 == 0 { "user" } else { "assistant" },
                    "content": format!("Note {i} about the tomato beds."),
                    "created_at": format!("2026-03-01T10:{:02}:{:02}Z", i / 60, i % 60),
                })
            })
            .collect();
        std::fs::write(dir.join("m_s1.json"), json!(messages).to_string()).unwrap();
        let source = Source::Fixtures(dir);
        let (send, requests) = mpsc::channel();
        let mut state = State::new(source.name(), send);
        state.link = Some(Box::new(|_| {}));
        state.online = true;
        state.retry();
        loader::serve_pending(&mut state, &requests, &source);
        let mut spec = AppSpec::without_init("msg_entrance_path", size, ui::view);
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
        h.serve();
        h.wait(1.0);
        h
    }

    fn serve(&mut self) {
        let (requests, source) = (&self.requests, &self.source);
        self.rt
            .update(|s, _| loader::serve_pending(s, requests, source));
    }

    pub(crate) fn wait(&mut self, secs: f64) {
        for _ in 0..(secs * 60.0).round() as usize {
            self.rt.frame(1.0 / 60.0);
        }
    }

    pub(crate) fn type_text(&mut self, text: &str) {
        self.rt.click("draft");
        self.rt.ime(Ime::Commit(text.into()));
        self.wait(0.5);
    }

    /// Presses Enter and runs the frame that takes it, at time zero of the entrance.
    pub(crate) fn enter(&mut self) -> String {
        self.rt.key(KeyEvent {
            key: Key::Enter,
            mods: Mods::default(),
        });
        self.rt.frame(0.0);
        self.rt
            .state
            .outbox
            .items
            .last()
            .expect("Enter must send")
            .id
            .clone()
    }

    pub(crate) fn live(&mut self, event: Event) {
        self.rt
            .update(move |s, _| s.live(Incoming::Messages(vec![ServerMessage::Event(event)])));
    }

    pub(crate) fn rect(&self, key: &str) -> Option<([f32; 4], f32)> {
        self.rt.presented(key)
    }

    /// One row per frame: what is where. `target` is the element that carries the message.
    fn record(&mut self, id: &str, target: &str, previous: &str, steps: &[f64]) -> Vec<Sample> {
        let wrapper = entrance::wrapper_key(id);
        let mut out = Vec::new();
        let mut t = 0.0;
        for &dt in steps {
            self.rt.frame(dt);
            t += dt;
            let wrap = self.rect(&wrapper);
            let body = self.rect(target);
            let chat = self.rect(CHAT).expect("chat").0;
            out.push(Sample {
                t,
                wrap_y: wrap.map(|w| w.0[1]),
                body: body.map(|b| (b.0[1], b.0[3])),
                opacity: body.map_or(0.0, |b| b.1),
                previous_y: self.rect(previous).map(|p| p.0[1]),
                chat_bottom: chat[1] + chat[3],
                composer_top: self.rect("composer-box").map(|c| c.0[1]),
                scroll: self.rt.scroll_offset_f64(CHAT).map_or(0.0, |o| o.1),
            });
        }
        out
    }
}

struct Sample {
    t: f64,
    wrap_y: Option<f32>,
    body: Option<(f32, f32)>,
    opacity: f32,
    previous_y: Option<f32>,
    chat_bottom: f32,
    composer_top: Option<f32>,
    scroll: f64,
}

fn print(title: &str, samples: &[Sample]) {
    let n = |v: Option<f32>| v.map_or("-".to_owned(), |v| format!("{v:.1}"));
    println!("\n== {title}");
    println!("   ms  wrap_y  body_y  body_h opacity  prev_y chat_bot  box_top  scroll");
    for s in samples {
        println!(
            "{:5.0} {:>7} {:>7} {:>7} {:7.2} {:>7} {:8.1} {:>8} {:7.1}",
            s.t * 1000.0,
            n(s.wrap_y),
            n(s.body.map(|b| b.0)),
            n(s.body.map(|b| b.1)),
            s.opacity,
            n(s.previous_y),
            s.chat_bottom,
            n(s.composer_top),
            s.scroll,
        );
    }
}

fn frames(n: usize) -> Vec<f64> {
    std::iter::once(0.0)
        .chain(std::iter::repeat_n(1.0 / 60.0, n))
        .collect()
}

/// How far the message travels, against the bottom of the visible chat, once it can be seen.
/// The bottom edge of the element is what is followed, so a growing reply does not count.
fn seen_slide(samples: &[Sample]) -> f32 {
    let places: Vec<f32> = samples
        .iter()
        .filter(|s| s.opacity > 0.3)
        .map(|s| {
            let (y, h) = s.body.expect("the message is mounted");
            assert!(
                y + h <= s.chat_bottom + 0.5,
                "below the visible chat at {:.0} ms: {y} + {h} > {}",
                s.t * 1000.0,
                s.chat_bottom
            );
            y + h - s.chat_bottom
        })
        .collect();
    places.first().expect("never visible") - places.last().unwrap()
}

/// The slide goes one way, in small steps, also over the frame that drops the wrapper.
fn assert_smooth(samples: &[Sample]) {
    for pair in samples.windows(2) {
        let [a, b] = [&pair[0], &pair[1]].map(|s| {
            let (y, h) = s.body.expect("the message is mounted");
            y + h - s.chat_bottom
        });
        let step = a - b;
        assert!(
            (-0.05..=3.0).contains(&step),
            "a step of {step} px at {:.0} ms",
            pair[1].t * 1000.0
        );
    }
    let last = samples.last().unwrap();
    assert!(last.wrap_y.is_none(), "the wrapper stays after settling");
}

fn assert_slides(title: &str, samples: &[Sample]) {
    print(title, samples);
    let slide = seen_slide(samples);
    assert!(
        slide >= 0.6 * ENTER_SLIDE_PX,
        "{title}: only {slide} of {ENTER_SLIDE_PX} px are seen"
    );
    assert_smooth(samples);
}

/// Sends with Enter and follows the bubble of the message for half a second.
fn send(h: &mut Harness) -> Vec<Sample> {
    let id = h.enter();
    h.record(&id, &bubble_key(&id), &bubble_key("m0"), &frames(30))
}

#[test]
fn a_message_sent_with_enter_is_seen_sliding_in() {
    for (title, name, size, history) in [
        ("long chat", "path_long", WIDE, 200),
        ("short chat", "path_short", WIDE, 2),
        ("phone", "path_phone", PHONE, 200),
    ] {
        let mut h = Harness::new(name, size, history);
        h.type_text("Water the basil please.");
        assert_slides(title, &send(&mut h));
    }
}

#[test]
fn a_message_of_several_lines_slides_in_while_the_box_shrinks() {
    let mut h = Harness::new("path_lines", WIDE, 200);
    h.type_text("Water the basil please.");
    for _ in 0..4 {
        h.rt.key(KeyEvent {
            key: Key::Enter,
            mods: Mods {
                shift: true,
                ..Mods::default()
            },
        });
        h.rt.ime(Ime::Commit("And the mint.".into()));
    }
    h.wait(0.5);
    let tall = h.rect("composer-box").expect("box").0[3];
    let samples = send(&mut h);
    assert!(
        h.rect("composer-box").expect("box").0[3] < tall,
        "the box was not taller before sending"
    );
    assert_slides("several lines", &samples);
}

#[test]
fn a_chat_scrolled_up_comes_to_its_end_and_the_message_slides_in() {
    let mut h = Harness::new("path_scrolled", WIDE, 200);
    h.type_text("Water the basil please.");
    let end = h.rt.scroll_offset_f64(CHAT).expect("chat").1;
    let [x, y, w, height] = h.rect(CHAT).expect("chat").0;
    h.rt.wheel(x + w * 0.5, y + height * 0.5, 900.0);
    h.wait(1.0);
    assert!(h.rt.scroll_offset_f64(CHAT).expect("chat").1 < end - 300.0);
    assert_slides("scrolled up", &send(&mut h));
}

#[test]
fn a_reply_slides_in_and_does_not_wobble_while_it_streams() {
    let mut h = Harness::new("path_reply", WIDE, 200);
    let delta = |text: &str| Event::TokenDelta {
        session_id: "s1".into(),
        message_id: "a_live".into(),
        delta: text.into(),
    };
    h.live(delta("They are sprouting well."));
    let mut samples = Vec::new();
    for i in 0..10 {
        let part = h.record("a_live", "md-a_live", "md-m199", &frames(2));
        samples.extend(part.into_iter().skip(usize::from(i > 0)));
        h.live(delta("\n\nAnd the basil too."));
    }
    samples.extend(
        h.record("a_live", "md-a_live", "md-m199", &frames(12))
            .into_iter()
            .skip(1),
    );
    assert_slides("streaming reply", &samples);
}

#[test]
fn a_second_message_does_not_restart_the_first() {
    let mut h = Harness::new("path_second", WIDE, 200);
    h.type_text("Water the basil please.");
    let first = h.enter();
    let wrapper = entrance::wrapper_key(&first);
    h.wait(0.15);
    let (_, before) = h.rect(&wrapper).expect("still entering");
    h.rt.ime(Ime::Commit("And the mint.".into()));
    let second = h.enter();
    assert_ne!(first, second);
    let offset = |h: &Harness, id: &str| {
        let wrapper = h.rect(&entrance::wrapper_key(id)).expect("entering").0;
        (wrapper[1], h.rect(&entrance::wrapper_key(id)).unwrap().1)
    };
    let (mut y, mut opacity) = offset(&h, &first);
    assert!(opacity >= before, "the first fades in again");
    for _ in 0..6 {
        h.rt.frame(1.0 / 60.0);
        let next = offset(&h, &first);
        assert!(next.0 <= y + 0.05 && next.1 >= opacity);
        (y, opacity) = next;
    }
    h.wait(0.5);
    assert!(h.rect(&wrapper).is_none());
    assert!(h.rect(&entrance::wrapper_key(&second)).is_none());
}

#[test]
fn without_animations_or_with_reduced_motion_a_sent_message_stays_put() {
    for (name, reduced) in [("path_off", false), ("path_reduced", true)] {
        let mut h = Harness::new(name, WIDE, 200);
        if reduced {
            h.rt.set_system_reduced_motion(true);
        } else {
            h.rt.update(|s, _| s.set_message_animations(false));
        }
        h.type_text("Water the basil please.");
        let samples = send(&mut h);
        let place = |s: &Sample| s.body.expect("mounted").0;
        for sample in &samples {
            assert!(sample.wrap_y.is_none(), "{name}: wrapper mounted");
            assert!((place(sample) - place(&samples[0])).abs() < 0.05, "{name}");
        }
    }
}

#[test]
fn a_late_first_frame_still_leaves_most_of_the_slide() {
    let mut h = Harness::new("path_slow", WIDE, 200);
    h.type_text("Water the basil please.");
    let id = h.enter();
    let mut steps = vec![0.080];
    steps.extend(std::iter::repeat_n(1.0 / 60.0, 30));
    let samples = h.record(&id, &bubble_key(&id), &bubble_key("m198"), &steps);
    print("first step 80 ms", &samples);
    assert!(seen_slide(&samples) >= 0.5 * ENTER_SLIDE_PX);
}
