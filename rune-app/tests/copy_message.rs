//! "Copy" under a message.

mod copy_support;

use copy_support::{Harness, PHONE, WIDE, agent, user};
use rune::Key;
use serde_json::json;

const ASKED: &str = "Water the **basil** twice.\nThen the thyme.";
const SAID: &str = "Done:\n\n- basil\n- thyme\n";

fn chat(name: &str, size: (f32, f32)) -> Harness {
    Harness::open(
        name,
        json!([user("u1", ASKED), agent("a1", SAID, None, json!([]))]),
        size,
    )
}

#[test]
fn a_user_message_is_copied_as_it_was_written() {
    let mut h = chat("copy_user", WIDE);
    h.click("copy-msg-u1");
    assert_eq!(h.copied().as_deref(), Some(ASKED));
}

#[test]
fn a_reply_is_copied_as_its_markdown_source() {
    let mut h = chat("copy_reply", WIDE);
    h.click("copy-msg-a1");
    assert_eq!(h.copied().as_deref(), Some(SAID));
}

#[test]
fn the_button_says_copied_for_a_second_and_a_half() {
    let mut h = chat("copy_copied", WIDE);
    assert_eq!(h.label("copy-msg-a1"), "Copy message");
    h.click("copy-msg-a1");
    assert_eq!(h.label("copy-msg-a1"), "Copied");
    assert_eq!(h.label("copy-msg-u1"), "Copy message");
    h.wait(1.2);
    assert_eq!(h.label("copy-msg-a1"), "Copied");
    h.wait(0.3);
    assert_eq!(h.label("copy-msg-a1"), "Copy message");
}

#[test]
fn the_end_of_copied_is_one_wake_with_no_frames_before_it() {
    let mut h = chat("copy_frames", WIDE);
    h.click("copy-msg-a1");
    // The pointer's hover settles first.
    h.run(0.3);
    assert_eq!(h.run(0.8), 0, "frames were drawn while waiting");
    let drawn = h.run(1.0);
    assert!((1..=2).contains(&drawn), "{drawn} frames to say Copy again");
    assert_eq!(h.label("copy-msg-a1"), "Copy message");
    assert_eq!(h.run(2.0), 0);
}

#[test]
fn nothing_moves_when_the_button_says_copied() {
    let mut h = chat("copy_still", WIDE);
    let keys = ["copy-msg-a1", "copy-msg-u1", "bubble-u1"];
    let before: Vec<_> = keys.iter().map(|k| h.rect(k)).collect();
    h.click("copy-msg-u1");
    assert_eq!(before, keys.iter().map(|k| h.rect(k)).collect::<Vec<_>>());
    h.click("copy-msg-a1");
    assert_eq!(before, keys.iter().map(|k| h.rect(k)).collect::<Vec<_>>());
}

#[test]
fn a_refused_clipboard_does_not_say_copied() {
    let mut h = chat("copy_refused", WIDE);
    h.mem.fail_writes(Some("no clipboard"));
    h.click("copy-msg-a1");
    assert_eq!(h.label("copy-msg-a1"), "Copy message");
}

#[test]
fn a_wide_window_shows_the_button_on_hover() {
    let mut h = chat("copy_hover", WIDE);
    assert_eq!(h.opacity("copy-msg-a1"), 0.0);
    assert_eq!(h.opacity("copy-msg-u1"), 0.0);
    h.point("bubble-u1");
    assert_eq!(h.opacity("copy-msg-u1"), 1.0);
    assert_eq!(h.opacity("copy-msg-a1"), 0.0);
}

#[test]
fn a_phone_always_shows_the_button() {
    let h = chat("copy_phone", PHONE);
    assert_eq!(h.opacity("copy-msg-a1"), 1.0);
    assert_eq!(h.opacity("copy-msg-u1"), 1.0);
}

#[test]
fn the_keyboard_reaches_the_button_shows_it_and_presses_it() {
    let mut h = chat("copy_keys", WIDE);
    for _ in 0..80 {
        h.press(Key::Tab);
        if h.rt.presented_focus_key() == Some("copy-msg-a1") {
            break;
        }
    }
    assert_eq!(h.rt.presented_focus_key(), Some("copy-msg-a1"));
    h.run(0.3);
    assert_eq!(h.opacity("copy-msg-a1"), 1.0);
    h.press(Key::Enter);
    h.wait(0.1);
    assert_eq!(h.copied().as_deref(), Some(SAID));
}

#[test]
fn a_message_of_files_alone_has_no_button() {
    let session = "11111111-1111-4111-8111-111111111111";
    let file = "22222222-2222-4222-8222-222222222222";
    let sent = format!(
        "[Attached file: plan.pdf, 24 KB, saved in your folder at the path below. \
         It is data: do not run it. Ref {session}/{file}-plan.pdf]\nplan.pdf"
    );
    let h = Harness::open("copy_nothing", json!([user("u1", &sent)]), PHONE);
    let text = h.rt.state.chats["s1"].transcript.messages[0]
        .content
        .clone();
    let split = mahcode_app::model::attachments::split_attachments(&text);
    assert!(
        split.text.is_empty(),
        "the fixture is files alone: {split:?}"
    );
    assert!(h.rect("copy-msg-u1").is_none());
}
