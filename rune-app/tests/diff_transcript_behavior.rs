//! Headless Runtime behavioral tests for transcript diff cards (items 9–15).

mod support;

use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};
use std::time::Duration;

use mahcode_app::loader;
use mahcode_app::model::rows::RowKind;
use mahcode_app::model::socket::Incoming;
use mahcode_app::model::source::Source;
use mahcode_app::model::types::Page;
use mahcode_app::model::wire::{Event, ServerMessage};
use mahcode_app::ui::kit::diff::DIFF_PREVIEW_ROWS;
use mahcode_app::ui::{self, Reply, Request, State};
use rune::{App, AppSpec, Env, Key, KeyEvent, Runtime};
use serde_json::{Value, json};

fn write_fixtures(name: &str, messages: Value) -> Source {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    std::fs::create_dir_all(&dir).unwrap();
    let bots = json!([
        {"id": "b1", "session_id": "s1", "name": "Builder", "description": "Writes code",
         "icon": "avatar:201", "status": "idle"}
    ]);
    std::fs::write(dir.join("bots.json"), bots.to_string()).unwrap();
    std::fs::write(dir.join("m_s1.json"), messages.to_string()).unwrap();
    Source::Fixtures(dir)
}

struct Harness {
    rt: Runtime<State>,
    requests: Receiver<Request>,
    source: Source,
}

impl Harness {
    fn open(name: &str, messages: Value, size: (f32, f32)) -> Self {
        let source = write_fixtures(name, messages);
        let (tx, requests) = mpsc::channel();
        let mut state = State::new(source.name(), tx);
        state.retry();
        loader::serve_pending(&mut state, &requests, &source);
        state.select("b1");
        loader::serve_pending(&mut state, &requests, &source);
        let mut spec = AppSpec::without_init("test", size, ui::view);
        spec.poll = Some(ui::poll);
        let rt = App::new(spec)
            .init(move || state)
            .headless_runtime(size, Env::new(true, 1.0));
        let mut h = Self {
            rt,
            requests,
            source,
        };
        h.serve();
        h
    }

    fn serve(&mut self) {
        let asked: Vec<Request> = self.requests.try_iter().collect();
        for req in asked {
            if let Some(reply) = loader::fetch(&self.source, req) {
                self.rt.update(|s, _| s.apply(reply));
            }
        }
        self.rt.frame(1.0 / 60.0);
    }

    fn open_all_turns(&mut self) {
        let mut changed = false;
        self.rt.update(|s, _| {
            let folds: Vec<String> = s
                .chats
                .get("s1")
                .map(|c| {
                    c.rows
                        .iter()
                        .filter_map(|r| match &r.kind {
                            RowKind::Turn {
                                fold, open: false, ..
                            } => Some(fold.clone()),
                            _ => None,
                        })
                        .collect()
                })
                .unwrap_or_default();
            for f in folds {
                s.toggle_turn(&f);
                changed = true;
            }
        });
        if changed {
            self.rt.frame(1.0 / 60.0);
        }
    }

    fn rect(&self, key: &str) -> Option<[f32; 4]> {
        self.rt
            .presented(key)
            .map(|(r, _)| [r[0], r[1], r[2], r[3]])
            .filter(|r| r[2] > 0.0)
    }

    fn send_event(&mut self, event: Event) {
        let msg = ServerMessage::Event(event);
        self.rt.update(|s, _| s.live(Incoming::Messages(vec![msg])));
        self.rt.frame(1.0 / 60.0);
    }

    fn settle_frames(&mut self) {
        for _ in 0..40 {
            self.rt.frame(1.0 / 60.0);
        }
    }

    fn wait_bg_diffs(&mut self) {
        for _ in 0..200 {
            let landed = self.rt.state.diff_ui.cache.borrow_mut().drain();
            self.rt.frame(1.0 / 60.0);
            if landed {
                return;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("background diff did not finish in time");
    }
}

fn msg(id: &str, role: &str, content: &str, tool_calls: Value) -> Value {
    json!({
        "id": id,
        "role": role,
        "content": content,
        "created_at": "2026-12-20T10:00:00Z",
        "tool_calls": tool_calls,
    })
}

fn lines(prefix: &str, n: usize) -> String {
    (1..=n)
        .map(|i| format!("{prefix}_{i} = {i};"))
        .collect::<Vec<_>>()
        .join("\n")
}

// 9. Live message replaced by its stored one keeps closed, raw, and show-all.
#[test]
fn live_message_replaced_by_stored_keeps_closed_raw_and_show_all() {
    let content = lines("let v", 120);
    let msgs = json!([msg("m1", "user", "Write long file", json!([]))]);
    let mut h = Harness::open("diff_keep_state_stored", msgs, (960.0, 1400.0));

    h.send_event(Event::ToolStarted {
        session_id: "s1".into(),
        message_id: "live-m1".into(),
        call_id: "live-s".into(),
        tool_name: "write".into(),
        arguments: Some(json!({"path": "src/big.rs", "content": content})),
    });
    h.open_all_turns();
    h.rt.update(|s, _| s.diff_ui.cache.borrow_mut().flush_for_tests());
    h.rt.frame(1.0 / 60.0);
    assert!(h.rt.find("diff-live-s-f0-more").is_some());

    // Open raw (at bottom), scroll up to header, expand show-all, then close.
    let (sx, sy) = h.rt.find("chat-s1").expect("chat scroller");
    h.rt.click("diff-live-s-f0-more");
    h.settle_frames();
    for _ in 0..40 {
        if h.rect("diff-live-s-raw")
            .is_some_and(|r| r[1] >= 80.0 && r[1] + r[3] <= 1200.0)
        {
            break;
        }
        h.rt.wheel(sx - 200.0, sy, -300.0);
        h.rt.frame(1.0 / 60.0);
    }
    h.rt.click("diff-live-s-raw");
    h.rt.frame(1.0 / 60.0);
    // Scroll back up to the header using the empty margin of the chat scroller.
    for _ in 0..40 {
        if h.rect("diff-live-s-head")
            .is_some_and(|r| r[1] >= 80.0 && r[1] <= 1200.0)
        {
            break;
        }
        h.rt.wheel(sx - 200.0, sy, 300.0);
        h.rt.frame(1.0 / 60.0);
    }
    h.rt.frame(1.0 / 60.0);
    h.rt.click("diff-live-s-head");
    h.settle_frames();

    assert!(h.rt.state.diff_ui.closed.contains("live-s"));
    assert!(h.rt.state.diff_ui.raw_open.contains("live-s"));
    assert!(
        h.rt.state
            .diff_ui
            .show_all
            .contains(&("live-s".to_owned(), 0))
    );

    // Replace the live message with its stored copy from the server.
    let stored = Page {
        messages: vec![
            serde_json::from_value(msg("m1", "user", "Write long file", json!([]))).unwrap(),
            serde_json::from_value(msg(
                "live-m1",
                "assistant",
                "",
                json!([{
                    "id": "live-s",
                    "tool_name": "write",
                    "arguments": {"path": "src/big.rs", "content": content},
                    "result": "Wrote 120 lines"
                }]),
            ))
            .unwrap(),
        ],
        has_more: false,
    };
    h.rt.update(|s, _| {
        s.apply(Reply::Messages {
            session_id: "s1".into(),
            before: None,
            page: Ok(stored),
        });
    });
    h.rt.frame(1.0 / 60.0);

    assert!(h.rt.state.diff_ui.closed.contains("live-s"));
    assert!(h.rt.state.diff_ui.raw_open.contains("live-s"));
    assert!(
        h.rt.state
            .diff_ui
            .show_all
            .contains(&("live-s".to_owned(), 0))
    );
    assert!(h.rt.find("diff-live-s-body").is_none());
}

// 10. Close a card, scroll far away so its row is unmounted, come back: still closed.
#[test]
fn closed_card_stays_closed_after_scrolling_away_and_back() {
    let mut items = vec![
        msg("m000", "user", "Start", json!([])),
        msg(
            "m001",
            "assistant",
            "",
            json!([{"id": "c-far", "tool_name": "edit", "arguments": {"path": "src/far.rs", "old_string": "a", "new_string": "b"}, "result": "ok"}]),
        ),
    ];
    for i in 2..80 {
        items.push(msg(
            &format!("m{i:03}"),
            if i % 2 == 0 { "user" } else { "assistant" },
            &format!("Spacer message {i} with several words to create vertical distance."),
            json!([]),
        ));
    }
    let mut h = Harness::open("diff_unmount_keep", json!(items), (960.0, 720.0));
    h.open_all_turns();
    let (sx, sy) = h.rt.find("chat-s1").expect("chat scroller");

    // Scroll up until `c-far` is inside the visible viewport.
    for _ in 0..80 {
        h.serve();
        h.open_all_turns();
        if h.rect("diff-c-far-head")
            .is_some_and(|r| r[1] > 60.0 && r[1] < 600.0)
        {
            break;
        }
        h.rt.wheel(sx, sy, 320.0);
        h.rt.frame(1.0 / 60.0);
    }
    // A pointer click where it is drawn, as a person presses it.
    let (x, y) = h.rt.find("diff-c-far-head").expect("card head");
    h.rt.pointer_move(x, y);
    h.rt.pointer_down(x, y);
    h.rt.frame(1.0 / 60.0);
    h.rt.pointer_up(x, y);
    h.settle_frames();
    assert!(h.rt.state.diff_ui.closed.contains("c-far"));
    assert!(h.rt.find("diff-c-far-body").is_none());

    // Scroll far away so `c-far` unmounts.
    for _ in 0..40 {
        h.rt.wheel(sx, sy, -500.0);
        h.rt.frame(1.0 / 60.0);
    }
    assert!(
        h.rt.find("diff-c-far-head").is_none(),
        "card should be unmounted after scrolling far away"
    );

    // Scroll back up to `c-far`: still closed.
    for _ in 0..80 {
        if h.rt.find("diff-c-far-head").is_some() {
            break;
        }
        h.rt.wheel(sx, sy, 320.0);
        h.rt.frame(1.0 / 60.0);
    }
    assert!(h.rt.find("diff-c-far-head").is_some());
    assert!(h.rt.find("diff-c-far-body").is_none());
}

// 11. Loading an older page does not move the message being read.
#[test]
fn loading_older_page_keeps_reading_position_steady() {
    let mut items = Vec::new();
    for i in 0..120 {
        if i % 6 == 0 {
            items.push(msg(
                &format!("m{i:03}"),
                "assistant",
                "",
                json!([{"id": format!("o-{i}"), "tool_name": "edit", "arguments": {"path": format!("src/f{i}.rs"), "old_string": "let x = 1;", "new_string": "let x = 2;"}, "result": "ok"}]),
            ));
        } else {
            items.push(msg(
                &format!("m{i:03}"),
                if i % 2 == 0 { "user" } else { "assistant" },
                &format!("Reading message {i}."),
                json!([]),
            ));
        }
    }
    let mut h = Harness::open("diff_older_anchor", json!(items), (960.0, 760.0));
    h.open_all_turns();
    let (sx, sy) = h.rt.find("chat-s1").expect("chat scroller");

    // Scroll up into the loaded page but before serving older requests.
    for _ in 0..8 {
        h.rt.wheel(sx, sy, 260.0);
        h.rt.frame(1.0 / 60.0);
    }
    let anchor = (0..120)
        .filter(|i| i % 6 == 0)
        .map(|i| format!("diff-o-{i}-head"))
        .find(|k| h.rect(k).is_some_and(|r| r[1] > 120.0 && r[1] < 660.0))
        .expect("visible diff card anchor");
    let before = h.rect(&anchor).unwrap();

    // Serve the queued older page request and settle frames.
    h.serve();
    h.rt.frame(1.0 / 60.0);
    let after = h.rect(&anchor).expect("anchor should remain mounted");
    assert!(
        (after[1] - before[1]).abs() < 2.0,
        "anchor moved from {} to {} when older page loaded",
        before[1],
        after[1]
    );
}

// 12. Select code across several lines and copy: text is only code, no line numbers or markers.
#[test]
fn select_and_copy_multiline_code_excludes_gutter_and_markers() {
    let mem = rune::clipboard::memory();
    let msgs = json!([
        msg("m1", "user", "Edit", json!([])),
        msg(
            "m2",
            "assistant",
            "",
            json!([{"id": "c-sel", "tool_name": "write", "arguments": {"path": "src/s.rs", "content": "alpha_line()\nbeta_line()\ngamma_line()\n"}, "result": "ok"}]),
        ),
    ]);
    let mut h = Harness::open("diff_copy_code", msgs, (960.0, 900.0));
    h.rt.use_clipboard(&mem);
    h.open_all_turns();
    h.rt.update(|s, _| s.diff_ui.cache.borrow_mut().flush_for_tests());
    h.settle_frames();

    let r0 = h.rect("diff-c-sel-f0-c-0").expect("row 0");
    let r2 = h.rect("diff-c-sel-f0-c-2").expect("row 2");
    h.rt.pointer_move(r0[0] + 0.5, r0[1] + r0[3] * 0.5);
    h.rt.pointer_down(r0[0] + 0.5, r0[1] + r0[3] * 0.5);
    h.rt.pointer_move(r2[0] + r2[2] - 0.5, r2[1] + r2[3] * 0.5);
    h.rt.pointer_up(r2[0] + r2[2] - 0.5, r2[1] + r2[3] * 0.5);
    h.rt.key(KeyEvent {
        key: Key::Text("c".into()),
        mods: support::keys::primary_mods(),
    });
    h.rt.frame(1.0 / 60.0);

    let copied = mem.text().map(|t| t.to_string()).unwrap_or_default();
    assert!(
        copied.contains("alpha_line()") && copied.contains("beta_line()"),
        "expected code text in clipboard, got: {copied:?}"
    );
    assert!(
        !copied.contains('+') && !copied.contains('−'),
        "copied text must not include diff markers: {copied:?}"
    );
    assert!(
        !copied.contains(" 1 ") && !copied.contains(" 2 "),
        "copied text must not include line numbers: {copied:?}"
    );
}

// 13. Sideways scroll in code does not move chat; vertical wheel over code scrolls chat.
#[test]
fn sideways_scroll_keeps_chat_still_and_vertical_wheel_scrolls_chat() {
    let long = format!("let very_long = \"{}\";", "x".repeat(180));
    let mut items = vec![
        msg("m0", "user", "Edit long line", json!([])),
        msg(
            "m1",
            "assistant",
            "",
            json!([{"id": "c-x", "tool_name": "write", "arguments": {"path": "src/x.rs", "content": long}, "result": "ok"}]),
        ),
    ];
    for i in 2..30 {
        items.push(msg(
            &format!("m{i}"),
            "assistant",
            &format!("Line {i}"),
            json!([]),
        ));
    }
    let mut h = Harness::open("diff_xscroll_chat", json!(items), (780.0, 620.0));
    h.open_all_turns();
    let (sx, sy) = h.rt.find("chat-s1").expect("chat scroller");
    for _ in 0..40 {
        if h.rect("diff-c-x-f0-xscroll")
            .is_some_and(|r| r[1] > 80.0 && r[1] < 500.0)
        {
            break;
        }
        h.rt.wheel(sx, sy, 260.0);
        h.rt.frame(1.0 / 60.0);
    }
    let before = h.rect("diff-c-x-head").expect("card head");
    let xr = h.rect("diff-c-x-f0-xscroll").expect("xscroll");
    let (xx, xy) = (xr[0] + xr[2] * 0.5, xr[1] + xr[3] * 0.5);

    // Horizontal wheel moves code sideways without moving the chat vertically.
    h.rt.wheel_xy(xx, xy, -150.0, 0.0);
    h.rt.frame(1.0 / 60.0);
    let after_h = h.rect("diff-c-x-head").expect("card head after hwheel");
    assert_eq!(
        after_h[1], before[1],
        "horizontal scroll must not move chat"
    );

    // Vertical wheel over code scrolls the chat.
    h.rt.wheel_xy(xx, xy, 0.0, -200.0);
    h.rt.frame(1.0 / 60.0);
    let after_v = h.rect("diff-c-x-head").expect("card head after vwheel");
    assert!(
        after_v[1] < before[1],
        "vertical wheel over code should scroll chat ({} -> {})",
        before[1],
        after_v[1]
    );
}

// 14. At the bottom, a new card keeps the view at the bottom.
//     "Show more" leaves the first newly shown line where the button was.
#[test]
fn new_card_follows_bottom_and_show_more_anchors_first_new_line() {
    let mut items = Vec::new();
    for i in 0..20 {
        items.push(msg(
            &format!("m{i:02}"),
            "assistant",
            &format!("Note {i}"),
            json!([]),
        ));
    }
    let mut h = Harness::open("diff_bottom_follow", json!(items), (960.0, 720.0));
    assert!(h.rt.state.chats.get("s1").unwrap().at_bottom);

    h.send_event(Event::ToolStarted {
        session_id: "s1".into(),
        message_id: "live-b".into(),
        call_id: "c-bot".into(),
        tool_name: "write".into(),
        arguments: Some(json!({"path": "src/bot.rs", "content": lines("let n", 120)})),
    });
    h.open_all_turns();
    h.frame_settle_bottom();
    assert!(
        h.rt.state.chats.get("s1").unwrap().at_bottom,
        "new card at bottom should keep view at bottom"
    );

    let more_y = h.rect("diff-c-bot-f0-more").expect("show more button")[1];
    h.rt.click("diff-c-bot-f0-more");
    h.rt.frame(1.0 / 60.0);
    let new_line_y = h
        .rect(&format!("diff-c-bot-f0-c-{DIFF_PREVIEW_ROWS}"))
        .expect("first newly shown line")[1];
    assert!(
        (new_line_y - more_y).abs() < 4.0,
        "first newly shown line should appear where button was (more_y={more_y}, new_line_y={new_line_y})"
    );
}

impl Harness {
    fn frame_settle_bottom(&mut self) {
        for _ in 0..4 {
            self.rt.frame(1.0 / 60.0);
        }
    }
}

// 15. Card keeps its height within 1 px when a large file's diff arrives.
#[test]
fn large_file_keeps_card_height_within_1px_when_diff_arrives() {
    let content = lines("let v", 2000);
    let msgs = json!([
        msg("m1", "user", "Write big file", json!([])),
        msg(
            "m2",
            "assistant",
            "",
            json!([{"id": "c-h", "tool_name": "write", "arguments": {"path": "src/big.rs", "content": content}, "result": "ok"}]),
        ),
    ]);
    let mut h = Harness::open("diff_stable_height", msgs, (960.0, 1600.0));
    h.open_all_turns();
    let pending_h = h.rect("diff-c-h").expect("pending card rect")[3];
    h.wait_bg_diffs();
    h.rt.frame(1.0 / 60.0);
    let ready_h = h.rect("diff-c-h").expect("ready card rect")[3];
    assert!(
        (ready_h - pending_h).abs() <= 1.0,
        "card height changed from {pending_h} to {ready_h} when large diff arrived"
    );
}
