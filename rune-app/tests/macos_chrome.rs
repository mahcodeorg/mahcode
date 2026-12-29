//! Headless tests for the macOS traffic-light strip, drag region, full-screen collapse,
//! and zero-inset behavior on other platforms.

use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};

use mahcode_app::loader;
use mahcode_app::model::sidebar::worker;
use mahcode_app::model::source::Source;
use mahcode_app::ui::overview;
use mahcode_app::ui::{self, Request, State};
use rune::{App, AppSpec, Chrome, Env, Runtime, TitlebarAction};
use serde_json::{Value, json};

const WIDE: (f32, f32) = (1400.0, 900.0);
const NARROW: (f32, f32) = (390.0, 760.0);

fn fixtures(name: &str, session_count: usize) -> Source {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    std::fs::create_dir_all(&dir).unwrap();
    let write = |file: &str, body: Value| {
        std::fs::write(dir.join(file), body.to_string()).unwrap();
    };
    write(
        "bots.json",
        json!([
            {"id": "b1", "session_id": "s1", "name": "Gardener", "project_id": "p1"}
        ]),
    );
    write("projects.json", json!([{"id": "p1", "name": "greenhouse"}]));
    write(
        "workspaces_p1.json",
        json!([{"id": "w1", "project_id": "p1", "kind": "primary", "name": "greenhouse"}]),
    );
    let sessions: Vec<Value> = (0..session_count)
        .map(|i| {
            json!({
                "id": format!("sub-{i}"),
                "owner_session_id": "s1",
                "title": format!("Seedling task {i}"),
                "status": "completed",
                "updated_at": "2026-03-01T10:00:00Z",
            })
        })
        .collect();
    write("sessions.json", Value::Array(sessions));
    write("m_s1.json", json!([]));
    Source::Fixtures(dir)
}

struct Harness {
    rt: Runtime<State>,
    _requests: Receiver<Request>,
}

impl Harness {
    fn new(name: &str, size: (f32, f32), select_bot: bool) -> Self {
        Self::with_options(name, size, select_bot, false, 0)
    }

    fn with_options(
        name: &str,
        size: (f32, f32),
        select_bot: bool,
        open_overview: bool,
        session_count: usize,
    ) -> Self {
        let source = fixtures(name, session_count);
        let (send, requests) = mpsc::channel();
        let mut state = State::new(source.name(), send);
        state.retry();
        loader::serve_pending(&mut state, &requests, &source);
        worker::fetch_all_sync(&source, |want, result| state.apply_sidebar(&want, result));
        state.sidebar.seed_collapsed();
        if select_bot {
            state.select("b1");
            loader::serve_pending(&mut state, &requests, &source);
            if open_overview {
                let place = overview::place(size.0, size.0 < ui::NARROW);
                state.overview.set_open(place, true);
            }
        }
        let spec = AppSpec::without_init("test", size, ui::view);
        let rt = App::new(spec)
            .chrome(Chrome {
                drag_regions: true,
                ..Chrome::DEFAULT
            })
            .init(move || state)
            .headless_runtime(size, Env::new(true, 1.0));
        let mut h = Self {
            rt,
            _requests: requests,
        };
        h.settle();
        h
    }

    fn settle(&mut self) {
        for _ in 0..60 {
            self.rt.frame(1.0 / 60.0);
        }
    }

    fn rect(&self, key: &str) -> [f32; 4] {
        self.rt
            .presented(key)
            .unwrap_or_else(|| panic!("missing {key}"))
            .0
    }
}

fn traffic_light_overlaps(rt: &Runtime<State>, lights: &[[f32; 4]; 3]) -> Vec<(String, [f32; 4])> {
    let m = 4.0;
    let left = lights.iter().map(|r| r[0]).fold(f32::INFINITY, f32::min) - m;
    let top = lights.iter().map(|r| r[1]).fold(f32::INFINITY, f32::min) - m;
    let right = lights
        .iter()
        .map(|r| r[0] + r[2])
        .fold(f32::NEG_INFINITY, f32::max)
        + m;
    let bottom = lights
        .iter()
        .map(|r| r[1] + r[3])
        .fold(f32::NEG_INFINITY, f32::max)
        + m;
    rt.elements()
        .into_iter()
        .filter_map(|e| {
            let drawn = e.text.is_some() || matches!(e.role, "icon" | "button" | "textbox");
            let v = e.visible;
            let (x1, y1) = (v[0] + v[2], v[1] + v[3]);
            (drawn
                && e.opacity > 0.01
                && v[2] > 0.0
                && v[3] > 0.0
                && v[0] < right
                && x1 > left
                && v[1] < bottom
                && y1 > top)
                .then_some((e.path, e.visible))
        })
        .collect()
}

#[test]
fn traffic_lights_overlap_no_control_in_wide_or_narrow() {
    for (name, size, select_bot) in [
        ("chrome_wide", WIDE, true),
        ("chrome_narrow_sidebar", NARROW, false),
        ("chrome_narrow_chat", NARROW, true),
    ] {
        let h = Harness::new(name, size, select_bot);
        let lights =
            h.rt.core()
                .headless_chrome_current()
                .traffic_light_rects_in(size.0, false)
                .expect("headless macOS chrome models traffic lights");
        let overlaps = traffic_light_overlaps(&h.rt, &lights);
        assert!(
            overlaps.is_empty(),
            "{name}: traffic lights overlapped controls: {overlaps:?}"
        );

        let strip = h.rect("titlebar-strip");
        let lights_bottom = lights.iter().map(|r| r[1] + r[3]).fold(0.0, f32::max);
        assert!(
            strip[3] > lights_bottom,
            "{name}: strip height {} must clear lights bottom {lights_bottom}",
            strip[3]
        );
        assert!(
            strip[0].abs() < 0.5 && (strip[2] - size.0).abs() < 0.5,
            "{name}: strip {strip:?} must span full window width {}",
            size.0
        );
        if size == WIDE {
            let sidebar_header = h.rect("sidebar-tabs-header");
            let chat_header = h.rect("chat-head");
            assert!(
                sidebar_header[1] >= strip[3] - 0.5,
                "{name}: sidebar header y={} must start below strip {}",
                sidebar_header[1],
                strip[3]
            );
            assert!(
                (sidebar_header[1] - chat_header[1]).abs() < 0.5,
                "{name}: sidebar header y={} and chat header y={} must align",
                sidebar_header[1],
                chat_header[1]
            );
        } else if !select_bot {
            let header = h.rect("sidebar-tabs-header");
            assert!(
                header[1] >= strip[3] - 0.5,
                "{name}: sidebar header y={} must start below strip {}",
                header[1],
                strip[3]
            );
        } else {
            let chat_header = h.rect("chat-head");
            assert!(
                chat_header[1] >= strip[3] - 0.5,
                "{name}: chat header y={} must start below strip {}",
                chat_header[1],
                strip[3]
            );
        }
    }
}

#[test]
fn titlebar_strip_drags_the_window() {
    let mut h = Harness::new("chrome_drag", WIDE, true);
    let strip = h.rect("titlebar-strip");
    let x = strip[0] + strip[2] * 0.5;
    let y = strip[1] + strip[3] * 0.5;
    h.rt.pointer_move(x, y);
    h.rt.pointer_down(x, y);
    // macOS drags from the press itself, Linux once the pointer has moved a few points.
    let mut action = h.rt.take_titlebar_action();
    if action.is_none() {
        h.rt.pointer_move(x + 10.0, y);
        action = h.rt.take_titlebar_action();
    }
    assert_eq!(action, Some(TitlebarAction::Drag));
    h.rt.pointer_up(x, y);
}

#[test]
fn full_screen_hides_the_strip_when_inset_is_zero() {
    let mut h = Harness::new("chrome_fullscreen", WIDE, true);
    assert!(h.rt.presented("titlebar-strip").is_some());
    assert!(h.rect("sidebar-tabs-header")[1] > 0.0);

    // Entering full screen on macOS drops `titlebar_inset()` to 0.
    h.rt.set_titlebar_inset(0.0);
    h.settle();
    assert!(
        h.rt.presented("titlebar-strip").is_none(),
        "full screen must hide titlebar-strip"
    );
    assert!(
        h.rect("sidebar-tabs-header")[1].abs() < 0.5,
        "sidebar header should sit at y=0 in full screen, got {:?}",
        h.rect("sidebar-tabs-header")
    );
    assert!(
        h.rect("chat-head")[1].abs() < 0.5,
        "chat header should sit at y=0 in full screen, got {:?}",
        h.rect("chat-head")
    );

    // Exiting full screen restores the strip.
    h.rt.set_titlebar_inset(Chrome::DEFAULT.titlebar_inset());
    h.settle();
    assert!(h.rt.presented("titlebar-strip").is_some());
    assert!(h.rect("sidebar-tabs-header")[1] > 0.0);
    assert!(h.rect("chat-head")[1] > 0.0);
}

#[test]
fn wide_overview_card_fits_under_the_strip() {
    let h = Harness::with_options("chrome_wide_overview", WIDE, true, true, 24);
    let strip = h.rect("titlebar-strip");
    let card = h.rect("overview-b1");
    assert!(
        card[1] >= strip[3] - 0.5,
        "overview card top y={} must be below strip height {}",
        card[1],
        strip[3]
    );
    assert!(
        card[1] + card[3] <= WIDE.1 + 0.5,
        "overview card bottom {} must fit within window height {}",
        card[1] + card[3],
        WIDE.1
    );
}

#[cfg(not(target_os = "macos"))]
#[test]
fn non_macos_has_zero_inset_and_no_strip() {
    let source = fixtures("chrome_non_macos", 0);
    let (send, requests) = mpsc::channel();
    let mut state = State::new(source.name(), send);
    state.retry();
    loader::serve_pending(&mut state, &requests, &source);
    worker::fetch_all_sync(&source, |want, result| state.apply_sidebar(&want, result));
    state.sidebar.seed_collapsed();
    let mut rt = Runtime::new(state, ui::view, WIDE, Env::new(true, 1.0));
    for _ in 0..60 {
        rt.frame(1.0 / 60.0);
    }
    assert!(rt.presented("titlebar-strip").is_none());
    let header = rt.presented("sidebar-tabs-header").expect("header").0;
    assert!(header[1].abs() < 0.5, "header y={}", header[1]);
}
