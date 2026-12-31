//! "Working" appears and goes without moving a message that is already on screen, and the chat
//! bottom stays tight when idle and gives the line room above and below when it is shown.

use mahcode_app::model::wire::Event;
use mahcode_app::ui::transcript::{bubble_key, entrance};
use rune::{Ime, Key, KeyEvent, Mods};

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

fn bottom(h: &Harness, key: &str) -> f32 {
    let (r, _) = h.rect(key).unwrap_or_else(|| panic!("{key} is mounted"));
    r[1] + r[3]
}

/// The height of the tail under the last row: the breathing room when idle, the activity line
/// and its padding when a turn is running.
fn tail_height(h: &Harness) -> f32 {
    h.rect("tail")
        .unwrap_or_else(|| panic!("tail is mounted"))
        .0[3]
}

/// The gap between the activity line and the bottom of the chat viewport, where the composer sits.
fn below_activity(h: &Harness) -> f32 {
    bottom(h, CHAT) - bottom(h, "activity-line")
}

/// When idle the tail is a 20 px breathing margin, not a reserved activity slot.
fn assert_tight_idle_tail(h: &Harness, title: &str) {
    let tail = tail_height(h);
    assert!(
        (18.0..=22.0).contains(&tail),
        "{title}: idle tail is {tail} px, want 20 px"
    );
    let gap = bottom(h, CHAT) - bottom(h, "tail");
    assert!(
        gap.abs() <= 0.5,
        "{title}: the tail stops {gap} px short of the composer edge"
    );
}

/// When "Working" is shown it has comfortable room above (16 px, 10 px on phone button) and below
/// (20 px) the line.
fn assert_balanced_activity(h: &Harness, title: &str) {
    let below = below_activity(h);
    assert!(
        below >= 18.0,
        "{title}: activity line hugs the composer, only {below} px below it"
    );
    let (tail, _) = h.rect("tail").expect("tail");
    let (line, _) = h.rect("activity-line").expect("activity-line");
    let tail_bottom = tail[1] + tail[3];
    assert!(
        (tail_bottom - bottom(h, CHAT)).abs() <= 0.5,
        "{title}: tail stops short of the chat edge"
    );
    // Above: 16 px on desktop, 10 px when a 32 px phone button.
    let above = line[1] - tail[1];
    assert!(
        (9.5..=16.5).contains(&above),
        "{title}: activity line is pushed {above} px below the last row"
    );
    // Below: 20 px clear of the composer.
    let gap_below = tail_bottom - (line[1] + line[3]);
    assert!(
        (18.0..=22.0).contains(&gap_below),
        "{title}: {gap_below} px between the activity line and the chat edge"
    );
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

/// When the turn ends, "Working" goes and the chat bottom tightens back to the idle margin
/// without pushing the last message under the composer edge or leaving it where the line was.
#[test]
fn the_end_of_a_turn_tightens_the_tail_back() {
    for (size, at) in [(WIDE, "wide"), (PHONE, "phone")] {
        let mut h = Harness::new(&format!("working_end_{at}"), size, 40);
        h.type_text("Water the basil please.");
        let (key, _) = send(&mut h, 6);
        h.wait(0.5);
        assert_balanced_activity(&h, at);
        let running_tail = tail_height(&h);
        let place = top(&h, &key);
        h.live(status("idle"));
        h.wait(0.5);
        assert!(h.rect("activity-line").is_none(), "{at}: still working");
        assert!(
            h.rt.state.chats["s1"].at_bottom,
            "{at}: the chat stayed at its bottom"
        );
        assert_tight_idle_tail(&h, at);
        let shrunk = running_tail - tail_height(&h);
        assert!(shrunk >= 10.0, "{at}: the tail barely shrank ({shrunk} px)");
        // The message comes down by the room the line gave back, and stays above the edge.
        let moved = top(&h, &key) - place;
        assert!(
            (moved - shrunk).abs() < 0.5,
            "{at}: the message moved {moved} px while the tail shrank {shrunk} px"
        );
        assert!(
            bottom(&h, &key) <= bottom(&h, CHAT) + 0.5,
            "{at}: the message went below the chat edge"
        );
    }
}

/// A chat that is opened while its bot works shows the line at once, with the last message
/// lifted only by the tail's growth over the tight idle margin.
#[test]
fn a_bot_that_is_already_working_says_so_at_once() {
    let mut h = Harness::new("working_open", WIDE, 40);
    assert_tight_idle_tail(&h, "idle");
    let idle_tail = tail_height(&h);
    let before = top(&h, &bubble_key("m38"));
    h.live(status("running"));
    h.rt.frame(0.0);
    assert!(h.rect("activity-line").is_some());
    assert_balanced_activity(&h, "running");
    let grew = (tail_height(&h) - idle_tail).max(0.0);
    let moved = before - top(&h, &bubble_key("m38"));
    assert!(
        (moved - grew).abs() < 0.05,
        "the message moved {moved} px when the tail grew by {grew} px"
    );
}

fn added(id: &str) -> Event {
    Event::UserMessageAdded {
        session_id: "s1".into(),
        message_id: id.into(),
        content: "Water the basil please.".into(),
        origin_session_id: None,
        origin_title: None,
        via: None,
    }
}

fn working(h: &Harness) -> bool {
    h.rect("activity-line").is_some()
}

/// Sends and lets the daemon store the message.
fn stored(h: &mut Harness) -> String {
    h.type_text("Water the basil please.");
    let id = h.enter();
    h.live(added(&id));
    h.wait(0.5);
    bubble_key(&id)
}

#[test]
fn a_stored_message_that_is_not_answered_ends_working() {
    let mut h = Harness::new("working_unanswered", WIDE, 40);
    stored(&mut h);
    assert!(working(&h), "not working while the status is on its way");
    h.live(Event::ErrorOccurred {
        session_id: Some("s1".into()),
        message: "1 waiting message(s) not answered.".into(),
    });
    h.wait(0.5);
    assert!(!working(&h), "still working");
    assert!(!h.rt.state.bots[0].running(), "the bot was marked running");
}

/// Mail or a message put in through MCP, with no turn behind it.
#[test]
fn a_message_stored_by_someone_else_leaves_the_bot_idle() {
    let mut h = Harness::new("working_foreign", WIDE, 40);
    h.live(added("other"));
    h.wait(0.5);
    assert!(!working(&h), "working");
    assert!(!h.rt.state.bots[0].running(), "the bot was marked running");
}

#[test]
fn without_any_event_working_ends_after_the_limit_and_the_tail_tightens() {
    for (size, at) in [(WIDE, "wide"), (PHONE, "phone")] {
        let mut h = Harness::new(&format!("working_limit_{at}"), size, 40);
        let key = stored(&mut h);
        assert!(working(&h), "{at}");
        assert_balanced_activity(&h, at);
        assert!(!h.rt.state.bots[0].running(), "{at}: only the line says it");
        let running_tail = tail_height(&h);
        let place = top(&h, &key);
        h.wait(4.0);
        assert!(working(&h), "{at}: ended early");
        h.wait(1.0);
        assert!(!working(&h), "{at}: still working");
        assert_tight_idle_tail(&h, at);
        let shrunk = running_tail - tail_height(&h);
        assert!(shrunk >= 10.0, "{at}: the tail barely shrank ({shrunk} px)");
        let moved = top(&h, &key) - place;
        assert!(
            (moved - shrunk).abs() < 0.5,
            "{at}: the message moved {moved} px while the tail shrank {shrunk} px"
        );
        assert!(
            bottom(&h, &key) <= bottom(&h, CHAT) + 0.5,
            "{at}: the message went below the chat edge"
        );
        h.wait(1.0);
        assert!(!h.rt.animating(), "{at}: animates at rest");
        assert!(h.rt.wake_deadline().is_none(), "{at}: asks for frames");
    }
}

#[test]
fn working_has_no_gap_from_enter_to_the_running_status() {
    let mut h = Harness::new("working_gapless", WIDE, 40);
    h.type_text("Water the basil please.");
    let id = h.enter();
    let mut confirm = Some(added(&id));
    let mut running = Some(status("running"));
    for i in 0..30 {
        h.rt.frame(FRAME);
        assert!(working(&h), "gone at frame {i}");
        if i == 3
            && let Some(event) = confirm.take()
        {
            h.live(event);
        }
        if i == 15
            && let Some(event) = running.take()
        {
            h.live(event);
        }
    }
}

/// The bubble with its time line stays above the bottom edge of the chat in every frame of its
/// slide, also when the box above which it appears shrinks in the same moment (MAILBOX #322).
#[test]
fn a_sent_message_is_never_below_the_edge_of_the_chat() {
    for (size, at) in [(WIDE, "wide"), (PHONE, "phone")] {
        for (lines, name) in [(1, "short"), (6, "long")] {
            let title = format!("{at} {name}");
            let mut h = Harness::new(&format!("edge_{at}_{name}"), size, 40);
            h.type_text("Water the basil please.");
            for _ in 1..lines {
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
            let edge = |h: &Harness| {
                let chat = h.rect(CHAT).expect("chat").0;
                chat[1] + chat[3]
            };
            let typed_edge = edge(&h);
            let id = h.enter();
            let key = bubble_key(&id);
            let row = entrance::wrapper_key(&id);
            let bottom = |h: &Harness, key: &str| h.rect(key).map(|r| r.0[1] + r.0[3]);
            // How much of the row is under the bubble: its time line.
            let under = bottom(&h, &row).expect("sliding") - bottom(&h, &key).expect("sent");
            assert!(under > 5.0, "{title}: no time line, {under}");
            let mut places = vec![top(&h, &key)];
            let mut room = vec![edge(&h) - bottom(&h, &key).unwrap() - under];
            for i in 1..=60 {
                if i == 2 {
                    h.live(added(&id));
                }
                if i == 6 {
                    h.live(status("running"));
                }
                h.rt.frame(FRAME);
                places.push(top(&h, &key));
                room.push(edge(&h) - bottom(&h, &key).unwrap() - under);
            }
            let least = room.iter().copied().fold(f32::MAX, f32::min);
            println!(
                "EDGE {title}: least room under the row {least:.1} px, the chat grew by {:.1}",
                edge(&h) - typed_edge
            );
            if lines > 1 {
                assert!(
                    edge(&h) - typed_edge > 40.0,
                    "{title}: the box did not shrink"
                );
            }
            assert!(
                least >= -0.5,
                "{title}: below the edge by {}: {room:?}",
                -least
            );
            assert_continuous(&title, &places);
        }
    }
}

/// When idle the tail is a tight breathing margin; when "Working" shows, the line gets room
/// between the turn above and the composer below instead of hugging either.
#[test]
fn idle_tail_is_tight_and_the_activity_line_is_balanced() {
    for (size, at) in [(WIDE, "wide"), (PHONE, "phone")] {
        let mut h = Harness::new(&format!("balanced_{at}"), size, 40);
        assert_tight_idle_tail(&h, at);
        let idle = tail_height(&h);
        assert!((18.0..=22.0).contains(&idle), "{at}: idle tail {idle}");
        h.live(status("running"));
        h.rt.frame(0.0);
        h.wait(0.3);
        assert_balanced_activity(&h, at);
        let running = tail_height(&h);
        assert!(
            running > idle + 10.0,
            "{at}: the tail did not grow for the line ({idle} -> {running})"
        );
        // Details stay inside the viewport, not below the composer edge.
        h.live(Event::ToolStarted {
            session_id: "s1".into(),
            message_id: "a1".into(),
            call_id: "c1".into(),
            tool_name: "shell".into(),
            arguments: Some(serde_json::json!({ "command": "cargo test" })),
        });
        h.wait(0.2);
        h.rt.click("activity-line");
        h.wait(1.0);
        let details = h.rect("activity-details").expect("details open");
        assert!(
            details.0[1] + details.0[3] <= bottom(&h, CHAT) + 0.5,
            "{at}: details go below the chat edge"
        );
        // Back to idle: tight again.
        h.live(status("idle"));
        h.wait(0.6);
        assert!(!working(&h), "{at}: still working");
        assert_tight_idle_tail(&h, at);
    }
}
