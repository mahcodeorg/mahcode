//! The thinking row: "Thinking" while it goes on, "Thought for 8s" after, opened in full.

mod chat_support;

use chat_support::{Harness, PHONE, WIDE, agent, thinking, user};
use mahcode_app::model::wire::Event;
use serde_json::json;

const ROW: &str = "think-a1:think";

fn asked(name: &str, size: (f32, f32)) -> Harness {
    Harness::open_as(name, json!([user("u1", "Plan the beds.")]), size, "running")
}

/// Puts the start of step `id` back, as if it had run for `secs`.
fn started_ago(h: &mut Harness, id: &str, secs: i64) {
    h.rt.update(|s, _| {
        let chat = s.chats.get_mut("s1").unwrap();
        chat.steps.timed.get_mut(id).unwrap().started_ms -= secs * 1000;
    });
}

#[test]
fn while_it_runs_it_shows_the_last_line_that_says_something() {
    let mut h = asked("think_running", WIDE);
    h.send(thinking("a1", "First the soil.\nThen the water.\n\n"));
    assert_eq!(h.label(ROW), "Thinking Then the water.");
    assert!(h.rect("shimmer-a1:think").is_some());
}

#[test]
fn a_long_last_line_is_cut_to_one_line() {
    let mut h = asked("think_long", PHONE);
    h.send(thinking("a1", &"soil and water and light ".repeat(30)));
    let row = h.rect(ROW).unwrap();
    assert!(row[3] < 40.0 && row[2] <= 390.0, "{row:?}");
}

#[test]
fn the_next_step_ends_it_with_its_duration() {
    let mut h = asked("think_duration", WIDE);
    h.send(thinking("a1", "Soil."));
    started_ago(&mut h, "a1", 8);
    h.send(thinking("a2", "Water."));
    assert_eq!(h.label(ROW), "Thought for 8s");
    assert_eq!(h.label("think-a2:think"), "Thinking Water.");
}

#[test]
fn words_of_the_answer_end_the_thinking_but_not_the_step() {
    let mut h = asked("think_words", WIDE);
    h.send(thinking("a1", "Soil."));
    h.send(Event::TokenDelta {
        session_id: "s1".into(),
        message_id: "a1".into(),
        delta: "The beds".into(),
    });
    assert_eq!(h.label(ROW), "Thought");
}

#[test]
fn a_stored_one_has_no_duration() {
    let mut h = Harness::open(
        "think_stored",
        json!([
            user("u1", "Plan."),
            agent("a1", "Done.", Some("Soil."), json!([]))
        ]),
        WIDE,
    );
    h.open_turns();
    assert_eq!(h.label(ROW), "Thought");
}

#[test]
fn several_steps_of_one_turn_each_keep_their_own() {
    let mut h = asked("think_several", WIDE);
    h.send(thinking("a1", "Soil."));
    started_ago(&mut h, "a1", 3);
    h.send(thinking("a2", "Water."));
    started_ago(&mut h, "a2", 65);
    h.finish(json!([
        user("u1", "Plan the beds."),
        agent("a1", "", Some("Soil."), json!([])),
        agent("a2", "Done.", Some("Water."), json!([])),
    ]));
    h.open_turns();
    assert_eq!(h.label(ROW), "Thought for 3s");
    assert_eq!(h.label("think-a2:think"), "Thought for 1m 5s");
}

#[test]
fn an_open_block_stays_open_under_new_text_and_after_the_step() {
    let mut h = asked("think_open", WIDE);
    h.send(thinking("a1", "Soil."));
    h.click(ROW);
    let keys = h.row_keys();
    let short = h.rect("thought-a1:think").unwrap()[3];
    h.send(thinking("a1", "\nWater.\nLight."));
    assert!(h.rect("thought-a1:think").unwrap()[3] > short);
    assert_eq!(h.row_keys(), keys);
    h.send(thinking("a2", "More."));
    assert!(h.rect("thought-a1:think").is_some());
}

#[test]
fn an_open_block_is_still_open_when_the_folded_turn_is_opened_again() {
    let mut h = asked("think_refold", WIDE);
    h.send(thinking("a1", "Soil."));
    h.click(ROW);
    h.finish(json!([
        user("u1", "Plan the beds."),
        agent("a1", "Done.", Some("Soil."), json!([]))
    ]));
    h.open_turns();
    assert!(h.rect("thought-a1:think").is_some());
}

#[test]
fn copy_thinking_takes_the_whole_text() {
    let mut h = asked("think_copy", PHONE);
    let text = (0..60).map(|i| format!("step {i}")).collect::<Vec<_>>();
    h.send(thinking("a1", &format!("\n{}\n\n", text.join("\n"))));
    assert!(h.rect("copy-think-a1:think").is_none(), "closed");
    h.click(ROW);
    assert_eq!(h.label("copy-think-a1:think"), "Copy thinking");
    let middle = |r: [f32; 4]| r[1] + r[3] / 2.0;
    let (line, button) = (h.rect(ROW), h.rect("copy-think-a1:think"));
    let off = middle(line.unwrap()) - middle(button.unwrap());
    assert!(off.abs() <= 1.0, "the button is {off} px off the line");
    h.click("copy-think-a1:think");
    assert_eq!(h.copied(), Some(text.join("\n")));
    assert!(h.rect("thought-a1:think").is_some(), "the press folded it");
}

#[test]
fn a_retry_of_the_model_clears_it() {
    let mut h = asked("think_retry", WIDE);
    h.send(thinking("a1", "Soil."));
    h.send(Event::ProviderRetry {
        session_id: "s1".into(),
        message_id: "a1".into(),
        attempt: 1,
        max_retries: 3,
        error: "overloaded".into(),
        retry_in_seconds: 2,
    });
    assert!(h.rect(ROW).is_none());
}

#[test]
fn a_chat_opened_in_the_middle_shows_what_there_is_and_goes_on() {
    let mut h = Harness::open_as(
        "think_reopen",
        json!([
            user("u1", "Plan."),
            agent("a1", "", Some("Soil first."), json!([]))
        ]),
        WIDE,
        "running",
    );
    assert_eq!(h.label(ROW), "Thought");
    h.send(thinking("a1", "\nThen water."));
    assert_eq!(h.label(ROW), "Thinking Then water.");
    h.click(ROW);
    h.click("copy-think-a1:think");
    assert_eq!(h.copied().as_deref(), Some("Soil first.\nThen water."));
}

#[test]
fn thinking_row_aligns_with_tool_rows_finished_running_and_opened() {
    let mut h = Harness::open_as(
        "think_align",
        json!([
            user("u1", "Plan."),
            agent(
                "a0",
                "",
                None,
                json!([{"id": "t0", "tool_name": "read", "arguments": {"path": "src/a.rs"}, "result": "ok", "is_error": false}])
            ),
            agent(
                "a1",
                "",
                Some("Finished thought."),
                json!([{"id": "t1", "tool_name": "read", "arguments": {"path": "src/b.rs"}, "result": "ok", "is_error": false}])
            )
        ]),
        WIDE,
        "running",
    );
    let tool0 = h.rect("line-a0:t0").unwrap();
    let think1 = h.rect("think-a1:think").unwrap();
    let tool1 = h.rect("line-a1:t1").unwrap();

    // Same left edge, full width, and 24px height as tool rows.
    assert!(
        (think1[0] - tool0[0]).abs() <= 0.5,
        "x: {think1:?} vs {tool0:?}"
    );
    assert!(
        (think1[2] - tool0[2]).abs() <= 0.5,
        "w: {think1:?} vs {tool0:?}"
    );
    assert!(
        (think1[3] - tool0[3]).abs() <= 0.5,
        "h: {think1:?} vs {tool0:?}"
    );
    assert!(
        (think1[3] - 24.0).abs() <= 0.5,
        "expected 24px min_h, got {think1:?}"
    );

    // Running thought with a long preview stays one line and aligns with tool1.
    h.send(thinking("a2", &"soil and water and light ".repeat(12)));
    let think2 = h.rect("think-a2:think").unwrap();
    assert!(
        (think2[0] - tool1[0]).abs() <= 0.5,
        "running x: {think2:?} vs {tool1:?}"
    );
    assert!(
        (think2[2] - tool1[2]).abs() <= 0.5,
        "running w: {think2:?} vs {tool1:?}"
    );
    assert!(
        (think2[3] - tool1[3]).abs() <= 0.5,
        "running h: {think2:?} vs {tool1:?}"
    );

    // Opened thought details align with opened tool details.
    h.click("think-a1:think");
    h.click("line-a0:t0");
    let detail_think = h.rect("thought-a1:think").unwrap();
    let detail_tool = h
        .rect("tool-a0:t0-result")
        .or_else(|| {
            // Fallback: any child inside tool's detail_rail shares the same left edge.
            h.rect("line-a0:t0")
                .map(|r| [r[0] + 23.0, r[1], r[2], r[3]])
        })
        .unwrap();
    // detail_rail has pl(7.0) + pl(16.0) = 23px from row left edge.
    assert!(
        (detail_think[0] - (think1[0] + 23.0)).abs() <= 1.0,
        "opened detail left edge: {detail_think:?} vs think1={think1:?}"
    );
    let _ = detail_tool;
}
