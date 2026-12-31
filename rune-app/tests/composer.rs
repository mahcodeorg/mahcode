//! Headless Runtime tests for the message box height and hit area.

use std::path::PathBuf;
use std::sync::mpsc;

use mahcode_app::loader;
use mahcode_app::model::source::Source;
use mahcode_app::ui::{self, State};
use rune::{App, AppSpec, Env, Ime, Runtime};
use serde_json::json;

fn open_chat(name: &str) -> Runtime<State> {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    std::fs::create_dir_all(&dir).unwrap();
    let bots = json!([
        {"id": "b1", "session_id": "s1", "name": "Builder", "description": "Writes code",
         "icon": "avatar:201", "status": "idle"}
    ]);
    std::fs::write(dir.join("bots.json"), bots.to_string()).unwrap();
    std::fs::write(dir.join("m_s1.json"), "[]").unwrap();
    let source = Source::Fixtures(dir);
    let (tx, requests) = mpsc::channel();
    let mut state = State::new(source.name(), tx);
    state.retry();
    loader::serve_pending(&mut state, &requests, &source);
    state.select("b1");
    loader::serve_pending(&mut state, &requests, &source);
    let mut spec = AppSpec::without_init("test", (1200.0, 900.0), ui::view);
    spec.poll = Some(ui::poll);
    let mut rt = App::new(spec)
        .init(move || state)
        .headless_runtime((1200.0, 900.0), Env::new(true, 1.0));
    rt.frame(1.0 / 60.0);
    rt
}

fn rect(rt: &Runtime<State>, key: &str) -> [f32; 4] {
    rt.presented(key).expect(key).0
}

/// The placeholder a screen reader sees on the field `key`.
fn placeholder(rt: &Runtime<State>, key: &str) -> Option<String> {
    fn find(v: &serde_json::Value, key: &str) -> Option<String> {
        match v {
            serde_json::Value::Object(map) => {
                if map.get("key").and_then(serde_json::Value::as_str) == Some(key) {
                    return map
                        .get("placeholder")
                        .and_then(serde_json::Value::as_str)
                        // `kit::placeholder` prefixes a thin space so the caret clears the hint.
                        .map(|s| s.trim_start_matches('\u{2009}').to_owned());
                }
                map.values().find_map(|child| find(child, key))
            }
            serde_json::Value::Array(items) => items.iter().find_map(|child| find(child, key)),
            _ => None,
        }
    }
    let tree: serde_json::Value =
        serde_json::from_str(&rt.accessibility_json().to_string()).expect("valid a11y json");
    find(&tree, key)
}

#[test]
fn composer_box_matches_web_heights_for_empty_3_and_30_lines() {
    let mut rt = open_chat("composer_heights");

    // Empty draft: 6+6 box pad + (8+4+36) field area + (32+4) toolbar = 96 px.
    // (Rune draws the 1 px border inside the box bounds, unlike CSS content-box + border.)
    let empty_h = rect(&rt, "composer-box")[3];
    assert!(
        (empty_h - 96.0).abs() <= 1.0,
        "expected ~96 px empty composer-box height, got {empty_h}"
    );

    // 3 lines: 3 * 24 = 72 px field + 12 field pad + 12 box pad + 36 toolbar = 132 px.
    let three = "line one\nline two\nline three";
    rt.update(|s, _| s.draft.text = three.to_owned());
    rt.frame(1.0 / 60.0);
    let three_h = rect(&rt, "composer-box")[3];
    assert!(
        (three_h - 132.0).abs() <= 1.0,
        "expected ~132 px 3-line composer-box height, got {three_h}"
    );

    // 30 lines: caps at 12 lines (12 * 24 = 288 px field) -> 348 px total.
    let thirty = (1..=30)
        .map(|i| format!("line {i}"))
        .collect::<Vec<_>>()
        .join("\n");
    rt.update(|s, _| s.draft.text = thirty);
    rt.frame(1.0 / 60.0);
    let thirty_h = rect(&rt, "composer-box")[3];
    assert!(
        (thirty_h - 348.0).abs() <= 1.0,
        "expected ~348 px max composer-box height for 30 lines, got {thirty_h}"
    );
    assert!(thirty_h > three_h, "30-line box should be taller than 3");
}

#[test]
fn clicking_field_padding_focuses_the_composer() {
    let mut rt = open_chat("composer_padding_click");
    let box_r = rect(&rt, "composer-box");
    // 1 px border + 6 px box pad + 2 px into the 8 px top padding of the 48 px field area.
    let click_x = box_r[0] + 40.0;
    let click_y = box_r[1] + 9.0;
    rt.pointer_move(click_x, click_y);
    rt.pointer_down(click_x, click_y);
    rt.pointer_up(click_x, click_y);
    rt.frame(1.0 / 60.0);
    rt.ime(Ime::Commit("Hello".into()));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.draft.text, "Hello");
}

#[test]
fn running_composer_breathes_without_layout_change_or_layers() {
    let rt = open_chat("composer_running_glow");
    let idle_rect = rect(&rt, "composer-box");
    assert!(!rt.has_layer_effects_in_chunks());

    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("composer_running_glow");
    let bots = json!([
        {"id": "b1", "session_id": "s1", "name": "Builder", "description": "Writes code",
         "icon": "avatar:201", "status": "running"}
    ]);
    std::fs::write(dir.join("bots.json"), bots.to_string()).unwrap();
    let source = Source::Fixtures(dir);
    let (tx, requests) = mpsc::channel();
    let mut state = State::new(source.name(), tx);
    state.retry();
    loader::serve_pending(&mut state, &requests, &source);
    state.select("b1");
    loader::serve_pending(&mut state, &requests, &source);
    let mut spec = AppSpec::without_init("test_running", (1200.0, 900.0), ui::view);
    spec.poll = Some(ui::poll);
    let mut rt_run = App::new(spec)
        .init(move || state)
        .headless_runtime((1200.0, 900.0), Env::new(true, 1.0));
    rt_run.frame(1.0 / 60.0);
    assert_eq!(
        rect(&rt_run, "composer-box"),
        idle_rect,
        "running glow must not change composer-box layout"
    );
    assert!(rt_run.animating(), "running composer should animate glow");
    assert!(
        !rt_run.has_layer_effects_in_chunks(),
        "running composer glow must not create layer effects"
    );
}

#[test]
fn long_unbroken_url_wraps_inside_composer_bounds() {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("composer_long_url");
    std::fs::create_dir_all(&dir).unwrap();
    let bots = json!([
        {"id": "b1", "session_id": "s1", "name": "Builder", "description": "Writes code",
         "icon": "avatar:201", "status": "idle"}
    ]);
    std::fs::write(dir.join("bots.json"), bots.to_string()).unwrap();
    std::fs::write(dir.join("m_s1.json"), "[]").unwrap();
    let source = Source::Fixtures(dir);
    let (tx, requests) = mpsc::channel();
    let mut state = State::new(source.name(), tx);
    state.retry();
    loader::serve_pending(&mut state, &requests, &source);
    state.select("b1");
    loader::serve_pending(&mut state, &requests, &source);
    let mut spec = AppSpec::without_init("test_long_url", (390.0, 844.0), ui::view);
    spec.poll = Some(ui::poll);
    let mut rt = App::new(spec)
        .init(move || state)
        .headless_runtime((390.0, 844.0), Env::new(true, 1.0));
    rt.frame(1.0 / 60.0);

    let empty_box = rect(&rt, "composer-box");
    let long_url = "mahcode://pair?v=1&relay=https%3A%2F%2Frelay.example.com%2Fv1%2Fconnect%2Fmachine-1234567890abcdef&token=supersecretlongtokenwithoutanyspaces9876543210";
    rt.update(|s, _| s.draft.text = long_url.to_owned());
    rt.frame(1.0 / 60.0);

    let url_box = rect(&rt, "composer-box");
    let url_field = rect(&rt, "draft");
    assert!(
        url_box[2] <= empty_box[2] + 0.5,
        "composer-box must not widen for long URL: {empty_box:?} -> {url_box:?}"
    );
    assert!(
        url_field[0] >= url_box[0] && url_field[0] + url_field[2] <= url_box[0] + url_box[2] + 0.5,
        "draft field must stay inside composer-box horizontal bounds: field={url_field:?} box={url_box:?}"
    );
    assert!(
        url_field[3] > rect_h_empty_min(),
        "long unbroken URL must wrap onto multiple lines instead of overflowing horizontally: {url_field:?}"
    );
    assert!(
        url_box[3] > empty_box[3] + 10.0,
        "composer-box must grow vertically when wrapping a long URL: {empty_box:?} -> {url_box:?}"
    );
}

fn rect_h_empty_min() -> f32 {
    48.0
}

#[test]
fn draft_placeholder_follows_idle_running_offline_and_compaction_states() {
    let mut rt = open_chat("composer_placeholder_states");
    assert_eq!(placeholder(&rt, "draft").as_deref(), Some("Ask Mahcode"));

    // Summarizing wins over compacting and running.
    rt.update(|s, _| {
        let bot = &mut s.bots[0];
        bot.status = "running".into();
        bot.compacting = true;
        bot.summarizing = true;
    });
    rt.frame(1.0 / 60.0);
    assert_eq!(
        placeholder(&rt, "draft").as_deref(),
        Some("Message sends after the summary")
    );

    // Compacting next.
    rt.update(|s, _| s.bots[0].summarizing = false);
    rt.frame(1.0 / 60.0);
    assert_eq!(
        placeholder(&rt, "draft").as_deref(),
        Some("Message sends after compaction")
    );

    // Running without compaction.
    rt.update(|s, _| s.bots[0].compacting = false);
    rt.frame(1.0 / 60.0);
    assert_eq!(
        placeholder(&rt, "draft").as_deref(),
        Some("Steer current run")
    );

    // Lost connection wins over every live state.
    rt.update(|s, _| s.lost = true);
    rt.frame(1.0 / 60.0);
    assert_eq!(
        placeholder(&rt, "draft").as_deref(),
        Some("Waiting for connection…")
    );

    // Back online and idle again.
    rt.update(|s, _| {
        s.lost = false;
        s.bots[0].status = "idle".into();
    });
    rt.frame(1.0 / 60.0);
    assert_eq!(placeholder(&rt, "draft").as_deref(), Some("Ask Mahcode"));
}
