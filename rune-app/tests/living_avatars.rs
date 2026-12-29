//! Headless Runtime tests for living bot avatars and pulsing status rings.

use mahcode_app::ui::kit::{Theme, avatar};
use rune::{App, AppSpec, Cx, El, Env, col, el, row};

fn tick<S: 'static>(rt: &mut rune::Runtime<S>, secs: f64, dt: f64) {
    let steps = (secs / dt).round().max(1.0) as usize;
    for _ in 0..steps {
        rt.frame(dt);
    }
}

#[test]
fn idle_thinking_sleepy_blink_timing_and_staggered_start() {
    #[derive(Clone, Copy)]
    struct St {
        mood: avatar::Mood,
        icon: &'static str,
    }
    fn view(st: &St, _: &mut Cx<St>) -> El {
        let theme = Theme::new(true);
        col().w(120.0).h(120.0).child(avatar::view(
            avatar::Face {
                name: "Bot",
                icon: st.icon,
                color: "purple",
                mood: st.mood,
            },
            56.0,
            &theme,
        ))
    }

    // Idle (index 0, delay 0.0s): blink at 4.80..4.93s, double blink at 8.80..8.93s & 9.10..9.23s.
    let mut rt = App::new(AppSpec::without_init("idle", (120.0, 120.0), view))
        .init(|| St {
            mood: avatar::Mood::Idle,
            icon: "avatar:200",
        })
        .headless_runtime((120.0, 120.0), Env::new(true, 1.0));
    rt.frame(0.0);
    let (_, b0) = rt.presented("av-blink").expect("idle blink at t=0");
    assert!(b0 < 0.01, "idle blink off at t=0, got {b0}");

    tick(&mut rt, 4.85, 1.0 / 24.0);
    let (_, b1) = rt.presented("av-blink").expect("idle blink at t=4.85");
    assert!(b1 > 0.99, "idle blink on at t=4.85, got {b1}");

    tick(&mut rt, 0.15, 1.0 / 24.0);
    let (_, b2) = rt.presented("av-blink").expect("idle blink at t=5.00");
    assert!(b2 < 0.01, "idle blink off at t=5.00, got {b2}");

    // Staggered start: avatar:201 (index 1, delay 0.47s) is NOT blinking at t=4.85s,
    // and IS blinking at t=5.32s.
    let mut rt_stagger = App::new(AppSpec::without_init("stagger", (120.0, 120.0), view))
        .init(|| St {
            mood: avatar::Mood::Idle,
            icon: "avatar:201",
        })
        .headless_runtime((120.0, 120.0), Env::new(true, 1.0));
    rt_stagger.frame(0.0);
    tick(&mut rt_stagger, 4.85, 1.0 / 24.0);
    let (_, s_early) = rt_stagger
        .presented("av-blink")
        .expect("stagger blink @4.85");
    assert!(
        s_early < 0.01,
        "avatar:201 should not blink yet at 4.85s, got {s_early}"
    );

    tick(&mut rt_stagger, 0.47, 1.0 / 24.0);
    let (_, s_on) = rt_stagger
        .presented("av-blink")
        .expect("stagger blink @5.32");
    assert!(s_on > 0.99, "avatar:201 should blink at 5.32s, got {s_on}");

    // Thinking (index 0): blink at 5.46..5.59s.
    let mut rt_think = App::new(AppSpec::without_init("think", (120.0, 120.0), view))
        .init(|| St {
            mood: avatar::Mood::Thinking,
            icon: "avatar:200",
        })
        .headless_runtime((120.0, 120.0), Env::new(true, 1.0));
    rt_think.frame(0.0);
    let (_, th0) = rt_think.presented("av-blink").expect("think blink @0");
    assert!(th0 < 0.01);
    tick(&mut rt_think, 5.50, 1.0 / 24.0);
    let (_, th1) = rt_think.presented("av-blink").expect("think blink @5.50");
    assert!(th1 > 0.99, "thinking blink on at 5.50s, got {th1}");

    // Sleepy (index 0): long blink at 5.04..5.46s.
    let mut rt_sleep = App::new(AppSpec::without_init("sleep", (120.0, 120.0), view))
        .init(|| St {
            mood: avatar::Mood::Sleepy,
            icon: "avatar:200",
        })
        .headless_runtime((120.0, 120.0), Env::new(true, 1.0));
    rt_sleep.frame(0.0);
    tick(&mut rt_sleep, 5.20, 1.0 / 20.0);
    let (_, sl1) = rt_sleep.presented("av-blink").expect("sleepy blink @5.20");
    assert!(sl1 > 0.99, "sleepy long blink on at 5.20s, got {sl1}");
}

#[test]
fn reduced_motion_and_static_kinds_do_not_animate() {
    #[derive(Clone, Copy)]
    struct St {
        icon: &'static str,
        mood: avatar::Mood,
        motion: bool,
    }
    fn view(st: &St, _: &mut Cx<St>) -> El {
        let mut theme = Theme::new(true);
        theme.avatar_motion = st.motion;
        col().w(120.0).h(120.0).child(avatar::view(
            avatar::Face {
                name: "Bot",
                icon: st.icon,
                color: "emerald",
                mood: st.mood,
            },
            56.0,
            &theme,
        ))
    }

    // Reduce Motion / paused motion: zero animating tracks across all moods.
    for mood in [
        avatar::Mood::Idle,
        avatar::Mood::Thinking,
        avatar::Mood::Asking,
        avatar::Mood::Happy,
        avatar::Mood::Sleepy,
    ] {
        let mut rt = App::new(AppSpec::without_init("rm", (120.0, 120.0), view))
            .init(move || St {
                icon: "avatar:201",
                mood,
                motion: false,
            })
            .headless_runtime((120.0, 120.0), Env::new(true, 1.0));
        rt.frame(0.0);
        assert!(
            !rt.animating() && rt.wake_deadline().is_none(),
            "mood {mood:?} must not animate when avatar_motion is false"
        );
    }

    // Static kinds (3d:, icon:, backdrop:) never animate even when avatar_motion is true.
    for icon in ["3d:miku", "icon:coffee", "backdrop:sunset"] {
        let mut rt = App::new(AppSpec::without_init("static", (120.0, 120.0), view))
            .init(move || St {
                icon,
                mood: avatar::Mood::Idle,
                motion: true,
            })
            .headless_runtime((120.0, 120.0), Env::new(true, 1.0));
        rt.frame(0.0);
        assert!(
            !rt.animating() && rt.wake_deadline().is_none(),
            "{icon} must stay still"
        );
    }
}

#[test]
fn layout_rects_identical_with_motion_on_and_off_and_no_state_updates() {
    #[derive(Clone, Copy, PartialEq, Eq, Debug)]
    struct St {
        motion: bool,
        counter: u32,
    }
    fn view(st: &St, _: &mut Cx<St>) -> El {
        let mut theme = Theme::new(true);
        theme.avatar_motion = st.motion;
        row()
            .w(240.0)
            .h(80.0)
            .gap(12.0)
            .child(el().key("av-wrap").child(avatar::view(
                avatar::Face {
                    name: "Ada",
                    icon: "avatar:201",
                    color: "purple",
                    mood: avatar::Mood::Asking,
                },
                56.0,
                &theme,
            )))
            .child(el().key("sibling").w(80.0).h(40.0))
    }

    let mut rt_on = App::new(AppSpec::without_init("on", (240.0, 80.0), view))
        .init(|| St {
            motion: true,
            counter: 42,
        })
        .headless_runtime((240.0, 80.0), Env::new(true, 1.0));
    rt_on.frame(0.0);

    let mut rt_off = App::new(AppSpec::without_init("off", (240.0, 80.0), view))
        .init(|| St {
            motion: false,
            counter: 42,
        })
        .headless_runtime((240.0, 80.0), Env::new(true, 1.0));
    rt_off.frame(0.0);

    let rect = |rt: &rune::Runtime<St>, k: &str| rt.presented(k).map(|(r, _)| r);
    assert_eq!(rect(&rt_on, "av-wrap"), rect(&rt_off, "av-wrap"));
    assert_eq!(rect(&rt_on, "sibling"), rect(&rt_off, "sibling"));

    // Play for 2 seconds and verify layout rects stay identical and State is untouched.
    tick(&mut rt_on, 2.0, 1.0 / 30.0);
    assert_eq!(rect(&rt_on, "av-wrap"), rect(&rt_off, "av-wrap"));
    assert_eq!(rect(&rt_on, "sibling"), rect(&rt_off, "sibling"));
    assert_eq!(rt_on.state.counter, 42);
}

#[test]
fn rings_animate_when_enabled_and_stop_under_reduced_motion() {
    #[derive(Clone, Copy)]
    struct St {
        kind: avatar::Ring,
        motion: bool,
    }
    fn view(st: &St, _: &mut Cx<St>) -> El {
        let mut theme = Theme::new(true);
        theme.avatar_motion = st.motion;
        col().w(120.0).h(120.0).child(avatar::ring(
            &theme,
            st.kind,
            "ring-test",
            16.0,
            el().size(56.0, 56.0),
        ))
    }

    for kind in [
        avatar::Ring::Compacting,
        avatar::Ring::Attention,
        avatar::Ring::Unread,
    ] {
        let mut rt_on = App::new(AppSpec::without_init("ring-on", (120.0, 120.0), view))
            .init(move || St { kind, motion: true })
            .headless_runtime((120.0, 120.0), Env::new(true, 1.0));
        rt_on.frame(0.0);
        assert!(
            rt_on.animating() || rt_on.wake_deadline().is_some(),
            "{kind:?} should animate"
        );

        let mut rt_off = App::new(AppSpec::without_init("ring-off", (120.0, 120.0), view))
            .init(move || St {
                kind,
                motion: false,
            })
            .headless_runtime((120.0, 120.0), Env::new(true, 1.0));
        rt_off.frame(0.0);
        assert!(
            !rt_off.animating() && rt_off.wake_deadline().is_none(),
            "{kind:?} must stop under reduced motion"
        );
    }
}
