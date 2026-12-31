//! Headless Runtime tests for transcript text selection and copy behavior.

mod support;

use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};

use mahcode_app::loader;
use mahcode_app::model::rows::RowKind;
use mahcode_app::model::socket::Incoming;
use mahcode_app::model::source::Source;
use mahcode_app::model::wire::{Event, ServerMessage};
use mahcode_app::ui::{self, Request, State};
use rune::{App, AppSpec, Env, Ime, Key, KeyEvent, Runtime};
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
    mem: rune::clipboard::MemoryClipboard,
}

impl Harness {
    fn open(name: &str, messages: Value, size: (f32, f32)) -> Self {
        let source = write_fixtures(name, messages);
        let mem = rune::clipboard::memory();
        let (tx, requests) = mpsc::channel();
        let mut state = State::new(source.name(), tx);
        state.retry();
        loader::serve_pending(&mut state, &requests, &source);
        state.select("b1");
        loader::serve_pending(&mut state, &requests, &source);
        let mut spec = AppSpec::without_init("test", size, ui::view);
        spec.poll = Some(ui::poll);
        let mut rt = App::new(spec)
            .init(move || state)
            .headless_runtime(size, Env::new(true, 1.0));
        rt.use_clipboard(&mem);
        let mut h = Self {
            rt,
            requests,
            source,
            mem,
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

    fn copy(&mut self) -> String {
        self.rt.key(KeyEvent {
            key: Key::Text("c".into()),
            mods: support::keys::primary_mods(),
        });
        self.rt.frame(1.0 / 60.0);
        self.mem.text().map(|t| t.to_string()).unwrap_or_default()
    }

    fn wait_bg_diffs(&mut self) {
        for _ in 0..200 {
            self.rt.frame(1.0 / 60.0);
            if self.rt.state.diff_ui.cache.borrow().is_idle() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        panic!("background diff did not finish in time");
    }

    fn drag(&mut self, from: (f32, f32), to: (f32, f32)) {
        self.rt.pointer_move(from.0, from.1);
        self.rt.pointer_down(from.0, from.1);
        let steps = 6;
        for i in 1..=steps {
            let t = i as f32 / steps as f32;
            self.rt
                .pointer_move(from.0 + (to.0 - from.0) * t, from.1 + (to.1 - from.1) * t);
            self.rt.frame(1.0 / 60.0);
        }
        self.rt.pointer_up(to.0, to.1);
        self.rt.frame(1.0 / 60.0);
    }

    fn click_n(&mut self, x: f32, y: f32, count: usize) {
        self.rt.pointer_move(x, y);
        for _ in 0..count {
            self.rt.pointer_down(x, y);
            self.rt.pointer_up(x, y);
            self.rt.frame(0.05);
        }
    }

    fn send_event(&mut self, event: Event) {
        let msg = ServerMessage::Event(event);
        self.rt.update(|s, _| s.live(Incoming::Messages(vec![msg])));
        self.rt.frame(1.0 / 60.0);
    }
}

fn msg(id: &str, role: &str, content: &str, tool_calls: Value) -> Value {
    json!({
        "id": id,
        "role": role,
        "content": content,
        "created_at": "2026-12-20T10:34:00Z",
        "tool_calls": tool_calls,
    })
}

// a. drag inside one bot reply, copy gives exactly that text
#[test]
fn a_drag_inside_one_bot_reply_copies_text() {
    let reply = "Hello from the assistant reply.";
    let msgs = json!([
        msg("m1", "user", "Hi there", json!([])),
        msg("m2", "assistant", reply, json!([])),
    ]);
    let mut h = Harness::open("sel_a_reply", msgs, (1200.0, 800.0));
    let r = h.rect("md-m2").expect("bot reply markdown");
    h.drag(
        (r[0] + 1.0, r[1] + r[3] * 0.5),
        (r[0] + r[2] - 1.0, r[1] + r[3] * 0.5),
    );
    let copied = h.copy();
    assert_eq!(copied, reply, "expected exact reply text, got: {copied:?}");
}

// b. double-click takes a word, triple-click a paragraph
#[test]
fn b_double_click_takes_word_and_triple_click_takes_paragraph() {
    let p1 = "Alpha bravo charlie delta echo.";
    let p2 = "Second paragraph stays out.";
    let msgs = json!([msg("m1", "assistant", &format!("{p1}\n\n{p2}"), json!([]))]);
    let mut h = Harness::open("sel_b_clicks", msgs, (1200.0, 800.0));
    let r = h.rect("md-m1").expect("reply markdown");
    // Hit inside the first paragraph (top line).
    let (x, y) = (r[0] + 12.0, r[1] + 10.0);
    h.click_n(x, y, 2);
    let word = h.copy();
    assert_eq!(
        word, "Alpha",
        "double-click should select one word, got: {word:?}"
    );

    h.click_n(x, y, 3);
    let para = h.copy();
    assert_eq!(
        para, p1,
        "triple-click should select one paragraph, got: {para:?}"
    );
}

// c. drag from a user message into the bot reply below, copy gives both with one empty line between and no time stamp
#[test]
fn c_drag_across_user_message_and_reply_copies_both_without_stamp() {
    let user = "Question from user";
    let reply = "Answer from assistant";
    let msgs = json!([
        msg("m1", "user", user, json!([])),
        msg("m2", "assistant", reply, json!([])),
    ]);
    let mut h = Harness::open("sel_c_cross", msgs, (1200.0, 800.0));
    let ru = h.rect("md-m1").expect("user markdown");
    let rr = h.rect("md-m2").expect("reply markdown");
    h.drag(
        (ru[0] + 1.0, ru[1] + ru[3] * 0.5),
        (rr[0] + rr[2] - 1.0, rr[1] + rr[3] * 0.5),
    );
    let copied = h.copy();
    assert_eq!(
        copied,
        format!("{user}\n\n{reply}"),
        "expected both messages separated by blank line without timestamp, got: {copied:?}"
    );
}

// d. a list and a code block copy as described in step 4
#[test]
fn d_list_and_code_block_copy_as_plain_text() {
    let src = "Intro paragraph.\n\n- first item\n- second item\n\n1. step one\n2. step two\n\n```rust\nlet a = 1;\nlet b = 2;\n```";
    let msgs = json!([msg("m1", "assistant", src, json!([]))]);
    let mut h = Harness::open("sel_d_list_code", msgs, (1200.0, 800.0));
    let r = h.rect("md-m1").expect("reply markdown");
    h.drag(
        (r[0] + 1.0, r[1] + 4.0),
        (r[0] + r[2] - 1.0, r[1] + r[3] - 4.0),
    );
    let copied = h.copy();
    let expected = "Intro paragraph.\n\n- first item\n- second item\n\n1. step one\n2. step two\n\nlet a = 1;\nlet b = 2;";
    assert_eq!(copied, expected, "unexpected plain copy:\n{copied:?}");
    assert!(
        !copied.contains("```"),
        "must copy drawn text, not markdown fences"
    );
}

// e. select across messages, scroll UP until both first and last are unmounted (120 messages),
//    copy still gives the exact full text; also auto-scroll selection across 40+ messages.
#[test]
fn e_selection_survives_scrolling_first_message_out_of_view() {
    let mut items = Vec::with_capacity(120);
    for i in 0..120 {
        items.push(msg(
            &format!("m{i:03}"),
            if i % 2 == 0 { "user" } else { "assistant" },
            &format!("Message number {i:03} with enough text to fill a line."),
            json!([]),
        ));
    }
    let mut h = Harness::open("sel_e_virtual", json!(items), (1200.0, 760.0));
    let (sx, sy) = h.rt.find("chat-s1").expect("chat scroller");
    let vp = h.rect("chat-s1").expect("chat viewport");

    // Pick a visible start message near the top and a visible end message at least 4 further down.
    let visible: Vec<(usize, [f32; 4])> = (0..120)
        .filter_map(|i| {
            h.rect(&format!("md-m{i:03}"))
                .filter(|r| r[1] >= vp[1] + 20.0 && r[1] + r[3] <= vp[1] + vp[3] - 20.0)
                .map(|r| (i, r))
        })
        .collect();
    assert!(
        visible.len() >= 5,
        "need at least 5 visible messages, got {}",
        visible.len()
    );
    let (start_i, r_start) = visible[0];
    let (end_i, r_end) = *visible
        .iter()
        .find(|(i, _)| *i >= start_i + 4)
        .expect("end message at least 4 after start");

    h.drag(
        (r_start[0] + 1.0, r_start[1] + r_start[3] * 0.5),
        (r_end[0] + r_end[2] - 1.0, r_end[1] + r_end[3] * 0.5),
    );
    let expected = (start_i..=end_i)
        .map(|i| format!("Message number {i:03} with enough text to fill a line."))
        .collect::<Vec<_>>()
        .join("\n\n");
    assert_eq!(
        h.copy(),
        expected,
        "initial cross-message selection should match"
    );

    // Scroll UP (positive wheel) until BOTH start and end messages are unmounted.
    let first_key = format!("md-m{start_i:03}");
    let last_key = format!("md-m{end_i:03}");
    for _ in 0..80 {
        if h.rect(&first_key).is_none() && h.rect(&last_key).is_none() {
            break;
        }
        h.rt.wheel(sx, sy, 300.0);
        h.rt.frame(1.0 / 60.0);
        h.serve();
    }
    assert!(
        h.rect(&first_key).is_none() && h.rect(&last_key).is_none(),
        "both {first_key} and {last_key} must be unmounted after scrolling up"
    );
    let copied_after = h.copy();
    assert_eq!(
        copied_after, expected,
        "selection must survive scrolling both endpoints out of view"
    );
}

#[test]
fn e_auto_scroll_selection_over_40_messages_copies_all_in_order() {
    let mut items = Vec::with_capacity(120);
    for i in 0..120 {
        items.push(msg(
            &format!("m{i:03}"),
            if i % 2 == 0 { "user" } else { "assistant" },
            &format!("Line item {i:03} for long drag."),
            json!([]),
        ));
    }
    let mut h = Harness::open("sel_e_long_drag", json!(items), (1200.0, 600.0));
    let vp = h.rect("chat-s1").expect("chat viewport");
    let (end_i, r_end) = (0usize..120)
        .rev()
        .find_map(|i| {
            h.rect(&format!("md-m{i:03}"))
                .filter(|r| r[1] + r[3] <= vp[1] + vp[3] - 20.0)
                .map(|r| (i, r))
        })
        .expect("bottom visible message");

    // Start dragging near the end of `end_i` and hold at the top edge so it auto-scrolls up.
    let from = (r_end[0] + r_end[2] - 2.0, r_end[1] + r_end[3] * 0.5);
    let edge = (r_end[0] + 10.0, vp[1] - 40.0);
    h.rt.pointer_move(from.0, from.1);
    h.rt.pointer_down(from.0, from.1);
    h.rt.pointer_move(edge.0, edge.1);
    for _ in 0..180 {
        h.rt.frame(1.0 / 30.0);
        h.serve();
        let lowest_vis = (0..120).find(|i| h.rect(&format!("md-m{i:03}")).is_some());
        if lowest_vis.is_some_and(|lo| end_i.saturating_sub(lo) >= 42)
            && h.rect(&format!("md-m{end_i:03}")).is_none()
        {
            break;
        }
    }
    assert!(
        h.rect(&format!("md-m{end_i:03}")).is_none(),
        "starting message m{end_i:03} should have scrolled out of view"
    );
    h.rt.pointer_up(edge.0, edge.1);
    h.rt.frame(1.0 / 60.0);

    let copied = h.copy();
    let lines: Vec<usize> = copied
        .lines()
        .filter_map(|l| l.strip_prefix("Line item "))
        .filter_map(|rest| rest.get(..3))
        .filter_map(|n| n.parse::<usize>().ok())
        .collect();
    assert!(
        lines.len() >= 40,
        "expected >= 40 messages selected, got {} ({:?}..{:?})",
        lines.len(),
        lines.first(),
        lines.last()
    );
    for pair in lines.windows(2) {
        assert_eq!(
            pair[1],
            pair[0] + 1,
            "selected messages must be consecutive with none missing or doubled: {lines:?}"
        );
    }
}

// f. a click on a link still opens it, a click on a fold line still toggles
#[test]
fn f_click_link_opens_and_click_fold_toggles() {
    let msgs = json!([
        msg("m1", "user", "Check this", json!([])),
        msg(
            "m2",
            "assistant",
            "See [Example](https://example.com/docs) for details.",
            json!([{"id": "t1", "tool_name": "read", "arguments": {"path": "a.txt"}, "result": "ok"}]),
        ),
    ]);
    let mut h = Harness::open("sel_f_link_fold", msgs, (1200.0, 800.0));
    // Click fold line -> toggles turn open.
    assert!(h.rect("m2:t1").is_none(), "turn starts folded");
    h.rt.click("fold-turn:m2");
    h.rt.frame(1.0 / 60.0);
    assert!(
        h.rect("m2:t1").is_some(),
        "clicking fold line should open turn"
    );

    // Click the link inside the reply markdown.
    let r = h.rect("md-m2").expect("reply markdown");
    // "See " is ~28px wide; click on "Example".
    let lx = r[0] + 50.0;
    let ly = r[1] + r[3] * 0.5;
    h.rt.pointer_move(lx, ly);
    h.rt.pointer_down(lx, ly);
    h.rt.pointer_up(lx, ly);
    h.rt.frame(1.0 / 60.0);
    let urls = h.rt.take_url_requests();
    assert_eq!(
        urls,
        vec!["https://example.com/docs".to_owned()],
        "clicking a link should open it"
    );
}

// g. a selection stays when a message is added below
#[test]
fn g_selection_stays_when_message_added_below() {
    let reply = "Keep this selection intact.";
    let msgs = json!([
        msg("m1", "user", "Hello", json!([])),
        msg("m2", "assistant", reply, json!([])),
    ]);
    let mut h = Harness::open("sel_g_streaming", msgs, (1200.0, 800.0));
    let r = h.rect("md-m2").expect("reply markdown");
    h.drag(
        (r[0] + 1.0, r[1] + r[3] * 0.5),
        (r[0] + r[2] - 1.0, r[1] + r[3] * 0.5),
    );
    assert_eq!(h.copy(), reply);

    h.send_event(Event::TokenDelta {
        session_id: "s1".into(),
        message_id: "m3".into(),
        delta: "A new message arriving below.".into(),
    });
    h.rt.frame(1.0 / 60.0);
    assert_eq!(
        h.copy(),
        reply,
        "selection must stay when a new message is added below"
    );
}

// h. Ctrl+C with a selection in the chat copies it, also when the message box had focus before;
//    Ctrl+A inside the message box still selects the box's text only
#[test]
fn h_ctrl_c_copies_chat_after_composer_focus_and_ctrl_a_stays_in_composer() {
    let reply = "Reply text to copy.";
    let msgs = json!([
        msg("m1", "user", "Start", json!([])),
        msg("m2", "assistant", reply, json!([])),
    ]);
    let mut h = Harness::open("sel_h_composer", msgs, (1200.0, 800.0));

    // Focus composer, type text, Ctrl+A + Ctrl+C copies only composer text.
    h.rt.click("draft");
    h.rt.frame(1.0 / 60.0);
    assert!(h.rt.state.composer_focused);
    h.rt.ime(Ime::Commit("draft message".into()));
    h.rt.frame(1.0 / 60.0);
    h.rt.key(KeyEvent {
        key: Key::Text("a".into()),
        mods: support::keys::primary_mods(),
    });
    h.rt.frame(1.0 / 60.0);
    assert_eq!(
        h.copy(),
        "draft message",
        "Ctrl+A in composer selects composer text only"
    );

    // Now drag-select in the chat reply while composer had focus before, then Ctrl+C.
    let r = h.rect("md-m2").expect("reply markdown");
    h.drag(
        (r[0] + 1.0, r[1] + r[3] * 0.5),
        (r[0] + r[2] - 1.0, r[1] + r[3] * 0.5),
    );
    assert_eq!(
        h.copy(),
        reply,
        "Ctrl+C with a chat selection should copy it even when composer had focus before"
    );
}

// Additional check: tool output & arguments in an opened tool row are selectable.
#[test]
fn opened_tool_output_and_arguments_are_selectable() {
    let msgs = json!([
        msg("m1", "user", "Run command", json!([])),
        msg(
            "m2",
            "assistant",
            "",
            json!([{
                "id": "t-cmd",
                "tool_name": "shell",
                "arguments": {"command": "echo hello_world"},
                "result": "hello_world"
            }]),
        ),
    ]);
    let mut h = Harness::open("sel_tool_row", msgs, (1200.0, 800.0));
    h.open_all_turns();
    h.rt.click("line-m2:t-cmd");
    h.rt.frame(1.0 / 60.0);
    let r = h.rect("m2:t-cmd").expect("opened tool row");
    // Drag across the bottom half (opened details) of the tool card.
    h.drag(
        (r[0] + 8.0, r[1] + 40.0),
        (r[0] + r[2] - 8.0, r[1] + r[3] - 6.0),
    );
    let copied = h.copy();
    assert!(
        copied.contains("echo hello_world") && copied.contains("hello_world"),
        "expected tool input and output in copied text, got: {copied:?}"
    );
    assert!(
        !copied.contains("Input") && !copied.contains("Output"),
        "section labels must not land in copied text, got: {copied:?}"
    );
}

// Step 7: dragging a selection to the top edge auto-scrolls, and streaming text
// arriving while dragging must not pull the view back to the bottom.
#[test]
fn auto_scroll_while_dragging_selection_and_streaming_does_not_pull_bottom() {
    let mut items = Vec::with_capacity(60);
    for i in 0..60 {
        items.push(msg(
            &format!("m{i:03}"),
            if i % 2 == 0 { "user" } else { "assistant" },
            &format!("Message line {i:03} with enough text to fill a row cleanly."),
            json!([]),
        ));
    }
    let mut h = Harness::open("sel_autoscroll", json!(items), (1200.0, 600.0));
    let vp = h.rect("chat-s1").expect("chat viewport");
    let start_msg = (0..60)
        .rev()
        .find_map(|i| {
            let k = format!("md-m{i:03}");
            h.rect(&k)
                .filter(|r| r[1] > vp[1] + 120.0 && r[1] < vp[1] + vp[3] - 40.0)
                .map(|r| (k, r))
        })
        .expect("mid-viewport message");

    // Start drag inside start_msg and pull pointer to top edge of viewport.
    let from = (start_msg.1[0] + 10.0, start_msg.1[1] + start_msg.1[3] * 0.5);
    let edge = (from.0, vp[1] - 8.0);
    h.rt.pointer_move(from.0, from.1);
    h.rt.pointer_down(from.0, from.1);
    h.rt.pointer_move(edge.0, edge.1);
    for _ in 0..10 {
        h.rt.frame(1.0 / 30.0);
    }
    let after_edge = h.rect(&start_msg.0).map(|r| r[1]);

    // While still holding the drag, stream new text below.
    let before_stream = after_edge.unwrap_or(start_msg.1[1]);
    for i in 0..6 {
        h.send_event(Event::TokenDelta {
            session_id: "s1".into(),
            message_id: format!("stream-{i}"),
            delta: format!("Streaming paragraph {i} arriving below while selecting."),
        });
    }
    for _ in 0..6 {
        h.rt.frame(1.0 / 60.0);
    }
    let after_stream = h.rect(&start_msg.0).map(|r| r[1]);
    h.rt.pointer_up(edge.0, edge.1);
    h.rt.frame(1.0 / 60.0);

    // Check auto-scroll moved start_msg downward (scrolling up toward older messages).
    let moved_down = after_edge.is_some_and(|y| y > start_msg.1[1] + 4.0) || after_edge.is_none();
    assert!(
        moved_down,
        "dragging to top edge should scroll chat up (start_y={}, after_edge={after_edge:?})",
        start_msg.1[1]
    );
    // And streaming must not have yanked the viewport back to the bottom (which would move start_msg upward).
    if let Some(y_stream) = after_stream {
        assert!(
            y_stream >= before_stream - 2.0,
            "streaming while dragging pulled view toward bottom (before_stream={before_stream}, after_stream={y_stream})"
        );
    }
}

// Item 2: drag from message above, across a diff card, to message below.
#[test]
fn drag_across_diff_card_copies_messages_and_code_without_gutter() {
    let msgs = json!([
        msg("m1", "user", "Before diff message", json!([])),
        msg(
            "m2",
            "assistant",
            "After diff message",
            json!([{
                "id": "c-cross",
                "tool_name": "write",
                "arguments": {"path": "src/demo.rs", "content": "fn alpha() {}\nfn beta() {}\n"},
                "result": "Wrote 2 lines"
            }]),
        ),
    ]);
    let mut h = Harness::open("sel_cross_diff", msgs, (1200.0, 900.0));
    h.open_all_turns();
    h.wait_bg_diffs();
    let r_above = h.rect("md-m1").expect("message above diff");
    let r_below = h.rect("md-m2").expect("message below diff");
    h.drag(
        (r_above[0] + 1.0, r_above[1] + r_above[3] * 0.5),
        (r_below[0] + r_below[2] - 1.0, r_below[1] + r_below[3] * 0.5),
    );
    let copied = h.copy();
    assert!(
        copied.contains("Before diff message")
            && copied.contains("fn alpha() {}")
            && copied.contains("fn beta() {}")
            && copied.contains("After diff message"),
        "expected message + code + message, got: {copied:?}"
    );
    assert!(
        !copied.contains(" + ") && !copied.contains(" − ") && !copied.contains(" 1 "),
        "must not include gutter line numbers or markers: {copied:?}"
    );

    // Clear the previous selection, then drag strictly inside the diff card.
    h.rt.pointer_move(r_above[0] - 20.0, r_above[1] + r_above[3] * 0.5);
    h.rt.pointer_down(r_above[0] - 20.0, r_above[1] + r_above[3] * 0.5);
    h.rt.pointer_up(r_above[0] - 20.0, r_above[1] + r_above[3] * 0.5);
    h.rt.frame(1.0 / 60.0);
    let r0 = h.rect("diff-c-cross-f0-c-0").expect("diff row 0");
    let r1 = h.rect("diff-c-cross-f0-c-1").expect("diff row 1");
    h.drag(
        (r0[0] + 0.5, r0[1] + r0[3] * 0.5),
        (r1[0] + r1[2] - 0.5, r1[1] + r1[3] * 0.5),
    );
    let card_only = h.copy();
    assert_eq!(
        card_only, "fn alpha() {}\nfn beta() {}",
        "drag inside diff card should copy only its code, got: {card_only:?}"
    );
}

// Item 2: code blocks and tables inside a reply join the drag.
#[test]
fn drag_across_code_block_and_table_inside_reply() {
    let src = "Above table.\n\n| ColA | ColB |\n| ---- | ---- |\n| val1 | val2 |\n\n```rust\nlet x = 42;\n```\n\nBelow code.";
    let msgs = json!([msg("m1", "assistant", src, json!([]))]);
    let mut h = Harness::open("sel_code_table", msgs, (1200.0, 900.0));
    let r = h.rect("md-m1").expect("reply markdown");
    h.drag(
        (r[0] + 1.0, r[1] + 4.0),
        (r[0] + r[2] - 1.0, r[1] + r[3] - 4.0),
    );
    let copied = h.copy();
    assert!(
        copied.contains("Above table.")
            && copied.contains("ColA")
            && copied.contains("val1")
            && copied.contains("let x = 42;")
            && copied.contains("Below code."),
        "expected intro, table, code block, and outro in one drag, got: {copied:?}"
    );
}
