//! "Working" appears and goes without moving what is already on screen, also while the message
//! that was just sent is still sliding in.

use mahcode_app::model::wire::Event;
use mahcode_app::ui::transcript::bubble_key;

use crate::message_entrance_path::{Harness, PHONE, WIDE};

const CHAT: &str = "chat-s1";
const FRAME: f64 = 1.0 / 60.0;

fn status(status: &str) -> Event {
    Event::SessionStatusChanged {
        session_id: "s1".into(),
        status: status.into(),
    }
}

fn top(h: &Harness, key: &str) -> f32 {
    h.rect(key).unwrap_or_else(|| panic!("{key} is mounted")).0[1]
}

/// Sends with Enter, lets the daemon store the message and mark the bot running `after` frames
/// later, and returns where the bubble was in every frame.
fn send(h: &mut Harness, after: usize) -> (String, Vec<f32>) {
    let id = h.enter();
    let key = bubble_key(&id);
    let mut places = vec![top(h, &key)];
    for i in 1..=40 {
        if i == 2 {
            h.live(Event::UserMessageAdded {
                session_id: "s1".into(),
                message_id: id.clone(),
                content: "Water the basil please.".into(),
                origin_session_id: None,
                origin_title: None,
                via: None,
            });
        }
        if i == after {
            h.live(status("running"));
            h.rt.frame(0.0);
            places.push(top(h, &key));
        }
        h.rt.frame(FRAME);
        places.push(top(h, &key));
    }
    assert!(h.rect("activity-line").is_some(), "no \"Working\"");
    (key, places)
}

/// No step is larger than the slide's own, and none goes back down.
fn assert_continuous(title: &str, places: &[f32]) {
    for (i, pair) in places.windows(2).enumerate() {
        let step = pair[0] - pair[1];
        assert!(
            (-0.05..=3.0).contains(&step),
            "{title}: a step of {step} px at frame {}: {places:?}",
            i + 1
        );
    }
}

#[test]
fn working_does_not_move_a_message_that_is_sliding_in() {
    for (size, at) in [(WIDE, "wide"), (PHONE, "phone")] {
        for ms in [80, 120, 150] {
            let mut h = Harness::new(&format!("working_{at}_{ms}"), size, 40);
            h.type_text("Water the basil please.");
            let (_, places) = send(&mut h, (ms as f64 / 1000.0 / FRAME).round() as usize);
            assert!(places[0] - places.last().unwrap() > 20.0, "{places:?}");
            assert_continuous(&format!("{at} {ms} ms"), &places);
        }
    }
}

#[test]
fn without_motion_working_does_not_move_the_message_at_all() {
    for (name, reduced) in [("working_off", false), ("working_reduced", true)] {
        for (size, at) in [(WIDE, "wide"), (PHONE, "phone")] {
            let mut h = Harness::new(&format!("{name}_{at}"), size, 40);
            if reduced {
                h.rt.set_system_reduced_motion(true);
            } else {
                h.rt.update(|s, _| s.set_message_animations(false));
            }
            h.type_text("Water the basil please.");
            let (_, places) = send(&mut h, 6);
            for place in &places {
                assert!((place - places[0]).abs() < 0.05, "{name} {at}: {places:?}");
            }
        }
    }
}

#[test]
fn the_end_of_a_turn_moves_nothing() {
    for (size, at) in [(WIDE, "wide"), (PHONE, "phone")] {
        let mut h = Harness::new(&format!("working_end_{at}"), size, 40);
        h.type_text("Water the basil please.");
        let (key, _) = send(&mut h, 6);
        h.wait(0.5);
        let (place, scroll) = (top(&h, &key), h.rt.scroll_offset_f64(CHAT));
        h.live(status("idle"));
        h.wait(0.5);
        assert!(h.rect("activity-line").is_none(), "{at}: still working");
        assert_eq!(h.rt.scroll_offset_f64(CHAT), scroll, "{at}");
        assert!((top(&h, &key) - place).abs() < 0.05, "{at}");
    }
}

/// A chat that is opened while its bot works shows the line at once.
#[test]
fn a_bot_that_is_already_working_says_so_at_once() {
    let mut h = Harness::new("working_open", WIDE, 40);
    let before = top(&h, &bubble_key("m38"));
    h.live(status("running"));
    h.rt.frame(0.0);
    assert!(h.rect("activity-line").is_some());
    assert!((top(&h, &bubble_key("m38")) - before).abs() < 0.05);
}
