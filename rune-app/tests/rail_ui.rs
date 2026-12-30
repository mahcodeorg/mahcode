//! Headless Runtime tests for the transcript position rail.

use std::path::PathBuf;
use std::sync::mpsc;

use chrono::{Duration, Local};
use mahcode_app::loader;
use mahcode_app::model::source::Source;
use mahcode_app::model::types::{Message, Page, Role};
use mahcode_app::ui::{self, Reply, State};
use rune::{App, AppSpec, Env, Key, KeyEvent, Mods, Runtime};
use serde_json::json;

fn invented_messages(
    turn_count: usize,
    start_id: usize,
    day_offset_base: i64,
) -> Vec<serde_json::Value> {
    let today = Local::now().date_naive();
    let mut out = Vec::with_capacity(turn_count * 2);
    for i in 0..turn_count {
        let day_idx = (i * 4) / turn_count.max(1);
        let day = today - Duration::days(day_offset_base + (3 - day_idx as i64));
        let hour = 9 + ((i * 2) % 10);
        let minute = (i * 7) % 60;
        let dt = day.and_hms_opt(hour as u32, minute as u32, 0).unwrap();
        let stamp = dt.and_local_timezone(Local).single().unwrap().to_rfc3339();
        let n = start_id + i;
        out.push(json!({
            "id": format!("u-{n:03}"),
            "role": "user",
            "content": format!("Turn {n}: please check step {n} in the workspace"),
            "created_at": stamp,
        }));
        let reply = (0..10)
            .map(|p| {
                format!(
                    "Paragraph {p} for turn {n}: detailed response line covering the requested check and output."
                )
            })
            .collect::<Vec<_>>()
            .join("\n\n");
        out.push(json!({
            "id": format!("a-{n:03}"),
            "role": "assistant",
            "content": reply,
            "created_at": stamp,
        }));
    }
    out
}

fn open_chat_with(
    name: &str,
    size: (f32, f32),
    messages: Vec<serde_json::Value>,
    has_more: bool,
) -> Runtime<State> {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let bots = json!([
        {"id": "b1", "session_id": "s1", "name": "Builder", "description": "Writes code",
         "icon": "avatar:201", "status": "idle"},
        {"id": "b2", "session_id": "s2", "name": "Reviewer", "description": "Reviews code",
         "icon": "avatar:202", "status": "idle"}
    ]);
    std::fs::write(dir.join("bots.json"), bots.to_string()).unwrap();
    std::fs::write(dir.join("m_s1.json"), json!(messages).to_string()).unwrap();
    if has_more {
        std::fs::write(dir.join("m_s1.more"), "true").unwrap();
    }
    std::fs::write(
        dir.join("m_s2.json"),
        json!(invented_messages(5, 1, 0)).to_string(),
    )
    .unwrap();

    let source = Source::Fixtures(dir);
    let (tx, requests) = mpsc::channel();
    let mut state = State::new(source.name(), tx);
    state.online = true;
    state.retry();
    loader::serve_pending(&mut state, &requests, &source);
    state.select("b1");
    loader::serve_pending(&mut state, &requests, &source);

    let mut spec = AppSpec::without_init("rail_test", size, ui::view);
    spec.poll = Some(ui::poll);
    let mut rt = App::new(spec)
        .init(move || state)
        .headless_runtime(size, Env::new(true, 1.0));
    settle(&mut rt, 12);
    rt
}

fn settle(rt: &mut Runtime<State>, frames: usize) {
    for _ in 0..frames {
        rt.frame(1.0 / 60.0);
    }
}

fn rect(rt: &Runtime<State>, key: &str) -> [f32; 4] {
    rt.presented(key)
        .unwrap_or_else(|| panic!("missing element {key}"))
        .0
}

fn dump_text(rt: &Runtime<State>) -> String {
    rt.elements()
        .into_iter()
        .filter_map(|e| e.text.or(e.label))
        .collect::<Vec<_>>()
        .join(" | ")
}

fn key_ev(key: Key) -> KeyEvent {
    KeyEvent {
        key,
        mods: Mods::default(),
    }
}

#[test]
fn rail_visibility_matches_width_turn_count_and_overflow() {
    let rt_wide = open_chat_with(
        "rail_vis_wide",
        (1200.0, 800.0),
        invented_messages(60, 1, 0),
        false,
    );
    assert!(rt_wide.presented("transcript-position-rail").is_some());

    let rt_narrow = open_chat_with(
        "rail_vis_narrow",
        (390.0, 760.0),
        invented_messages(60, 1, 0),
        false,
    );
    assert!(rt_narrow.presented("transcript-position-rail").is_none());

    let rt_one = open_chat_with(
        "rail_vis_one",
        (1200.0, 800.0),
        invented_messages(1, 1, 0),
        false,
    );
    assert!(rt_one.presented("transcript-position-rail").is_none());

    let short = vec![
        json!({"id": "u-1", "role": "user", "content": "Hi", "created_at": Local::now().to_rfc3339()}),
        json!({"id": "a-1", "role": "assistant", "content": "Hello", "created_at": Local::now().to_rfc3339()}),
        json!({"id": "u-2", "role": "user", "content": "Bye", "created_at": Local::now().to_rfc3339()}),
        json!({"id": "a-2", "role": "assistant", "content": "See you", "created_at": Local::now().to_rfc3339()}),
    ];
    let rt_fits = open_chat_with("rail_vis_fits", (1200.0, 800.0), short, false);
    assert!(rt_fits.presented("transcript-position-rail").is_none());
}

#[test]
fn scrolling_moves_thumb_live_without_rebuilding_view() {
    let mut rt = open_chat_with(
        "rail_scroll_live",
        (1200.0, 800.0),
        invented_messages(60, 1, 0),
        false,
    );
    let initial_thumb = rt.state.rail.thumb.get();
    assert!(
        (initial_thumb - 1.0).abs() < 0.05,
        "expected bottom thumb, got {initial_thumb}"
    );

    let before_commits = rt.present_view_commits();
    let vp = rect(&rt, "chat-s1");
    let cx = vp[0] + vp[2] * 0.5;
    let cy = vp[1] + vp[3] * 0.5;
    rt.pointer_move(cx, cy);
    // First wheel scroll up flips `scrolling` to true (1 commit expected).
    rt.wheel(cx, cy, 600.0);
    settle(&mut rt, 4);
    let mid_commits = rt.present_view_commits();
    let after_first_thumb = rt.state.rail.thumb.get();
    assert!(
        after_first_thumb < initial_thumb,
        "expected thumb to move up from {initial_thumb} -> {after_first_thumb}"
    );

    // Subsequent scrolls while already scrolling must not rebuild the view.
    for _ in 0..4 {
        rt.wheel(cx, cy, 500.0);
        rt.frame(1.0 / 60.0);
    }
    let after_commits = rt.present_view_commits();
    let after_more_thumb = rt.state.rail.thumb.get();
    assert!(
        after_more_thumb < after_first_thumb,
        "expected thumb to continue moving up ({after_first_thumb} -> {after_more_thumb})"
    );
    assert_eq!(
        after_commits, mid_commits,
        "continued scrolling rebuilt view ({before_commits} -> {mid_commits} -> {after_commits})"
    );
}

#[test]
fn press_middle_far_and_last_jumps_to_expected_turns() {
    let mut rt = open_chat_with(
        "rail_jump",
        (1200.0, 800.0),
        invented_messages(60, 1, 0),
        false,
    );
    let r = rect(&rt, "transcript-position-rail");
    let x = r[0] + r[2] * 0.5;

    // Middle of the rail.
    let mid_y = r[1] + r[3] * 0.5;
    rt.pointer_move(x, mid_y);
    rt.pointer_down(x, mid_y);
    rt.pointer_up(x, mid_y);
    settle(&mut rt, 8);
    let vis = rt.state.chats["s1"].visible_rows.clone().unwrap();
    let mid_idx = rt.state.chats["s1"].rail.len() / 2;
    let mid_turn_row = rt.state.chats["s1"].rail[mid_idx].row;
    assert!(
        vis.contains(&mid_turn_row) || vis.start.abs_diff(mid_turn_row) <= 2,
        "expected mid turn row {mid_turn_row} near visible {vis:?}"
    );

    // Far from the screen: top turn.
    let top_y = r[1] + 2.0;
    rt.pointer_move(x, top_y);
    rt.pointer_down(x, top_y);
    rt.pointer_up(x, top_y);
    settle(&mut rt, 8);
    let vis_top = rt.state.chats["s1"].visible_rows.clone().unwrap();
    let first_turn_row = rt.state.chats["s1"].rail[0].row;
    assert!(
        vis_top.contains(&first_turn_row) || vis_top.start <= first_turn_row + 1,
        "expected first turn row {first_turn_row} visible in {vis_top:?}"
    );

    // Last turn: returns to bottom.
    let bot_y = r[1] + r[3] - 2.0;
    rt.pointer_move(x, bot_y);
    rt.pointer_down(x, bot_y);
    rt.pointer_up(x, bot_y);
    settle(&mut rt, 8);
    assert!(
        rt.state.chats["s1"].at_bottom,
        "expected at_bottom after jumping to last turn"
    );
}

#[test]
fn hover_bubble_shows_date_number_and_preview() {
    let mut rt = open_chat_with(
        "rail_bubble",
        (1200.0, 800.0),
        invented_messages(48, 1, 0),
        true,
    );
    let r = rect(&rt, "transcript-position-rail");
    let x = r[0] + r[2] * 0.5;
    let y = r[1] + r[3] * 0.25;
    rt.pointer_move(x, y);
    settle(&mut rt, 4);

    assert!(
        rt.presented("rail-tooltip").is_some(),
        "expected tooltip on hover"
    );
    let text_blob = dump_text(&rt);
    let turn_count = rt.state.chats["s1"].rail.len();
    assert!(
        text_blob.contains(&format!(" / {turn_count}")),
        "expected 'N / {turn_count}' in bubble text, got: {text_blob}"
    );
    assert!(
        text_blob.contains("Turn "),
        "expected preview in bubble text, got: {text_blob}"
    );
}

#[test]
fn older_messages_during_drag_do_not_jump_and_apply_after_release() {
    let mut rt = open_chat_with(
        "rail_drag_prepend",
        (1200.0, 800.0),
        invented_messages(60, 21, 0),
        true,
    );
    let r = rect(&rt, "transcript-position-rail");
    let x = r[0] + r[2] * 0.5;
    let y = r[1] + r[3] * 0.5;
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_move(x, y + 1.0);
    settle(&mut rt, 4);

    let drag_turn_before = rt.state.rail.drag.as_ref().expect("drag active").at;
    let drag_len_before = rt.state.rail.drag.as_ref().unwrap().turns.len();
    let vis_key_before = rt.state.chats["s1"]
        .visible_rows
        .as_ref()
        .and_then(|v| {
            rt.state.chats["s1"].rows[v.clone()]
                .iter()
                .find(|r| !r.key.starts_with("day-"))
                .map(|r| r.key.clone())
        })
        .expect("visible non-day row before prepend");

    // Prepend 20 older turns while dragging.
    let older: Vec<Message> = (1..=20)
        .map(|i| Message {
            token_usage: None,
            id: format!("old-{i:03}"),
            role: Role::User,
            content: format!("Older message {i}"),
            created_at: (Local::now() - Duration::days(10)).to_rfc3339(),
            thinking: None,
            tool_calls: Vec::new(),
            origin_session_id: None,
            origin_title: None,
            via: None,
        })
        .collect();
    rt.update(|s, _| {
        s.apply(Reply::Messages {
            session_id: "s1".into(),
            before: Some("u-021".into()),
            page: Ok(Page {
                messages: older.clone(),
                has_more: false,
            }),
        });
    });
    settle(&mut rt, 4);

    let drag = rt.state.rail.drag.as_ref().expect("drag still active");
    assert_eq!(drag.at, drag_turn_before);
    assert_eq!(drag.turns.len(), drag_len_before);
    let vis_key_after = rt.state.chats["s1"]
        .visible_rows
        .as_ref()
        .and_then(|v| {
            rt.state.chats["s1"].rows[v.clone()]
                .iter()
                .find(|r| !r.key.starts_with("day-"))
                .map(|r| r.key.clone())
        })
        .expect("visible non-day row after prepend");
    assert_eq!(vis_key_after, vis_key_before);

    rt.pointer_up(x, y + 1.0);
    settle(&mut rt, 4);
    assert!(rt.state.rail.drag.is_none());
    assert_eq!(rt.state.chats["s1"].rail.len(), drag_len_before + 20);
}

#[test]
fn keyboard_navigation_handles_home_down_and_end() {
    let mut rt = open_chat_with(
        "rail_keys",
        (1200.0, 800.0),
        invented_messages(60, 1, 0),
        false,
    );
    rt.update(|_, tx| tx.focus("transcript-position-rail", true));
    settle(&mut rt, 2);

    rt.key(key_ev(Key::Home));
    settle(&mut rt, 6);
    assert!(
        rt.state.rail.thumb.get() < 0.05,
        "Home should jump to start"
    );

    rt.key(key_ev(Key::Down));
    settle(&mut rt, 6);
    assert!(
        rt.state.rail.thumb.get() > 0.0,
        "Down should advance from first turn"
    );

    rt.key(key_ev(Key::End));
    settle(&mut rt, 6);
    assert!(rt.state.chats["s1"].at_bottom, "End should jump to bottom");
}

#[test]
fn rail_has_no_layer_effects_and_settles_at_rest() {
    let mut rt = open_chat_with(
        "rail_rest",
        (1200.0, 800.0),
        invented_messages(60, 1, 0),
        false,
    );
    for _ in 0..120 {
        rt.frame(1.0 / 60.0);
    }
    assert!(
        !rt.has_layer_effects_in_chunks(),
        "rail must not add layer effects"
    );
    assert!(
        !rt.animating(),
        "rail must not keep animating at rest: {:?}",
        rt.animating_reasons()
    );
}

#[test]
fn opening_another_chat_clears_hover_and_drag() {
    let mut rt = open_chat_with(
        "rail_switch",
        (1200.0, 800.0),
        invented_messages(60, 1, 0),
        false,
    );
    let r = rect(&rt, "transcript-position-rail");
    let x = r[0] + r[2] * 0.5;
    let y = r[1] + r[3] * 0.5;
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    settle(&mut rt, 2);
    assert!(rt.state.rail.hovered || rt.state.rail.drag.is_some());

    rt.update(|s, _| s.select("b2"));
    settle(&mut rt, 2);
    assert!(!rt.state.rail.hovered);
    assert!(rt.state.rail.hover_turn.is_none());
    assert!(rt.state.rail.drag.is_none());
}
