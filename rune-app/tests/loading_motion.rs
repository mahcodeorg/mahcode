//! The shared loading look (`kit::loading_pane`, `kit::loading_line`, `kit::skeleton`): it fades
//! in after a short wait, never draws a layer at rest, repaints only itself, stands still under
//! reduced motion, says its label once to accessibility, and stops drawing once the load is over.

use mahcode_app::ui::kit::{
    self, LOADING_DELAY_SECS, STAGE_IN_SECS, Theme, loading_block, loading_line, loading_pane,
};
use rune::{App, AppSpec, Cx, El, Env, Runtime, ScrollSpec, col, el};
use rune_runtime::runtime::paint::spatial::with_spatial_nodes_enabled;

const SIZE: (f32, f32) = (420.0, 320.0);
const LABEL: &str = "Loading invented things…";

#[derive(Clone, Copy, Debug, PartialEq)]
enum Look {
    Pane,
    Block,
    Line,
    Skeleton,
}

#[derive(Clone, Copy, PartialEq)]
enum Phase {
    Loading,
    Done,
    Failed,
}

#[derive(Clone, Copy)]
struct St {
    look: Look,
    phase: Phase,
    scroll: bool,
}

fn view(st: &St, cx: &mut Cx<St>) -> El {
    let theme = Theme::new(true);
    let rm = cx.is_reduced_motion();
    let body = match st.phase {
        Phase::Done => rune::text("Invented content").key("content"),
        Phase::Failed => {
            kit::note(&theme, "Could not load the invented things", theme.danger).key("failure")
        }
        Phase::Loading => match st.look {
            Look::Pane => loading_pane(&theme, "ld", LABEL, rm),
            Look::Block => col().w(220.0).child(loading_block(&theme, "ld", LABEL, rm)),
            Look::Line => loading_line(&theme, "ld", LABEL, rm),
            Look::Skeleton => col()
                .w(240.0)
                .child(kit::skeleton(&theme, 3, true).key("ld")),
        },
    };
    let panel = col()
        .w(SIZE.0)
        .h(SIZE.1)
        .shrink_by(0.0)
        .padding(16.0)
        .child(body);
    if st.scroll {
        // Rune reports damage per draw chunk. Paint the stationary backdrop in the
        // parent chunk and the loading widget in the scroll content's chunk.
        col().w(SIZE.0).h(SIZE.1).fill(theme.panel).child(
            col()
                .key("loading-test-viewport")
                .w_full()
                .h_full()
                .scroll(ScrollSpec::default())
                .child(panel)
                .child(el().h(8.0).shrink_by(0.0)),
        )
    } else {
        panel.fill(theme.panel)
    }
}

fn open(name: &'static str, look: Look, reduced: bool, scroll: bool) -> Runtime<St> {
    let mut rt = App::new(AppSpec::without_init(name, SIZE, view))
        .init(move || St {
            look,
            phase: Phase::Loading,
            scroll,
        })
        .headless_runtime(SIZE, Env::new(true, 1.0));
    rt.set_paint_keep_copies(scroll);
    rt.set_system_reduced_motion(reduced);
    rt.frame(0.0);
    rt
}

fn tick(rt: &mut Runtime<St>, secs: f64) {
    let dt = 1.0 / 60.0;
    for _ in 0..(secs / dt).round().max(1.0) as usize {
        rt.frame(dt);
    }
}

/// Frames drawn over `secs` when frames are only drawn while something asks for them.
fn frames_asked(rt: &mut Runtime<St>, secs: f64) -> usize {
    let mut drawn = 0;
    let start = rt.clock();
    for frame in 1..=(secs * 60.0) as usize {
        let t = start + frame as f64 / 60.0;
        if rt.animating() || rt.wake_deadline().is_some_and(|d| d <= t + 1e-9) {
            rt.frame(t - rt.clock());
            drawn += 1;
        }
    }
    drawn
}

fn opacity(rt: &Runtime<St>) -> f32 {
    rt.presented("ld")
        .expect("the loading widget is on screen")
        .1
}

const SETTLED: f64 = LOADING_DELAY_SECS + STAGE_IN_SECS + 0.2;

#[test]
fn a_quick_load_does_not_flash_and_a_slow_one_fades_in() {
    for look in [Look::Pane, Look::Line] {
        let mut rt = open("ld_fade", look, false, false);
        tick(&mut rt, LOADING_DELAY_SECS * 0.5);
        assert!(
            opacity(&rt) < 0.05,
            "visible before the wait: {}",
            opacity(&rt)
        );
        tick(&mut rt, SETTLED);
        assert!(
            (opacity(&rt) - 1.0).abs() < 0.01,
            "not faded in: {}",
            opacity(&rt)
        );
    }
    // A load over before the wait never showed anything and leaves nothing drawing.
    let mut rt = open("ld_quick", Look::Pane, false, false);
    tick(&mut rt, LOADING_DELAY_SECS * 0.5);
    rt.update(|s, _| s.phase = Phase::Done);
    tick(&mut rt, 0.1);
    assert!(rt.presented("ld").is_none());
    assert_eq!(frames_asked(&mut rt, 1.0), 0);
}

#[test]
fn reduced_motion_is_still_and_shows_at_once() {
    for look in [Look::Pane, Look::Block, Look::Line, Look::Skeleton] {
        let mut rt = open("ld_reduced", look, true, false);
        tick(&mut rt, 0.05);
        assert!(
            (opacity(&rt) - 1.0).abs() < 0.01,
            "hidden at first under reduced motion"
        );
        assert!(rt.presented("ld-label-hi").is_none(), "the label shimmers");
        tick(&mut rt, 0.5);
        assert!(!rt.animating(), "something moves under reduced motion");
        assert_eq!(
            frames_asked(&mut rt, 1.0),
            0,
            "frames drawn under reduced motion"
        );
    }
}

#[test]
fn no_layer_once_the_entrance_is_over() {
    with_spatial_nodes_enabled(true, || {
        for look in [Look::Pane, Look::Block, Look::Line, Look::Skeleton] {
            let mut rt = open("ld_layer", look, false, false);
            tick(&mut rt, SETTLED);
            for _ in 0..90 {
                rt.frame(1.0 / 60.0);
                assert!(!rt.has_layer_effects_in_chunks(), "a layer at rest");
            }
            assert!(
                frames_asked(&mut rt, 1.0) > 0,
                "the {look:?} loading look stands still at opacity {}, deadline {:?}",
                opacity(&rt),
                rt.wake_deadline()
            );
        }
    });
}

#[test]
fn only_the_widget_is_repainted() {
    with_spatial_nodes_enabled(true, || {
        for look in [Look::Block, Look::Line, Look::Skeleton] {
            let mut rt = open("ld_damage", look, false, true);
            tick(&mut rt, SETTLED);
            let r = rt.presented("ld").expect("widget").0;
            let (x0, y0, x1, y1) = (r[0] - 2.0, r[1] - 2.0, r[0] + r[2] + 2.0, r[1] + r[3] + 2.0);
            let mut seen = 0;
            for _ in 0..60 {
                rt.frame(1.0 / 60.0);
                let hints = rt.damage_hints().unwrap_or_else(|| {
                    panic!(
                        "damage hints while loading {look:?}, layers: {}",
                        rt.has_layer_effects_in_chunks()
                    )
                });
                assert!(hints.full_reason.is_none(), "{:?}", hints.full_reason);
                for d in hints.dirty_rects() {
                    seen += 1;
                    let d = d.map(|v| v as f32);
                    assert!(
                        d[0] >= x0 && d[1] >= y0 && d[2] <= x1 && d[3] <= y1,
                        "damage {d:?} outside the widget {r:?}"
                    );
                }
            }
            assert!(
                seen > 0,
                "{look:?}: nothing was repainted at opacity {}, deadline {:?}, motion {:?}",
                opacity(&rt),
                rt.wake_deadline(),
                rt.animating_reasons()
            );
        }
    });
}

#[test]
fn frames_stop_when_the_content_arrives_or_the_load_fails() {
    for end in [Phase::Done, Phase::Failed] {
        for look in [Look::Pane, Look::Line, Look::Skeleton] {
            let mut rt = open("ld_end", look, false, false);
            tick(&mut rt, SETTLED);
            assert!(
                frames_asked(&mut rt, 1.0) > 0,
                "no frames while loading {look:?} at opacity {}, deadline {:?}",
                opacity(&rt),
                rt.wake_deadline()
            );
            rt.update(move |s, _| s.phase = end);
            tick(&mut rt, 0.2);
            assert!(rt.presented("ld").is_none(), "the loading look stays");
            assert_eq!(frames_asked(&mut rt, 2.0), 0, "frames after the load ended");
        }
    }
}

#[test]
fn the_label_is_said_once() {
    for reduced in [false, true] {
        let mut rt = open("ld_a11y", Look::Pane, reduced, false);
        tick(&mut rt, SETTLED);
        let tree = format!("{:?}", rt.accessibility_tree());
        assert_eq!(tree.matches(LABEL).count(), 1, "{tree}");
    }
}
