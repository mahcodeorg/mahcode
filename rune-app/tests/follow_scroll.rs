//! A reader who scrolls up, by however little, is left where they are while the bot writes; the
//! chat follows again once they are back at its end, send a message or press the jump button.
//! This is what the web app does (`useTranscriptScroll.ts`).

use mahcode_app::model::wire::Event;
use mahcode_app::ui::transcript::bubble_key;
use rune::{Key, KeyEvent, Mods, TouchPhase};
use serde_json::json;

use crate::message_entrance_path::{Harness, PHONE, WIDE};

const CHAT: &str = "chat-s1";
const SIZES: [(&str, (f32, f32)); 2] = [("wide", WIDE), ("phone", PHONE)];

fn status(status: &str) -> Event {
    Event::SessionStatusChanged {
        session_id: "s1".into(),
        status: status.into(),
    }
}

fn frames(h: &mut Harness, n: usize) {
    for _ in 0..n {
        h.rt.frame(1.0 / 60.0);
    }
}

fn offset(h: &Harness) -> f64 {
    h.rt.scroll_offset_f64(CHAT).expect("chat").1
}

fn from_end(h: &Harness) -> f64 {
    h.rt.scroll_max_f64(CHAT).expect("chat").1 - offset(h)
}

fn centre(h: &Harness) -> (f32, f32) {
    let [x, y, w, height] = h.rect(CHAT).expect("chat").0;
    (x + w * 0.5, y + height * 0.5)
}

/// Positive `dy` is toward the start of the chat.
fn wheel(h: &mut Harness, dy: f32) {
    let (x, y) = centre(h);
    h.rt.wheel(x, y, dy);
    frames(h, 90);
}

fn open(name: &str, size: (f32, f32)) -> Harness {
    let mut h = Harness::new(name, size, 40);
    h.live(status("running"));
    frames(&mut h, 60);
    assert!(from_end(&h) < 0.5, "{name}: does not open at the end");
    h
}

/// One whole turn: text, a tool that starts and ends, more text, the end. After every frame
/// `each` sees the chat.
fn turn(h: &mut Harness, mut each: impl FnMut(&Harness, &str)) {
    let mut run = |h: &mut Harness, what: &str, n: usize| {
        for _ in 0..n {
            h.rt.frame(1.0 / 60.0);
            each(h, what);
        }
    };
    let delta = |h: &mut Harness| {
        h.live(Event::TokenDelta {
            session_id: "s1".into(),
            message_id: "a".into(),
            delta: "Watering the beds now, one by one, and then the pots by the door. ".into(),
        });
    };
    for _ in 0..8 {
        delta(h);
        run(h, "stream", 3);
    }
    h.live(Event::ToolStarted {
        session_id: "s1".into(),
        message_id: "a".into(),
        call_id: "c".into(),
        tool_name: "shell".into(),
        arguments: Some(json!({"command": "water --all"})),
    });
    run(h, "tool start", 30);
    h.live(Event::ToolCompleted {
        session_id: "s1".into(),
        message_id: "a".into(),
        call_id: "c".into(),
        is_error: false,
        output: Some("ok".into()),
    });
    run(h, "tool end", 30);
    for _ in 0..4 {
        delta(h);
        run(h, "stream", 3);
    }
    h.live(status("idle"));
    run(h, "turn end", 120);
}

/// Runs a turn and fails on the first frame in which the last old message has moved.
fn assert_stays(h: &mut Harness, title: &str) {
    let key = bubble_key("m38");
    let top = |h: &Harness| h.rect(&key).expect("the message is mounted").0[1];
    let start = top(h);
    turn(h, |h, what| {
        let moved = top(h) - start;
        assert!(moved.abs() < 0.5, "{title}: moved {moved} at {what}");
    });
}

fn assert_follows(h: &mut Harness, title: &str) {
    let before = offset(h);
    turn(h, |_, _| {});
    assert!(from_end(h) < 0.5, "{title}: {} from the end", from_end(h));
    assert!(offset(h) > before + 40.0, "{title}: nothing was followed");
}

#[test]
fn a_reader_a_little_above_the_end_is_not_pulled_down() {
    for (at, size) in SIZES {
        for back in [10.0_f32, 20.0, 40.0] {
            let title = format!("{at} {back}");
            let mut h = open(&format!("follow_up_{at}_{back}"), size);
            wheel(&mut h, back);
            assert!((from_end(&h) - f64::from(back)).abs() < 0.5, "{title}");
            assert_stays(&mut h, &title);
            assert!(!h.rt.state.chats["s1"].at_bottom, "{title}: at the end");
        }
    }
}

#[test]
fn a_reader_at_the_end_is_still_followed() {
    for (at, size) in SIZES {
        let mut h = open(&format!("follow_end_{at}"), size);
        assert_follows(&mut h, at);
        assert!(h.rt.state.chats["s1"].at_bottom, "{at}");
    }
}

#[test]
fn scrolling_back_to_the_end_follows_again() {
    for (at, size) in SIZES {
        let mut h = open(&format!("follow_back_{at}"), size);
        wheel(&mut h, 40.0);
        wheel(&mut h, -100.0);
        assert!(from_end(&h) < 0.5, "{at}: not at the end");
        assert_follows(&mut h, at);
        // Within 16 px of the end is at the end too, once the reader came from farther up.
        let mut h = open(&format!("follow_near_{at}"), size);
        wheel(&mut h, 200.0);
        wheel(&mut h, -190.0);
        assert!(from_end(&h) > 5.0, "{at}: went all the way");
        assert_follows(&mut h, at);
    }
}

#[test]
fn a_finger_and_the_scroll_keys_count_as_the_reader() {
    let mut h = open("follow_touch", PHONE);
    let (x, y) = centre(&h);
    h.rt.touch(1, TouchPhase::Started, x, y, 0.0);
    frames(&mut h, 1);
    for i in 1..=10 {
        h.rt.touch(
            1,
            TouchPhase::Moved,
            x,
            y + i as f32 * 3.0,
            f64::from(i) / 60.0,
        );
        frames(&mut h, 1);
    }
    // A finger that rests before it lifts throws nothing.
    h.rt.touch(1, TouchPhase::Moved, x, y + 30.0, 0.6);
    h.rt.touch(1, TouchPhase::Ended, x, y + 30.0, 0.62);
    frames(&mut h, 90);
    let back = from_end(&h);
    assert!(back > 1.0 && back < 48.0, "dragged {back}");
    assert_stays(&mut h, "touch");

    let mut h = open("follow_keys", WIDE);
    h.rt.click(&bubble_key("m38"));
    frames(&mut h, 30);
    h.rt.key(KeyEvent {
        key: Key::PageUp,
        mods: Mods::default(),
    });
    frames(&mut h, 90);
    assert!(from_end(&h) > 1.0, "the key scrolled nothing");
    assert_stays(&mut h, "keys");
}

#[test]
fn a_sent_message_and_the_jump_button_go_back_to_following() {
    for (at, size) in SIZES {
        let mut h = open(&format!("follow_send_{at}"), size);
        wheel(&mut h, 40.0);
        h.type_text("And the roses?");
        h.enter();
        frames(&mut h, 90);
        assert!(from_end(&h) < 0.5, "{at}: not at the end after sending");
        assert_follows(&mut h, at);

        let mut h = open(&format!("follow_jump_{at}"), size);
        wheel(&mut h, 40.0);
        assert!(h.rect("jump-row").is_none(), "{at}: nothing new yet");
        h.live(Event::UserMessageAdded {
            session_id: "s1".into(),
            message_id: "other".into(),
            content: "From elsewhere.".into(),
            origin_session_id: None,
            origin_title: None,
            via: None,
        });
        frames(&mut h, 90);
        assert!(h.rect("jump-row").is_some(), "{at}: no jump button");
        h.rt.click("jump-row/jump");
        frames(&mut h, 90);
        assert!(from_end(&h) < 0.5, "{at}: the button did not jump");
        assert_follows(&mut h, at);
    }
}
