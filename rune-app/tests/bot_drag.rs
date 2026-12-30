//! Drag-to-reorder of bot rows with real pointer, wheel, touch and key events.

use std::sync::mpsc;

use mahcode_app::model::overview::types::BotDetails;
use mahcode_app::model::sidebar::types::{Project, UiState, Workspace, WorkspaceKind};
use mahcode_app::model::socket::Incoming;
use mahcode_app::model::types::Bot;
use mahcode_app::model::wire::{Event, ServerMessage};
use mahcode_app::ui::{self, Reply, Request, State};
use rune::{App, AppSpec, Env, Key, KeyEvent, Mods, Runtime, TouchPhase};

const SIZE: (f32, f32) = (1200.0, 620.0);

fn bot(n: usize, personal: bool) -> Bot {
    Bot {
        id: format!("b{n:02}"),
        session_id: format!("s{n:02}"),
        name: format!("Bot {n:02}"),
        kind: if personal { "personal" } else { "project" }.to_owned(),
        // Every third row has a role line, so the rows differ in height.
        description: if n % 3 == 1 {
            "Waters the plants".into()
        } else {
            String::new()
        },
        created_at: n as i64,
        details: BotDetails {
            project_id: if personal {
                format!("own{n}")
            } else {
                "p1".into()
            },
            ..Default::default()
        },
        ..Bot::default()
    }
}

struct Harness {
    rt: Runtime<State>,
    requests: mpsc::Receiver<Request>,
    clock: f64,
}

fn harness(bots: usize) -> Harness {
    let (tx, requests) = mpsc::channel();
    let mut state = State::new("test".to_owned(), tx);
    state.sidebar.store.projects = vec![Project {
        id: "p1".to_owned(),
        name: "garden".to_owned(),
        ..Project::default()
    }];
    state.sidebar.store.projects_loaded = true;
    state.sidebar.store.workspaces.insert(
        "p1".to_owned(),
        vec![Workspace {
            id: "w1".to_owned(),
            project_id: "p1".to_owned(),
            kind: WorkspaceKind::Primary,
            name: "garden".to_owned(),
            ..Workspace::default()
        }],
    );
    state.apply(Reply::Bots(Ok((1..=bots).map(|n| bot(n, false)).collect())));
    let spec = AppSpec::without_init("test", SIZE, ui::view);
    let rt = App::new(spec)
        .init(move || state)
        .headless_runtime(SIZE, Env::new(true, 1.0));
    let mut h = Harness {
        rt,
        requests,
        clock: 0.0,
    };
    h.run(20);
    h
}

impl Harness {
    fn run(&mut self, frames: usize) {
        for _ in 0..frames {
            self.clock += 1.0 / 60.0;
            self.rt.frame(1.0 / 60.0);
        }
    }

    fn rect(&self, key: &str) -> [f32; 4] {
        self.rt
            .presented(key)
            .unwrap_or_else(|| panic!("missing {key}"))
            .0
    }

    fn row(&self, n: usize) -> [f32; 4] {
        self.rect(&format!("bot-wrap-b{n:02}"))
    }

    fn middle(&self, n: usize) -> (f32, f32) {
        let r = self.row(n);
        (r[0] + 120.0, r[1] + r[3] / 2.0)
    }

    fn order(&self) -> Vec<usize> {
        self.rt
            .state
            .bots
            .iter()
            .map(|b| b.id[1..].parse().unwrap())
            .collect()
    }

    fn press(&mut self, x: f32, y: f32) {
        self.rt.pointer_move(x, y);
        self.rt.pointer_down(x, y);
        self.run(1);
    }

    /// Moves in steps, as a hand does.
    fn move_from(&mut self, x: f32, from: f32, to: f32) {
        for step in 1..=8 {
            self.rt
                .pointer_move(x, from + (to - from) * step as f32 / 8.0);
            self.run(1);
        }
        self.run(2);
    }

    fn release(&mut self, x: f32, y: f32) {
        self.rt.pointer_up(x, y);
        self.run(1);
    }

    fn touch(&mut self, phase: TouchPhase, x: f32, y: f32) {
        self.rt.touch(1, phase, x, y, self.clock);
        self.run(1);
    }

    fn escape(&mut self) {
        self.rt.key(KeyEvent {
            key: Key::Escape,
            mods: Mods::default(),
        });
        self.run(2);
    }
}

#[test]
fn a_press_neither_lifts_the_row_nor_counts_as_a_drag() {
    let mut h = harness(4);
    let (x, y) = h.middle(2);
    h.press(x, y);
    assert!(h.rt.state.sidebar.drag.is_none());
    h.rt.pointer_move(x, y + 3.0);
    h.run(1);
    assert!(h.rt.state.sidebar.drag.is_none());
    h.release(x, y + 3.0);
    assert_eq!(h.rt.state.selected_bot_id(), Some("b02"));
    assert_eq!(h.order(), [1, 2, 3, 4]);
}

#[test]
fn a_drag_shows_the_slot_reorders_and_selects_nothing() {
    let mut h = harness(4);
    let (x, y1) = h.middle(1);
    let (_, y3) = h.middle(3);
    h.press(x, y1);
    h.move_from(x, y1, y3 + 10.0);
    assert!(h.rt.presented("bot-drop-slot").is_some());
    let slot = h.rect("bot-drop-slot");
    let lifted = h.row(1);
    // The lifted row is under the pointer, where it was grabbed.
    assert!((lifted[1] - (y3 + 10.0 - lifted[3] / 2.0)).abs() < 1.0);
    h.release(x, y3 + 10.0);
    h.run(40);
    assert!(h.rt.state.sidebar.drag.is_none());
    assert!(h.rt.state.sidebar.settle.is_none());
    assert_eq!(h.order(), [2, 3, 1, 4]);
    assert_eq!(h.rt.state.selected_bot_id(), None);
    assert!(h.rt.presented("bot-drop-slot").is_none());
    let landed = h.row(1);
    assert!((landed[1] - slot[1]).abs() < 1.0, "{landed:?} {slot:?}");
    assert!((landed[3] - lifted[3]).abs() < 0.5);
}

#[test]
fn neighbours_make_exactly_the_room_the_lifted_row_takes() {
    let mut h = harness(5);
    // Both a row with a role line and one without are 64 px tall, matching the web.
    let tall = h.row(1);
    assert!(
        (tall[3] - 64.0).abs() < 0.5 && (h.row(2)[3] - 64.0).abs() < 0.5,
        "{tall:?} {:?}",
        h.row(2)
    );
    let before = [h.row(2)[1], h.row(3)[1], h.row(4)[1]];
    let gap = h.row(2)[1] - tall[1] - tall[3];
    let (x, y1) = h.middle(1);
    let (_, y3) = h.middle(3);
    h.press(x, y1);
    h.move_from(x, y1, y3 + 12.0);
    h.run(60);
    let after = [h.row(2)[1], h.row(3)[1], h.row(4)[1]];
    let room = tall[3] + gap;
    assert!(
        (before[0] - after[0] - room).abs() < 1.0,
        "{before:?} {after:?}"
    );
    assert!(
        (before[1] - after[1] - room).abs() < 1.0,
        "{before:?} {after:?}"
    );
    assert!((before[2] - after[2]).abs() < 1.0, "{before:?} {after:?}");
}

#[test]
fn nothing_jumps_when_the_row_is_let_go() {
    let mut h = harness(5);
    let (x, y1) = h.middle(1);
    let (_, y3) = h.middle(3);
    h.press(x, y1);
    h.move_from(x, y1, y3 + 25.0);
    h.run(60);
    let held: Vec<f32> = (1..=5).map(|n| h.row(n)[1]).collect();
    h.rt.pointer_up(x, y3 + 25.0);
    let mut last = held.clone();
    for frame in 0..40 {
        h.run(1);
        let now: Vec<f32> = (1..=5).map(|n| h.row(n)[1]).collect();
        for (i, (a, b)) in last.iter().zip(&now).enumerate() {
            let limit = if i == 0 { 12.0 } else { 0.5 };
            assert!(
                (a - b).abs() <= limit,
                "frame {frame}: row {} jumped from {a} to {b} (held {held:?})",
                i + 1
            );
        }
        last = now;
    }
}

#[test]
fn a_long_list_scrolls_and_the_row_stays_under_the_pointer() {
    let mut h = harness(24);
    let top_before = h.row(2)[1];
    let (x, y1) = h.middle(2);
    let grab = y1 - h.row(2)[1];
    h.press(x, y1);
    // The status bar (24 px) and sidebar footer (41 px) sit at the bottom; the list ends above them.
    let low = SIZE.1 - 6.0 - 24.0 - 41.0;
    h.move_from(x, y1, low);
    let mut scrolled = 0.0;
    for _ in 0..90 {
        h.run(1);
        scrolled = top_before - h.row(3)[1];
        // The lifted row keeps its place under the pointer while the list moves, short of it
        // only once the section has no more rows below.
        let lifted = h.row(2);
        let short = (low - grab) - lifted[1];
        assert!(
            (-1.0..40.0).contains(&short),
            "lifted {lifted:?}, pointer {low}, grab {grab}"
        );
    }
    assert!(scrolled > 300.0, "scrolled {scrolled}");
    // Let go in the middle of the window: it lands among the rows that are there now.
    h.move_from(x, low, 300.0);
    let slot = h.rect("bot-drop-slot");
    assert!(
        (slot[1]..slot[1] + slot[3]).contains(&300.0),
        "the slot {slot:?} is not under the pointer"
    );
    h.release(x, 300.0);
    h.run(40);
    assert!(
        (h.row(2)[1] - slot[1]).abs() < 1.0,
        "{:?} {slot:?}",
        h.row(2)
    );
    assert!(h.order()[10..].contains(&2), "{:?}", h.order());
}

#[test]
fn a_drag_with_the_pointer_over_the_status_bar_still_scrolls_and_goes_under_it() {
    let mut h = harness(24);
    let top_before = h.row(2)[1];
    let (x, y1) = h.middle(2);
    h.press(x, y1);
    // The window's last 6 px are the status bar's now.
    let low = SIZE.1 - 6.0;
    h.move_from(x, y1, low);
    let bar_top = SIZE.1 - 24.0;
    let mut scrolled = 0.0;
    for _ in 0..90 {
        h.run(1);
        scrolled = top_before - h.row(3)[1];
        let lifted = h.row(2);
        // The row follows the pointer into the bar's strip, but only under it: the bar is
        // drawn after the window's body and keeps its place.
        assert!(
            lifted[1] < bar_top,
            "the row {lifted:?} is below the bar at {bar_top}"
        );
        assert_eq!(h.rect("status-bar")[1], bar_top);
    }
    assert!(scrolled > 300.0, "scrolled {scrolled}");
    h.move_from(x, low, 300.0);
    h.release(x, 300.0);
    h.run(40);
}

#[test]
fn the_wheel_moves_the_list_under_a_row_that_stays_put() {
    let mut h = harness(24);
    let (x, y) = h.middle(3);
    h.press(x, y);
    h.move_from(x, y, y + 40.0);
    let held = h.row(3)[1];
    let other = h.row(8)[1];
    h.rt.wheel(x, y + 40.0, -200.0);
    h.run(40);
    let moved = other - h.row(8)[1];
    if moved.abs() < 50.0 {
        h.rt.wheel(x, y + 40.0, 400.0);
        h.run(40);
    }
    assert!((other - h.row(8)[1]).abs() > 50.0, "the wheel did nothing");
    assert!((h.row(3)[1] - held).abs() < 2.0, "{held} {}", h.row(3)[1]);
}

#[test]
fn escape_puts_the_row_back() {
    let mut h = harness(4);
    let home = h.row(1);
    let (x, y) = h.middle(1);
    let (_, y3) = h.middle(3);
    h.press(x, y);
    h.move_from(x, y, y3);
    h.escape();
    h.release(x, y3);
    h.run(40);
    assert!(h.rt.state.sidebar.drag.is_none());
    assert_eq!(h.order(), [1, 2, 3, 4]);
    assert_eq!(h.rt.state.selected_bot_id(), None);
    assert!((h.row(1)[1] - home[1]).abs() < 0.5);
}

#[test]
fn an_order_changed_elsewhere_during_a_drag_is_followed() {
    let mut h = harness(4);
    let (x, y) = h.middle(1);
    h.press(x, y);
    h.move_from(x, y, y + 20.0);
    h.rt.update(|st, _| {
        st.live(Incoming::Messages(vec![ServerMessage::Event(
            Event::UiStateChanged {
                revision: Some(5),
                state: Some(UiState {
                    revision: 5,
                    bot_order: ["b04", "b03", "b02", "b01"].map(String::from).to_vec(),
                    ..UiState::default()
                }),
            },
        )]));
    });
    h.run(2);
    // The dragged bot is now last; the pointer asks for the top.
    let top = h.row(4)[1];
    h.move_from(x, y + 20.0, top + 20.0);
    h.release(x, top + 20.0);
    h.run(40);
    assert_eq!(h.order(), [1, 4, 3, 2]);
}

#[test]
fn a_bot_removed_during_its_drag_ends_the_drag() {
    let mut h = harness(4);
    let (x, y) = h.middle(2);
    h.press(x, y);
    h.move_from(x, y, y + 60.0);
    h.rt.update(|st, _| {
        st.apply(Reply::Bots(Ok(vec![
            bot(1, false),
            bot(3, false),
            bot(4, false),
        ])));
    });
    h.run(3);
    h.rt.pointer_move(x, y + 80.0);
    h.run(2);
    h.release(x, y + 80.0);
    h.run(10);
    assert!(h.rt.state.sidebar.drag.is_none());
    assert_eq!(h.order(), [1, 3, 4]);
    assert!(h.rt.state.pending_moves.is_empty());
}

#[test]
fn a_swipe_over_the_rows_scrolls_and_drags_nothing() {
    let mut h = harness(24);
    let before = h.row(4)[1];
    let (x, y) = h.middle(4);
    h.touch(TouchPhase::Started, x, y);
    for step in 1..=10 {
        h.touch(TouchPhase::Moved, x, y - 20.0 * step as f32);
    }
    h.touch(TouchPhase::Ended, x, y - 200.0);
    h.run(30);
    assert!(before - h.row(4)[1] > 100.0, "{before} {}", h.row(4)[1]);
    assert!(h.rt.state.sidebar.drag.is_none());
    assert!(h.rt.state.sidebar.menu.is_none());
    assert_eq!(h.order(), (1..=24).collect::<Vec<_>>());
    assert_eq!(h.rt.state.selected_bot_id(), None);
}

#[test]
fn a_held_finger_that_lifts_opens_the_menu() {
    let mut h = harness(4);
    let (x, y) = h.middle(2);
    h.touch(TouchPhase::Started, x, y);
    h.run(45);
    h.touch(TouchPhase::Ended, x, y);
    h.run(10);
    let menu = h.rt.state.sidebar.menu.as_ref().expect("menu");
    assert_eq!(menu.bot_id, "b02");
    assert!(h.rt.presented("bot-action-menu").is_some());
    assert!(h.rt.state.sidebar.drag.is_none());
    assert_eq!(h.rt.state.selected_bot_id(), None);
}

#[test]
fn a_held_finger_that_moves_drags_the_row() {
    let mut h = harness(8);
    let (x, y) = h.middle(1);
    let (_, y3) = h.middle(3);
    let below = h.row(6)[1];
    h.touch(TouchPhase::Started, x, y);
    h.run(45);
    for step in 1..=10 {
        let at = y + (y3 + 10.0 - y) * step as f32 / 10.0;
        h.touch(TouchPhase::Moved, x, at);
    }
    h.run(5);
    assert!(h.rt.state.sidebar.menu.is_none());
    assert!(h.rt.presented("bot-drop-slot").is_some());
    // The list did not pan under the finger.
    assert!((h.row(6)[1] - below).abs() < 1.0);
    h.touch(TouchPhase::Ended, x, y3 + 10.0);
    h.run(40);
    assert_eq!(h.order(), [2, 3, 1, 4, 5, 6, 7, 8]);
    assert!(h.rt.state.sidebar.menu.is_none());
}

#[test]
fn a_drop_saves_the_order_once() {
    let mut h = harness(4);
    while h.requests.try_recv().is_ok() {}
    let (x, y) = h.middle(4);
    let (_, y1) = h.middle(1);
    h.press(x, y);
    h.move_from(x, y, y1 - 10.0);
    h.release(x, y1 - 10.0);
    let saves: Vec<Request> = std::iter::from_fn(|| h.requests.try_recv().ok())
        .filter(|r| matches!(r, Request::SaveBotOrder { .. }))
        .collect();
    assert_eq!(saves.len(), 1);
    assert_eq!(h.order(), [4, 1, 2, 3]);
}
