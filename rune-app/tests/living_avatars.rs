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
                lively: false,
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
                lively: false,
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
                    lively: false,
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

#[test]
fn idle_avatars_avoid_layers_whole_window_damage_and_cap_fps() {
    #[derive(Clone, Copy)]
    struct St;
    fn view(_: &St, _: &mut Cx<St>) -> El {
        let theme = Theme::new(true);
        let mut rows = col().w(320.0).gap(4.0);
        for i in 0..19 {
            let icon: &'static str = Box::leak(format!("avatar:{}", 200 + i).into_boxed_str());
            let av = avatar::view(
                avatar::Face {
                    name: "Bot",
                    icon,
                    color: "purple",
                    mood: avatar::Mood::Idle,
                    lively: false,
                },
                28.0,
                &theme,
            );
            let child = match i {
                0 => avatar::ring(&theme, avatar::Ring::Compacting, "r0", 8.0, av),
                1 => avatar::ring(&theme, avatar::Ring::Attention, "r1", 8.0, av),
                2 => avatar::ring(&theme, avatar::Ring::Unread, "r2", 8.0, av),
                _ => av,
            };
            rows = rows.child(
                row()
                    .key(format!("bot-row-{i}"))
                    .w_full()
                    .h(34.0)
                    .hover_group()
                    .child(child),
            );
        }
        col()
            .w(320.0)
            .h(900.0)
            .scroll(rune::ScrollSpec::default())
            .child(rows)
    }

    rune_runtime::runtime::paint::spatial::with_spatial_nodes_enabled(true, || {
        let mut rt = App::new(AppSpec::without_init("idle19", (320.0, 900.0), view))
            .init(|| St)
            .headless_runtime((320.0, 900.0), Env::new(true, 1.0));
        rt.set_paint_keep_copies(true);
        rt.frame(0.0);

        // Simulate a 60 Hz display for 10 seconds: only draw on vsyncs where `wake_deadline` is due.
        let mut drawn_frames = 0usize;
        let secs = 10.0;
        let vsyncs = (secs * 60.0) as usize;
        for tick_idx in 1..=vsyncs {
            let t_vsync = tick_idx as f64 / 60.0;
            let Some(deadline) = rt.wake_deadline() else {
                continue;
            };
            if deadline > t_vsync + 1e-9 {
                continue;
            }
            let dt = t_vsync - rt.clock();
            rt.frame(dt);
            drawn_frames += 1;
            assert!(
                !rt.has_layer_effects_in_chunks(),
                "idle avatars must not draw layers (t={:.3})",
                rt.clock()
            );
            let hints = rt
                .damage_hints()
                .expect("idle avatars must keep spatial damage_hints valid");
            assert!(
                hints.full_reason.is_none(),
                "idle avatars must not cause whole-window damage: {:?}",
                hints.full_reason
            );
            assert!(
                !rt.animating(),
                "idle avatars must not keep animating/settle-pace active: {:?}",
                rt.animating_reasons()
            );
        }
        let fps = drawn_frames as f64 / secs;
        assert!(
            fps <= 30.0 + 1e-6,
            "requested fps at rest must be <= 30.0, got {fps:.2} ({drawn_frames} frames in {secs}s)"
        );
    });
}

#[test]
fn active_moods_animate_at_display_rate_not_15_fps() {
    #[derive(Clone, Copy)]
    struct St {
        mood: avatar::Mood,
    }
    fn view(st: &St, _: &mut Cx<St>) -> El {
        let theme = Theme::new(true);
        col().w(120.0).h(120.0).child(avatar::view(
            avatar::Face {
                name: "Bot",
                icon: "avatar:200",
                color: "purple",
                mood: st.mood,
                lively: st.mood == avatar::Mood::Happy,
            },
            56.0,
            &theme,
        ))
    }

    // At 60 Hz display rate, a display-rate mood wakes every vsync (~60 fps), not every 67 ms (15 fps).
    for mood in [
        avatar::Mood::Thinking,
        avatar::Mood::Asking,
        avatar::Mood::Happy,
        avatar::Mood::Sleepy,
    ] {
        let mut rt = App::new(AppSpec::without_init("rate", (120.0, 120.0), view))
            .init(move || St { mood })
            .headless_runtime((120.0, 120.0), Env::new(true, 1.0));
        rt.frame(0.0);
        let mut drawn_frames = 0usize;
        let secs = 0.5;
        let vsyncs = (secs * 60.0) as usize;
        for tick_idx in 1..=vsyncs {
            let t_vsync = tick_idx as f64 / 60.0;
            let due = rt.animating() || rt.wake_deadline().is_some_and(|d| d <= t_vsync + 1e-9);
            if !due {
                continue;
            }
            rt.frame(t_vsync - rt.clock());
            drawn_frames += 1;
        }
        assert!(
            rt.animating(),
            "{mood:?} should request display-rate frames (animating == true)"
        );
        assert!(
            drawn_frames >= 25,
            "{mood:?} should animate at display rate (>=25 frames in 0.5s), got {drawn_frames}"
        );
    }
}

#[test]
fn ring_animates_at_30_fps_without_layers() {
    #[derive(Clone, Copy)]
    struct St;
    fn view(_: &St, _: &mut Cx<St>) -> El {
        let theme = Theme::new(true);
        col().w(120.0).h(120.0).child(avatar::ring(
            &theme,
            avatar::Ring::Compacting,
            "ring-fps",
            16.0,
            el().size(56.0, 56.0),
        ))
    }

    let mut rt = App::new(AppSpec::without_init("ring30", (120.0, 120.0), view))
        .init(|| St)
        .headless_runtime((120.0, 120.0), Env::new(true, 1.0));
    rt.frame(0.0);
    let mut drawn_frames = 0usize;
    let secs = 1.0;
    let vsyncs = (secs * 60.0) as usize;
    for tick_idx in 1..=vsyncs {
        let t_vsync = tick_idx as f64 / 60.0;
        let Some(deadline) = rt.wake_deadline() else {
            continue;
        };
        if deadline > t_vsync + 1e-9 {
            continue;
        }
        rt.frame(t_vsync - rt.clock());
        drawn_frames += 1;
        assert!(
            !rt.has_layer_effects_in_chunks(),
            "ring must not create layer effects"
        );
    }
    assert!(
        (25..=31).contains(&drawn_frames),
        "ring should wake at ~30 fps, got {drawn_frames} frames in 1s"
    );
}

#[test]
fn snake_border_animates_without_layers_keeps_outer_size_and_stops_when_paused() {
    #[derive(Clone, Copy)]
    struct St {
        kind: avatar::Snake,
        motion: bool,
    }
    fn view(st: &St, _: &mut Cx<St>) -> El {
        let mut theme = Theme::new(true);
        theme.avatar_motion = st.motion;
        col().w(120.0).h(120.0).items_start().child(avatar::snake(
            &theme,
            st.kind,
            "snake-test",
            12.0,
            el().size(48.0, 48.0),
        ))
    }

    for kind in [avatar::Snake::Working, avatar::Snake::Waiting] {
        let mut rt_on = App::new(AppSpec::without_init("snake-on", (120.0, 120.0), view))
            .init(move || St { kind, motion: true })
            .headless_runtime((120.0, 120.0), Env::new(true, 1.0));
        rt_on.frame(0.0);
        let (r_on, _) = rt_on.presented("snake-test").expect("snake rect");
        assert_eq!([r_on[2], r_on[3]], [52.0, 52.0], "{kind:?} outer size");
        assert!(rt_on.animating(), "{kind:?} should animate at display rate");
        assert!(
            !rt_on.has_layer_effects_in_chunks(),
            "{kind:?} must not use layer effects"
        );
        tick(&mut rt_on, 0.5, 1.0 / 60.0);
        assert!(
            !rt_on.has_layer_effects_in_chunks(),
            "{kind:?} must not use layer effects while spinning"
        );

        let mut rt_off = App::new(AppSpec::without_init("snake-off", (120.0, 120.0), view))
            .init(move || St {
                kind,
                motion: false,
            })
            .headless_runtime((120.0, 120.0), Env::new(true, 1.0));
        rt_off.frame(0.0);
        let (r_off, _) = rt_off.presented("snake-test").expect("paused snake rect");
        assert_eq!(r_off, r_on, "{kind:?} size must match when paused");
        assert!(
            !rt_off.animating() && rt_off.wake_deadline().is_none(),
            "{kind:?} must stay still when avatar_motion is false"
        );
    }
}

#[test]
fn seventeen_idle_and_two_unread_bots_stay_at_30_fps() {
    #[derive(Clone, Copy)]
    struct St {
        hovered: bool,
    }
    fn view(st: &St, _: &mut Cx<St>) -> El {
        let theme = Theme::new(true);
        let mut rows = col().w(320.0).gap(4.0);
        for i in 0..19 {
            let icon: &'static str = Box::leak(format!("avatar:{}", 200 + i).into_boxed_str());
            let (mood, lively) = if i == 0 && st.hovered {
                (avatar::Mood::Happy, true)
            } else if i >= 17 {
                (avatar::Mood::Happy, false)
            } else {
                (avatar::Mood::Idle, false)
            };
            rows = rows.child(row().key(format!("bot-row-{i}")).w_full().h(34.0).child(
                avatar::view(
                    avatar::Face {
                        name: "Bot",
                        icon,
                        color: "purple",
                        mood,
                        lively,
                    },
                    28.0,
                    &theme,
                ),
            ));
        }
        col()
            .w(320.0)
            .h(900.0)
            .scroll(rune::ScrollSpec::default())
            .child(rows)
    }

    let mut rt = App::new(AppSpec::without_init(
        "idle17_unread2",
        (320.0, 900.0),
        view,
    ))
    .init(|| St { hovered: false })
    .headless_runtime((320.0, 900.0), Env::new(true, 1.0));
    rt.frame(0.0);

    let mut drawn_frames = 0usize;
    let secs = 10.0;
    let vsyncs = (secs * 60.0) as usize;
    for tick_idx in 1..=vsyncs {
        let t_vsync = tick_idx as f64 / 60.0;
        let due = rt.animating() || rt.wake_deadline().is_some_and(|d| d <= t_vsync + 1e-9);
        if !due {
            continue;
        }
        rt.frame(t_vsync - rt.clock());
        drawn_frames += 1;
        assert!(
            !rt.has_layer_effects_in_chunks(),
            "idle+unread avatars must not draw layers (t={:.3})",
            rt.clock()
        );
        assert!(
            !rt.animating(),
            "idle+unread avatars must not keep animating at display rate: {:?}",
            rt.animating_reasons()
        );
    }
    let fps = drawn_frames as f64 / secs;
    assert!(
        fps <= 30.0 + 1e-6,
        "requested fps for 17 idle + 2 unread must be <= 30.0, got {fps:.2} ({drawn_frames} frames in {secs}s)"
    );

    // Hovering one bot switches it to display rate (lively: true) without adding layers.
    rt.update(|s, _| s.hovered = true);
    rt.frame(1.0 / 60.0);
    assert!(rt.animating(), "hovered bot should animate at display rate");
    assert!(
        !rt.has_layer_effects_in_chunks(),
        "hovered bot must not draw layers"
    );
}
