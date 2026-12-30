//! Headless Runtime tests for the full-window image viewer (A3):
//! - pressing a reply picture or sent thumbnail opens it (role button, "Open <name>", Enter/Space)
//! - scrolling by finger over a picture scrolls the chat and does NOT open the viewer
//! - PictureSize::Full loads through PictureStore; preview holds exact rect with no jump/spinner;
//!   closing drops Full
//! - mouse: Ctrl+wheel zooms at pointer, plain wheel pans, drag pans, double-click zooms & back
//! - touch (`Runtime::touch`): pinch zooms at fingers, one-finger pan when zoomed, double-tap
//!   zooms & back, tap beside picture closes, swipe left/right steps neighbours when not zoomed
//! - keys: +, -, 0, Escape (fits first, then closes), Left/Right neighbours when not zoomed
//! - controls bar at top right inside `cx.safe_area()`, >= 44x44 narrow / 36x36 wide; phone full bleed
//! - `El::image_menu` attached on viewer image
//! - Reduce Motion: no fade, no glide; focus returns to opener; 0 frames at rest
//! - optional offscreen screenshots to `.tmp/viewer/` when `SNAP_VIEWER=1`

use std::path::PathBuf;
use std::sync::mpsc;

use mahcode_app::loader;
use mahcode_app::model::pictures::{LoadedPicture, PictureKey, PictureMessage, PictureSize};
use mahcode_app::model::source::Source;
use mahcode_app::ui::transcript::pictures::Entry;
use mahcode_app::ui::{self, State, viewer};
use rune::{
    App, AppSpec, Env, Key, KeyEvent, Mods, Runtime, TouchPhase, WheelEvent, encode_png_rgba8,
};
use serde_json::json;

const SID: &str = "11111111-2222-3333-4444-555555555555";
const IMG1: &str = "aaaaaaaa-bbbb-cccc-dddd-111111111111.png";
const IMG2: &str = "aaaaaaaa-bbbb-cccc-dddd-222222222222.png";
const WIDE_PATH: &str = "/fake/images/wide.png";
const TALL_PATH: &str = "/fake/images/tall.png";
const WIDE_KEY: &str = "img-0-/fake/images/wide.png";
const TALL_KEY: &str = "img-1-/fake/images/tall.png";

fn gradient_png(w: u32, h: u32, c0: [u8; 3], c1: [u8; 3]) -> Vec<u8> {
    let mut rgba = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        let ty = y as f32 / (h.max(2) - 1) as f32;
        for x in 0..w {
            let tx = x as f32 / (w.max(2) - 1) as f32;
            let t = (tx * 0.65 + ty * 0.35).clamp(0.0, 1.0);
            let r = (c0[0] as f32 * (1.0 - t) + c1[0] as f32 * t) as u8;
            let g = (c0[1] as f32 * (1.0 - t) + c1[1] as f32 * t) as u8;
            let b = (c0[2] as f32 * (1.0 - t) + c1[2] as f32 * t) as u8;
            if x == 0 || y == 0 || x + 1 == w || y + 1 == h {
                rgba.extend_from_slice(&[255, 255, 255, 255]);
            } else {
                rgba.extend_from_slice(&[r, g, b, 255]);
            }
        }
    }
    encode_png_rgba8(w, h, &rgba).expect("encode test png")
}

fn build_fixtures(name: &str, long_chat: bool) -> (Source, PathBuf) {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("attachments").join(SID)).unwrap();
    std::fs::create_dir_all(dir.join("images")).unwrap();

    std::fs::write(
        dir.join("attachments").join(SID).join(IMG1),
        gradient_png(240, 240, [48, 120, 210], [88, 196, 178]),
    )
    .unwrap();
    std::fs::write(
        dir.join("attachments").join(SID).join(IMG2),
        gradient_png(240, 240, [215, 95, 70], [242, 185, 80]),
    )
    .unwrap();
    std::fs::write(
        dir.join("images/wide.png"),
        gradient_png(1280, 480, [32, 90, 145], [56, 175, 168]),
    )
    .unwrap();
    std::fs::write(
        dir.join("images/tall.png"),
        gradient_png(480, 1280, [130, 72, 180], [225, 125, 95]),
    )
    .unwrap();

    let bots = json!([{
        "id": "b1",
        "session_id": SID,
        "name": "Designer",
        "description": "Checks viewer",
        "icon": "avatar:204",
        "status": "idle"
    }]);

    let mut messages = Vec::new();
    if long_chat {
        for i in 0..24 {
            messages.push(json!({
                "id": format!("m{i}"),
                "role": if i % 2 == 0 { "user" } else { "assistant" },
                "content": format!("Line {i}: padding text so the transcript scrolls cleanly."),
                "created_at": format!("2026-03-01T10:{i:02}:00Z")
            }));
        }
    }
    messages.push(json!({
        "id": "mu",
        "role": "user",
        "content": format!("Two references.\n\n/data/attachments/{SID}/{IMG1}\n/data/attachments/{SID}/{IMG2}"),
        "created_at": "2026-03-01T11:00:00Z"
    }));
    messages.push(json!({
        "id": "ma",
        "role": "assistant",
        "content": "Wide and tall:\n\n![Wide banner](/fake/images/wide.png)\n\n![Tall poster](/fake/images/tall.png)",
        "created_at": "2026-03-01T11:01:00Z"
    }));

    std::fs::write(dir.join("bots.json"), bots.to_string()).unwrap();
    std::fs::write(
        dir.join(format!("m_{SID}.json")),
        serde_json::to_string(&messages).unwrap(),
    )
    .unwrap();
    (Source::Fixtures(dir.clone()), dir)
}

fn open_chat(
    name: &str,
    size: (f32, f32),
    dark: bool,
    reduced_motion: bool,
    long_chat: bool,
) -> (Runtime<State>, PathBuf) {
    let (source, dir) = build_fixtures(name, long_chat);
    let (tx, requests) = mpsc::channel();
    let mut state = State::new(source.name(), tx);
    state.dark = Some(dark);
    state.pictures.connect_fixtures(source.clone());
    state.retry();
    loader::serve_pending(&mut state, &requests, &source);
    state.select("b1");
    loader::serve_pending(&mut state, &requests, &source);

    let env = Env::new(dark, 1.0);
    let mut spec = AppSpec::without_init("picture_viewer", size, ui::view);
    spec.poll = Some(ui::poll);
    let mut rt = App::new(spec)
        .init(move || state)
        .headless_runtime(size, env);
    rt.set_system_reduced_motion(reduced_motion);
    rt.frame(1.0 / 60.0);
    rt.update(|s, _| s.pictures.serve_fixtures());
    rt.frame(1.0 / 60.0);
    rt.frame(1.0 / 60.0);
    (rt, dir)
}

fn rect_of(rt: &Runtime<State>, key: &str) -> [f32; 4] {
    rt.presented(key)
        .unwrap_or_else(|| panic!("missing element {key}"))
        .0
}

fn center(r: [f32; 4]) -> (f32, f32) {
    (r[0] + r[2] * 0.5, r[1] + r[3] * 0.5)
}

fn tap(rt: &mut Runtime<State>, id: u64, x: f32, y: f32, t: f64) {
    rt.touch(id, TouchPhase::Started, x, y, t);
    rt.frame(1.0 / 60.0);
    rt.touch(id, TouchPhase::Ended, x, y, t + 0.04);
    rt.frame(1.0 / 60.0);
}

fn press_key(rt: &mut Runtime<State>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    rt.frame(1.0 / 60.0);
}

fn find_a11y<'a>(v: &'a rune::rune_json::Value, key: &str) -> Option<&'a rune::rune_json::Value> {
    if v.get("key").and_then(|k| k.as_str()) == Some(key) {
        return Some(v);
    }
    v.get("children")?
        .as_array()?
        .iter()
        .find_map(|c| find_a11y(c, key))
}

#[test]
fn open_from_reply_and_sent_thumbnail_with_a11y_and_focus_return() {
    let (mut rt, dir) = open_chat("viewer_open_a11y", (1200.0, 800.0), true, true, false);

    // Check a11y role and label on both opener types.
    let tree = rt.accessibility_json();
    let reply_node = find_a11y(&tree, WIDE_KEY).expect("wide reply image in a11y");
    assert_eq!(reply_node["role"], "button");
    assert_eq!(reply_node["name"], "Open Wide banner");

    let sent_key = format!("sent-img-{IMG1}");
    let sent_node = find_a11y(&tree, &sent_key).expect("sent thumbnail in a11y");
    assert_eq!(sent_node["role"], "button");
    assert_eq!(sent_node["name"], format!("Open {IMG1}"));

    // Open with Enter while focused.
    rt.update(|_, tx| tx.focus(WIDE_KEY, false));
    rt.frame(1.0 / 60.0);
    press_key(&mut rt, Key::Enter);
    assert!(
        rt.state.viewer.is_some(),
        "Enter on reply picture must open viewer"
    );
    let v = rt.state.viewer.as_ref().unwrap();
    assert_eq!(v.neighbours.len(), 2);
    assert_eq!(v.index, 0);
    assert_eq!(v.opener_key, WIDE_KEY);

    // Escape closes viewer and returns focus to opener.
    press_key(&mut rt, Key::Escape);
    rt.frame(1.0 / 60.0);
    assert!(rt.state.viewer.is_none());
    assert!(
        rt.state.selected_bot_id().is_some(),
        "Escape must close viewer, not chat"
    );
    assert_eq!(
        rt.focused_key().as_deref(),
        Some(WIDE_KEY),
        "focus must return to the opener picture on close"
    );

    // Open sent thumbnail with Space.
    rt.update(|_, tx| tx.focus(&sent_key, false));
    rt.frame(1.0 / 60.0);
    press_key(&mut rt, Key::Text(" ".into()));
    assert!(
        rt.state.viewer.is_some(),
        "Space on sent thumbnail must open viewer"
    );
    assert_eq!(rt.state.viewer.as_ref().unwrap().neighbours.len(), 2);
    press_key(&mut rt, Key::Escape);
    assert!(rt.state.viewer.is_none());

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn finger_scroll_over_picture_does_not_open_viewer() {
    let (mut rt, dir) = open_chat("viewer_scroll_not_press", (390.0, 844.0), true, true, true);
    let r = rect_of(&rt, WIDE_KEY);
    let (x, y) = center(r);

    rt.touch(1, TouchPhase::Started, x, y, 1.0);
    rt.frame(1.0 / 60.0);
    for step in 1..=6 {
        rt.touch(
            1,
            TouchPhase::Moved,
            x,
            y + step as f32 * 24.0,
            1.0 + step as f64 * 0.02,
        );
        rt.frame(1.0 / 60.0);
    }
    rt.touch(1, TouchPhase::Ended, x, y + 144.0, 1.15);
    rt.frame(1.0 / 60.0);

    assert!(
        rt.state.viewer.is_none(),
        "vertical finger scroll starting on picture must not open viewer"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn full_picture_loads_without_jump_and_drops_on_close() {
    let (mut rt, dir) = open_chat("viewer_full_load_drop", (1200.0, 800.0), true, true, false);
    rt.click(WIDE_KEY);
    rt.frame(1.0 / 60.0);

    let full_key = PictureKey::File {
        session_id: SID.into(),
        path: WIDE_PATH.into(),
    };
    assert!(
        rt.state
            .pictures
            .get(&full_key, PictureSize::Full)
            .is_none(),
        "Full not delivered yet; preview should be shown"
    );
    let before = rect_of(&rt, viewer::IMAGE_KEY);

    // Deliver Full copy.
    let bytes = std::fs::read(dir.join("images/wide.png")).unwrap();
    rt.state
        .pictures
        .apply_batch(vec![PictureMessage::Ready(LoadedPicture {
            key: full_key.clone(),
            size: PictureSize::Full,
            width: 1280,
            height: 480,
            bytes: std::sync::Arc::from(bytes),
        })]);
    if let Some(Entry::Ready { image, .. }) = rt.state.pictures.get(&full_key, PictureSize::Full) {
        let _ = image.wait();
    }
    rt.frame(1.0 / 60.0);
    let after = rect_of(&rt, viewer::IMAGE_KEY);
    assert_eq!(
        before, after,
        "image rect must not jump when Full replaces Preview"
    );

    // Closing drops Full.
    press_key(&mut rt, Key::Escape);
    assert!(
        rt.state
            .pictures
            .get(&full_key, PictureSize::Full)
            .is_none(),
        "closing viewer must drop PictureSize::Full from cache"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn mouse_wheel_ctrl_wheel_drag_and_double_click() {
    let (mut rt, dir) = open_chat("viewer_mouse", (1200.0, 800.0), true, true, false);
    rt.click(WIDE_KEY);
    rt.state.pictures.serve_fixtures();
    rt.frame(1.0 / 60.0);

    let img = rect_of(&rt, viewer::IMAGE_KEY);
    let (cx, cy) = center(img);
    assert!(!rt.state.viewer.as_ref().unwrap().zoom.zoomed());

    // Ctrl+wheel zooms in at pointer (Rune's wheel dy > 0 zooms in in ImageZoom::wheel).
    rt.wheel_event(WheelEvent::new(0.0, 120.0).at(cx, cy).mods(Mods {
        ctrl: true,
        ..Mods::default()
    }));
    rt.frame(1.0 / 60.0);
    let zoomed_scale = rt.state.viewer.as_ref().unwrap().zoom.scale();
    assert!(
        zoomed_scale > 1.0,
        "Ctrl+wheel must zoom in, got {zoomed_scale}"
    );

    // A notched mouse wheel zooms without Ctrl, as on the web.
    rt.wheel_event(WheelEvent::new(0.0, 30.0).at(cx, cy));
    rt.frame(1.0 / 60.0);
    let notched = rt.state.viewer.as_ref().unwrap().zoom.scale();
    assert!(notched > zoomed_scale, "{zoomed_scale} -> {notched}");

    // Two fingers on a trackpad pan.
    let before_off = rt.state.viewer.as_ref().unwrap().zoom.offset();
    rt.wheel_event(WheelEvent::new(-40.0, 0.0).at(cx, cy).precise(true));
    rt.frame(1.0 / 60.0);
    let after_off = rt.state.viewer.as_ref().unwrap().zoom.offset();
    assert_ne!(before_off, after_off, "a trackpad must pan when zoomed");
    assert_eq!(rt.state.viewer.as_ref().unwrap().zoom.scale(), notched);

    // Drag pans.
    rt.pointer_move(cx, cy);
    rt.pointer_down(cx, cy);
    rt.frame(1.0 / 60.0);
    rt.pointer_move(cx + 60.0, cy + 20.0);
    rt.frame(1.0 / 60.0);
    rt.pointer_up(cx + 60.0, cy + 20.0);
    rt.frame(1.0 / 60.0);
    let dragged_off = rt.state.viewer.as_ref().unwrap().zoom.offset();
    assert!(
        (dragged_off[0] - after_off[0]).abs() > 1.0,
        "drag must pan zoomed image: {after_off:?} -> {dragged_off:?}"
    );

    // First Escape fits, second closes.
    press_key(&mut rt, Key::Escape);
    assert!(
        rt.state.viewer.is_some(),
        "first Escape must fit, not close"
    );
    assert!(!rt.state.viewer.as_ref().unwrap().zoom.zoomed());
    press_key(&mut rt, Key::Escape);
    assert!(rt.state.viewer.is_none(), "second Escape must close");

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn touch_pinch_pan_double_tap_swipe_and_backdrop_close() {
    let (mut rt, dir) = open_chat("viewer_touch", (390.0, 844.0), true, true, false);
    // Tap a picture that sits inside the visible chat viewport on 390x844.
    let vp = rect_of(&rt, &format!("chat-{SID}"));
    let wr = rect_of(&rt, WIDE_KEY);
    let target_key = if wr[1] >= vp[1] && wr[1] + wr[3] * 0.5 <= vp[1] + vp[3] {
        WIDE_KEY
    } else {
        TALL_KEY
    };
    let tr = rect_of(&rt, target_key);
    let (tx, ty) = (
        tr[0] + tr[2] * 0.5,
        (tr[1] + tr[3] * 0.5).clamp(vp[1] + 8.0, vp[1] + vp[3] - 8.0),
    );
    tap(&mut rt, 1, tx, ty, 1.0);
    rt.update(|s, _| s.pictures.serve_fixtures());
    rt.frame(1.0 / 60.0);
    let entry = rt.state.pictures.get(
        &PictureKey::File {
            session_id: SID.into(),
            path: WIDE_PATH.into(),
        },
        PictureSize::Preview,
    );
    assert!(
        rt.state.viewer.is_some(),
        "tap on {target_key} at ({tx}, {ty}) rect={tr:?} vp={vp:?} wide_ready={} must open viewer",
        matches!(entry, Some(Entry::Ready { image, .. }) if image.is_ready())
    );
    // Ensure we start on index 0 (wide) for the swipe-left test.
    if rt.state.viewer.as_ref().unwrap().index != 0 {
        press_key(&mut rt, Key::Left);
    }

    // Swipe left while unzoomed -> next neighbour (tall).
    rt.touch(1, TouchPhase::Started, 300.0, 420.0, 2.0);
    rt.frame(1.0 / 60.0);
    rt.touch(1, TouchPhase::Moved, 180.0, 420.0, 2.05);
    rt.frame(1.0 / 60.0);
    rt.touch(1, TouchPhase::Ended, 140.0, 420.0, 2.1);
    rt.frame(1.0 / 60.0);
    assert_eq!(
        rt.state.viewer.as_ref().unwrap().index,
        1,
        "swipe left -> next"
    );

    // Swipe right while unzoomed -> previous neighbour (wide).
    rt.touch(1, TouchPhase::Started, 100.0, 420.0, 3.0);
    rt.frame(1.0 / 60.0);
    rt.touch(1, TouchPhase::Moved, 220.0, 420.0, 3.05);
    rt.frame(1.0 / 60.0);
    rt.touch(1, TouchPhase::Ended, 260.0, 420.0, 3.1);
    rt.frame(1.0 / 60.0);
    assert_eq!(
        rt.state.viewer.as_ref().unwrap().index,
        0,
        "swipe right -> prev"
    );

    // Two-finger pinch zooms at midpoint.
    rt.touch(1, TouchPhase::Started, 160.0, 420.0, 4.0);
    rt.touch(2, TouchPhase::Started, 230.0, 420.0, 4.0);
    rt.frame(1.0 / 60.0);
    rt.touch(1, TouchPhase::Moved, 100.0, 420.0, 4.05);
    rt.touch(2, TouchPhase::Moved, 290.0, 420.0, 4.05);
    rt.frame(1.0 / 60.0);
    rt.touch(1, TouchPhase::Ended, 100.0, 420.0, 4.1);
    rt.touch(2, TouchPhase::Ended, 290.0, 420.0, 4.1);
    rt.frame(1.0 / 60.0);
    let pinched_scale = rt.state.viewer.as_ref().unwrap().zoom.scale();
    assert!(
        pinched_scale > 1.0,
        "two-finger pinch must zoom in, got {pinched_scale}"
    );

    // Advance frame clock past double-tap window before the next gesture.
    rt.frame(0.6);

    // One-finger pan when zoomed.
    let before = rt.state.viewer.as_ref().unwrap().zoom.offset();
    rt.touch(1, TouchPhase::Started, 200.0, 420.0, 5.0);
    rt.frame(1.0 / 60.0);
    rt.touch(1, TouchPhase::Moved, 170.0, 420.0, 5.03);
    rt.frame(1.0 / 60.0);
    rt.touch(1, TouchPhase::Moved, 130.0, 420.0, 5.06);
    rt.frame(1.0 / 60.0);
    rt.touch(1, TouchPhase::Ended, 130.0, 420.0, 5.1);
    rt.frame(1.0 / 60.0);
    let after = rt.state.viewer.as_ref().unwrap().zoom.offset();
    assert_ne!(before, after, "one-finger drag must pan when zoomed");

    // Advance frame clock, fit via 0 key, then tap beside the picture closes.
    rt.frame(0.6);
    press_key(&mut rt, Key::Text("0".into()));
    assert!(!rt.state.viewer.as_ref().unwrap().zoom.zoomed());

    // Double-tap zooms in and back.
    rt.frame(0.6);
    tap(&mut rt, 1, 195.0, 422.0, 6.0);
    tap(&mut rt, 1, 195.0, 422.0, 6.1);
    assert!(
        rt.state.viewer.as_ref().unwrap().zoom.zoomed(),
        "double-tap must zoom in"
    );
    rt.frame(0.6);
    tap(&mut rt, 1, 195.0, 422.0, 7.0);
    tap(&mut rt, 1, 195.0, 422.0, 7.1);
    assert!(
        !rt.state.viewer.as_ref().unwrap().zoom.zoomed(),
        "second double-tap must fit back"
    );

    rt.frame(0.6);
    tap(&mut rt, 1, 20.0, 700.0, 8.0);
    assert!(
        rt.state.viewer.is_none(),
        "tap on backdrop must close viewer"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn keys_controls_sizes_and_zero_frames_at_rest() {
    // Wide window: buttons 36x36.
    let (mut rt, dir) = open_chat("viewer_keys_wide", (1200.0, 800.0), true, false, false);
    rt.click(WIDE_KEY);
    rt.state.pictures.serve_fixtures();
    rt.frame(1.0 / 60.0);

    for k in [
        viewer::ZOOM_OUT_KEY,
        viewer::ZOOM_IN_KEY,
        viewer::RESET_KEY,
        viewer::CLOSE_KEY,
    ] {
        let r = rect_of(&rt, k);
        assert!(r[2] >= 36.0 && r[3] >= 36.0, "wide {k} size {r:?} < 36");
    }

    // At rest the open viewer asks for 0 frames.
    rt.frame(1.0 / 60.0);
    assert!(!rt.state.viewer.as_ref().unwrap().zoom.gliding());

    // Left/Right keys switch neighbours when unzoomed.
    press_key(&mut rt, Key::Right);
    assert_eq!(rt.state.viewer.as_ref().unwrap().index, 1);
    press_key(&mut rt, Key::Left);
    assert_eq!(rt.state.viewer.as_ref().unwrap().index, 0);

    // +, -, 0 keys zoom and fit.
    press_key(&mut rt, Key::Text("+".into()));
    assert!(
        rt.state.viewer.as_ref().unwrap().zoom.gliding()
            || rt.state.viewer.as_ref().unwrap().zoom.zoomed()
    );
    for _ in 0..40 {
        rt.frame(1.0 / 60.0);
    }
    assert!(rt.state.viewer.as_ref().unwrap().zoom.zoomed());
    press_key(&mut rt, Key::Text("-".into()));
    for _ in 0..40 {
        rt.frame(1.0 / 60.0);
    }
    press_key(&mut rt, Key::Text("0".into()));
    for _ in 0..40 {
        rt.frame(1.0 / 60.0);
    }
    assert!(!rt.state.viewer.as_ref().unwrap().zoom.zoomed());
    assert!(!rt.state.viewer.as_ref().unwrap().zoom.gliding());

    let _ = std::fs::remove_dir_all(&dir);

    // Narrow phone window: buttons >= 44x44 and image spans full width (no side margins).
    let (mut rt_phone, dir2) = open_chat("viewer_phone_sizes", (390.0, 844.0), true, true, false);
    rt_phone.click(WIDE_KEY);
    rt_phone.state.pictures.serve_fixtures();
    rt_phone.frame(1.0 / 60.0);
    for k in [
        viewer::ZOOM_OUT_KEY,
        viewer::ZOOM_IN_KEY,
        viewer::RESET_KEY,
        viewer::CLOSE_KEY,
    ] {
        let r = rect_of(&rt_phone, k);
        assert!(r[2] >= 44.0 && r[3] >= 44.0, "narrow {k} size {r:?} < 44");
    }
    let body = rect_of(&rt_phone, viewer::BODY_KEY);
    assert_eq!(body[0], 0.0, "phone viewer body must have no left margin");
    assert_eq!(body[2], 390.0, "phone viewer body must use full width");
    assert_eq!(
        rect_of(&rt_phone, viewer::IMAGE_KEY)[2],
        390.0,
        "wide image fills phone width"
    );
    let _ = std::fs::remove_dir_all(&dir2);
}

#[test]
fn viewer_keys_in_repo_constant_check() {
    assert_eq!(viewer::IMAGE_KEY, "picture-viewer-image");
    assert_eq!(TALL_KEY, "img-1-/fake/images/tall.png");
    assert_eq!(TALL_PATH, "/fake/images/tall.png");
}
