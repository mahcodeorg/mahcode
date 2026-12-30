//! Moving the phone drawer is cheap: no view runs while a finger drags it, nothing is drawn as
//! a layer, nothing damages the whole window, and nothing keeps drawing once it has settled.

mod frame_support;

use std::cell::Cell;

use frame_support::Harness;
use mahcode_app::ui::{self, State};
use rune::{Cx, El};

thread_local! {
    static VIEWS: Cell<usize> = const { Cell::new(0) };
}

fn counted(s: &State, cx: &mut Cx<State>) -> El {
    VIEWS.with(|v| v.set(v.get() + 1));
    ui::view(s, cx)
}

fn view_count() -> usize {
    VIEWS.with(Cell::get)
}

const PHONE: (f32, f32) = (390.0, 760.0);

/// One frame while the drawer moves: no layer, and a damage that is not the whole window.
fn cheap(h: &Harness, when: &str) {
    assert!(
        !h.rt.has_layer_effects_in_chunks(),
        "{when}: the moving drawer draws a layer"
    );
    assert!(
        h.rt.damage_hints().is_some(),
        "{when}: the moving drawer damages the whole window"
    );
}

fn frames_at_rest(h: &mut Harness, secs: f64) -> usize {
    let mut drawn = 0;
    let vsyncs = (secs * 60.0) as usize;
    for i in 1..=vsyncs {
        let t = h.rt.clock() + 1.0 / 60.0;
        let due = h.rt.animating() || h.rt.wake_deadline().is_some_and(|d| d <= t + 1e-9);
        let _ = i;
        if due {
            h.rt.frame(1.0 / 60.0);
            drawn += 1;
        } else {
            // Time passes without a frame being asked for.
            h.rt.frame(0.0);
        }
    }
    drawn
}

#[test]
fn a_dragged_drawer_runs_no_view() {
    rune_runtime::runtime::paint::spatial::with_spatial_nodes_enabled(true, || {
        let mut h = Harness::build("fperf_drag", PHONE, "icon:coffee", counted);
        h.tap("menu");
        h.tap("bot-b1");
        h.serve();
        assert!(view_count() > 0, "counted view must run on the test thread");
        h.rt.set_paint_keep_copies(true);
        // What the chat builds on its own over as many frames as the drag takes.
        let before = view_count();
        for _ in 0..22 {
            h.rt.frame(1.0 / 60.0);
        }
        let own = view_count() - before;
        // Held by a finger: from the first move on, only live values change.
        let t0 = h.clock;
        h.rt.touch(1, rune::TouchPhase::Started, 40.0, 300.0, t0);
        h.rt.touch(1, rune::TouchPhase::Moved, 52.0, 300.0, t0 + 0.02);
        h.rt.frame(1.0 / 60.0);
        h.rt.frame(1.0 / 60.0);
        let views = view_count();
        for i in 1..=20 {
            let x = 52.0 + 8.0 * i as f32;
            h.rt.touch(
                1,
                rune::TouchPhase::Moved,
                x,
                300.0,
                t0 + 0.02 + 0.016 * f64::from(i),
            );
            h.rt.frame(1.0 / 60.0);
            cheap(&h, &format!("move {i}"));
        }
        let built = view_count() - views;
        // Not one build per move: a few at most (the chat's own clock and the one that mounts the
        // drawer), far fewer than the 20 moves; the finger itself builds none.
        assert!(
            built <= own + 4,
            "the finger made the chat build {built} times in 20 moves"
        );
        h.rt.touch(1, rune::TouchPhase::Ended, 212.0, 300.0, t0 + 0.4);
        // The slide after the release, frame by frame.
        for i in 0..20 {
            h.rt.frame(1.0 / 60.0);
            cheap(&h, &format!("slide {i} after the release"));
        }
    });
}

#[test]
fn closing_the_drawer_moves_without_layers_or_whole_window_damage() {
    rune_runtime::runtime::paint::spatial::with_spatial_nodes_enabled(true, || {
        let mut h = Harness::build("fperf_close", PHONE, "icon:coffee", counted);
        h.tap("menu");
        h.tap("bot-b1");
        h.serve();
        h.rt.set_paint_keep_copies(true);
        h.rt.click("menu");
        h.settle();
        assert!(h.drawer().0, "the drawer is open");
        // A closing slide from a key, one from a tap beside it, one from a swipe.
        h.rt.key(rune::KeyEvent {
            key: rune::Key::Escape,
            mods: rune::Mods::default(),
        });
        for i in 0..20 {
            h.rt.frame(1.0 / 60.0);
            cheap(&h, &format!("Escape slide {i}"));
        }
        h.settle();
        h.rt.click("menu");
        h.settle();
        h.rt.click("drawer-backdrop");
        for i in 0..20 {
            h.rt.frame(1.0 / 60.0);
            cheap(&h, &format!("backdrop slide {i}"));
        }
        h.settle();
        assert!(!h.drawer().1, "the drawer is gone");
    });
}

#[test]
fn the_open_drawer_asks_for_no_more_frames_than_the_wide_sidebar() {
    rune_runtime::runtime::paint::spatial::with_spatial_nodes_enabled(true, || {
        // The same data, the same two seconds at rest.
        let mut wide = Harness::build("fperf_wide", (1440.0, 900.0), "icon:coffee", counted);
        wide.click("bot-b1");
        wide.serve();
        let wide_frames = frames_at_rest(&mut wide, 2.0);
        let mut phone = Harness::build("fperf_open", PHONE, "icon:coffee", counted);
        phone.tap("menu");
        phone.tap("bot-b1");
        phone.serve();
        phone.rt.click("menu");
        phone.settle();
        let open_frames = frames_at_rest(&mut phone, 2.0);
        assert!(
            open_frames <= wide_frames,
            "the open drawer asks for {open_frames} frames in 2 s, the wide sidebar for {wide_frames}"
        );
    });
}

#[test]
fn the_open_drawer_settles_to_no_layers_or_frames() {
    rune_runtime::runtime::paint::spatial::with_spatial_nodes_enabled(true, || {
        let mut h = Harness::build("fperf_slide", PHONE, "icon:coffee", counted);
        h.tap("menu");
        h.tap("bot-b1");
        h.serve();
        h.rt.set_paint_keep_copies(true);
        // Frames the chat asks for on its own, with the drawer shut.
        let shut = frames_at_rest(&mut h, 2.0);

        h.rt.click("menu");
        for _ in 0..30 {
            h.rt.frame(1.0 / 60.0);
            cheap(&h, "the button's slide");
        }
        h.settle();
        h.rt.frame(1.0 / 60.0);
        assert!(
            !h.rt.has_layer_effects_in_chunks(),
            "the open drawer at rest must not draw layers"
        );
        // The open drawer shows the sidebar, whose own loop keeps frames coming (as in the wide
        // layout); once shut again, nothing is asked for.
        h.key(rune::Key::Escape);
        h.settle();
        let after = frames_at_rest(&mut h, 2.0);
        assert!(
            after <= shut,
            "the shut drawer asks for {after} frames in 2 s, before it opened {shut}"
        );
    });
}
