//! What thinking costs: no layer, no frames once it is over, only its own row laid out, and the
//! reader is left where they are.

mod chat_support;

use chat_support::{Harness, PHONE, WIDE, agent, thinking, user};
use serde_json::{Value, json};

const CHAT: &str = "chat-s1";

fn history() -> Vec<Value> {
    let mut messages: Vec<Value> = Vec::new();
    for i in 0..30 {
        messages.push(user(&format!("u{i}"), &format!("Question {i} about beds.")));
        messages.push(agent(
            &format!("m{i}"),
            &format!("Answer {i}."),
            None,
            json!([]),
        ));
    }
    messages.push(user("last", "Plan it."));
    messages
}

/// The history once the turn that thought `thought` is over.
fn stored(thought: &str) -> Value {
    let mut messages = history();
    messages.push(agent("a1", "Planned.", Some(thought), json!([])));
    json!(messages)
}

fn long_chat(name: &str, size: (f32, f32)) -> Harness {
    let messages = history();
    let mut h = Harness::open_as(name, json!(messages), size, "running");
    h.wait(1.0);
    h
}

fn from_end(h: &Harness) -> f64 {
    h.rt.scroll_max_f64(CHAT).unwrap().1 - h.rt.scroll_offset_f64(CHAT).unwrap().1
}

#[test]
fn the_shimmer_draws_no_layer() {
    let mut h = long_chat("think_layer", WIDE);
    h.send(thinking("a1", "Soil."));
    // The new row's one-off entrance is over.
    h.wait(1.0);
    for _ in 0..60 {
        h.rt.frame(1.0 / 60.0);
        assert!(!h.rt.has_layer_effects_in_chunks());
    }
    assert!(h.rt.animating());
}

#[test]
fn nothing_is_drawn_at_rest_after_the_end() {
    let mut h = long_chat("think_rest", WIDE);
    h.send(thinking("a1", "Soil."));
    h.wait(0.5);
    h.finish(stored("Soil."));
    h.wait(2.0);
    assert_eq!(h.run(2.0), 0);
}

#[test]
fn reduce_motion_stops_the_shimmer() {
    let mut h = long_chat("think_reduced", WIDE);
    h.rt.set_system_reduced_motion(true);
    h.send(thinking("a1", "Soil."));
    h.wait(2.0);
    assert!(h.rect("shimmer-a1:think").is_none());
    assert!(!h.rt.animating());
}

#[test]
fn a_row_scrolled_off_screen_stops_the_shimmer() {
    let mut h = long_chat("think_offscreen", PHONE);
    h.send(thinking("a1", "Soil."));
    h.wait(0.5);
    let chat = h.rect(CHAT).unwrap();
    h.rt.wheel(chat[0] + chat[2] / 2.0, chat[1] + chat[3] / 2.0, 3000.0);
    h.wait(3.0);
    assert!(h.rect("shimmer-a1:think").is_none());
    assert!(!h.rt.animating(), "something still loops");
}

#[test]
fn a_delta_lays_out_little_more_than_its_row() {
    let mut h = long_chat("think_layout", WIDE);
    h.send(thinking("a1", "Soil."));
    h.click("think-a1:think");
    h.wait(1.0);
    let whole = h.rt.stats.layout_total_nodes;
    h.send(thinking("a1", " And water."));
    let visited = h.rt.stats.layout_solver_visits;
    println!("{visited} of {whole}");
    assert!(
        visited < whole / 2,
        "{visited} of {whole} nodes were solved"
    );
}

#[test]
fn a_reader_above_an_open_block_stays_where_they_are() {
    for (at, size) in [("wide", WIDE), ("phone", PHONE)] {
        let mut h = long_chat(&format!("think_up_{at}"), size);
        h.send(thinking("a1", "Soil."));
        h.click("think-a1:think");
        let chat = h.rect(CHAT).unwrap();
        h.rt.wheel(chat[0] + chat[2] / 2.0, chat[1] + chat[3] / 2.0, 200.0);
        h.wait(2.0);
        let top = |h: &Harness| h.rect("bubble-u28").unwrap()[1];
        let before = top(&h);
        for i in 0..8 {
            h.send(thinking("a1", &format!("\nline {i}")));
            h.wait(0.1);
            assert!((top(&h) - before).abs() < 0.5, "{at}: moved");
        }
        h.finish(stored("Soil."));
        h.wait(1.0);
        assert!(from_end(&h) > 1.0, "{at}: pulled to the end");
    }
}

#[test]
fn a_reader_at_the_end_is_followed_under_an_open_block() {
    let mut h = long_chat("think_follow", WIDE);
    h.send(thinking("a1", "Soil."));
    h.click("think-a1:think");
    h.wait(1.0);
    // Opening held the line where it was; the reader goes back to the end.
    let chat = h.rect(CHAT).unwrap();
    h.rt.wheel(chat[0] + chat[2] / 2.0, chat[1] + chat[3] / 2.0, -5000.0);
    h.wait(2.0);
    assert!(from_end(&h) < 0.5);
    for i in 0..30 {
        h.send(thinking("a1", &format!("\nline {i}")));
        h.wait(0.05);
    }
    h.wait(1.0);
    assert!(from_end(&h) < 0.5, "{} from the end", from_end(&h));
}
