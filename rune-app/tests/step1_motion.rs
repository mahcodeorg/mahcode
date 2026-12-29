//! Live-element headless Runtime tests for Step 1 motion primitives.
//!
//! No pose-function duplicates: every assertion drives the real element in Rune's headless
//! `Runtime` and reads what is actually presented (`rt.presented`) and `rt.animating()`.

use mahcode_app::ui::kit::{
    CONDENSE_FINISH_SECS, CONDENSE_READ_SECS, CONDENSE_THINK_SECS, CONDENSE_WAIT_SECS,
    CONDENSE_WRITE_SECS, Condense, CondenseStage, PULSE_DOT_SECS, RingVariant, Shimmer,
    SnakeBorder, SnakeRing, Sweep, Theme, calm_ring_stops, condense, pulse_dot, shimmer, slide_in,
    snake_border, snake_ring, spinner_ring, stage_in, sweep,
};
use rune::{App, AppSpec, Cx, El, Env, col, el};

fn tick<S: 'static>(rt: &mut rune::Runtime<S>, secs: f64) {
    let dt = 1.0 / 60.0;
    let steps = (secs / dt).round().max(1.0) as usize;
    for _ in 0..steps {
        rt.frame(dt);
    }
}

#[test]
fn condense_live_waiting_reading_thinking_and_finishing() {
    #[derive(Clone, Copy)]
    struct St {
        stage: CondenseStage,
        size: f32,
        rm: bool,
    }
    fn view(st: &St, _: &mut Cx<St>) -> El {
        let theme = Theme::new(true);
        col().w(120.0).h(120.0).child(condense(
            &theme,
            Condense {
                key: "c".to_owned(),
                stage: st.stage,
                size: st.size,
                reduced_motion: st.rm,
            },
        ))
    }

    let run_stage = |stage: CondenseStage| {
        let mut rt = App::new(AppSpec::without_init("stage", (120.0, 120.0), view))
            .init(move || St {
                stage,
                size: 48.0,
                rm: false,
            })
            .headless_runtime((120.0, 120.0), Env::new(true, 1.0));
        rt.frame(0.0);
        rt
    };

    // Waiting: line 0 fades from ~0.45 down to ~0.20 at 50% of 3.6 s.
    let mut rt = run_stage(CondenseStage::Waiting);
    let (_, o0) = rt.presented("c-l0").expect("waiting line 0");
    tick(&mut rt, CONDENSE_WAIT_SECS * 0.5);
    let (_, o50) = rt.presented("c-l0").expect("waiting line 0 @50%");
    assert!(o0 > 0.38 && o50 < 0.28, "waiting o0={o0} o50={o50}");

    // Reading: line 0 peaks near 1.0 at 25% of 2.8 s.
    let mut rt = run_stage(CondenseStage::Reading);
    let (_, r0) = rt.presented("c-l0").expect("reading line 0");
    tick(&mut rt, CONDENSE_READ_SECS * 0.25);
    let (_, r25) = rt.presented("c-l0").expect("reading line 0 @25%");
    assert!(r25 > r0, "reading should brighten: r0={r0} r25={r25}");
    assert!(r25 > 0.85, "reading peak near 1.0, got {r25}");

    // Thinking: still animates with 4.2 s period.
    let mut rt = run_stage(CondenseStage::Thinking);
    let (_, t0) = rt.presented("c-l0").expect("thinking line 0");
    tick(&mut rt, CONDENSE_THINK_SECS * 0.25);
    let (_, t25) = rt.presented("c-l0").expect("thinking line 0 @25%");
    assert!(t25 > t0, "thinking should brighten: t0={t0} t25={t25}");

    // Finishing: lines stay still at 0.12 while block pulses in 2.8 s.
    let mut rt = run_stage(CondenseStage::Finishing);
    let (_, fl0) = rt.presented("c-l0").expect("finishing line 0");
    assert!((fl0 - 0.12).abs() < 0.02, "finishing line 0={fl0}");
    let (_, fb0) = rt.presented("c-block").expect("finishing block");
    tick(&mut rt, CONDENSE_FINISH_SECS * 0.75);
    let (_, fb75) = rt.presented("c-block").expect("finishing block @75%");
    assert!(
        fb75 > fb0,
        "finishing block should brighten: fb0={fb0} fb75={fb75}"
    );
}

#[test]
fn condense_live_writing_scales_drop_at_36_and_96() {
    fn view(size: &f32, _: &mut Cx<f32>) -> El {
        let theme = Theme::new(true);
        col().w(120.0).h(120.0).child(condense(
            &theme,
            Condense {
                key: "w".to_owned(),
                stage: CondenseStage::Writing,
                size: *size,
                reduced_motion: false,
            },
        ))
    }

    let mut rt36 = App::new(AppSpec::without_init("w36", (120.0, 120.0), view))
        .init(|| 36.0_f32)
        .headless_runtime((120.0, 120.0), Env::new(true, 1.0));
    let mut rt96 = App::new(AppSpec::without_init("w96", (120.0, 120.0), view))
        .init(|| 96.0_f32)
        .headless_runtime((120.0, 120.0), Env::new(true, 1.0));

    rt36.frame(0.0);
    rt96.frame(0.0);
    tick(&mut rt36, CONDENSE_WRITE_SECS * 0.25);
    tick(&mut rt96, CONDENSE_WRITE_SECS * 0.25);
    let (r36_start, o36_25) = rt36.presented("w-l0").expect("36 l0 @25%");
    let (r96_start, o96_25) = rt96.presented("w-l0").expect("96 l0 @25%");
    assert!(o36_25 > 0.75 && o96_25 > 0.75, "visible at 25%");

    tick(&mut rt36, CONDENSE_WRITE_SECS * 0.30);
    tick(&mut rt96, CONDENSE_WRITE_SECS * 0.30);
    let (r36_mid, _) = rt36.presented("w-l0").expect("36 l0 @55%");
    let (r96_mid, _) = rt96.presented("w-l0").expect("96 l0 @55%");
    let drop36 = r36_mid[1] - r36_start[1];
    let drop96 = r96_mid[1] - r96_start[1];
    assert!(drop36 > 2.0, "line at 36 should drop, got {drop36}");
    assert!(
        drop96 > drop36 * 2.2,
        "96 should drop ~2.67× further than 36: {drop96} vs {drop36}"
    );
}

#[test]
fn slide_in_keeps_content_while_closing_and_collapses() {
    fn view(open: &bool, _: &mut Cx<bool>) -> El {
        let theme = Theme::new(true);
        col().w(200.0).child(slide_in(
            "s",
            *open,
            false,
            el().key("s-content").w_full().h(80.0).fill(theme.panel),
        ))
    }
    let mut rt = App::new(AppSpec::without_init("slide", (300.0, 200.0), view))
        .init(|| false)
        .headless_runtime((300.0, 200.0), Env::new(true, 1.0));
    rt.frame(0.0);
    let h0 = rt.presented("s").map_or(0.0, |(r, _)| r[3]);
    assert!(h0 < 1.0, "closed start height: {h0}");

    rt.update(|open, _| *open = true);
    tick(&mut rt, 0.12);
    let h_mid = rt.presented("s").map_or(0.0, |(r, _)| r[3]);
    assert!(h_mid > 10.0 && h_mid < 80.0, "opening mid height: {h_mid}");

    tick(&mut rt, 0.5);
    let h_end = rt.presented("s").map_or(0.0, |(r, _)| r[3]);
    assert!((h_end - 80.0).abs() < 1.0, "opened end height: {h_end}");

    // Closing keeps content mounted while animating out.
    rt.update(|open, _| *open = false);
    tick(&mut rt, 0.08);
    let (mid_close_rect, _) = rt.presented("s").expect("slide_in while closing");
    assert!(
        mid_close_rect[3] > 10.0 && mid_close_rect[3] < 79.0 && rt.animating(),
        "keeps content animating while closing: {mid_close_rect:?}"
    );
    assert!(
        rt.presented("s-content").is_some(),
        "child stays mounted while closing"
    );

    tick(&mut rt, 0.5);
    let (closed_rect, _) = rt.presented("s").expect("slide_in closed");
    assert!(closed_rect[3] < 1.0, "collapsed height: {}", closed_rect[3]);
    assert!(!rt.animating(), "stops animating once closed");
}

#[test]
fn shimmer_counter_slide_keeps_texts_aligned() {
    fn view(_: &(), _: &mut Cx<()>) -> El {
        let theme = Theme::new(true);
        col().w(300.0).h(60.0).padding(12.0).child(shimmer(
            &theme,
            Shimmer {
                key: "sh".to_owned(),
                font: theme.text(14.0, 550.0),
                color: None,
                highlight: None,
                active: true,
                reduced_motion: false,
            },
            "Aligned letters",
        ))
    }
    let mut rt = App::new(AppSpec::without_init("shim", (300.0, 60.0), view))
        .init(|| ())
        .headless_runtime((300.0, 60.0), Env::new(true, 1.0));
    rt.frame(0.0);
    for _ in 0..8 {
        let (base_r, _) = rt.presented("sh-base").expect("shimmer base");
        let (hi_r, _) = rt.presented("sh-hi").expect("shimmer highlight");
        let (win_r, _) = rt.presented("sh-win").expect("shimmer window");
        assert!(
            (base_r[0] - hi_r[0]).abs() < 1.0 && (base_r[1] - hi_r[1]).abs() < 1.0,
            "shimmer letters drifted: base={base_r:?} hi={hi_r:?}"
        );
        assert!(
            (win_r[2] - base_r[2] * 0.5).abs() < 1.0,
            "shimmer window should be half text width: win={} base={}",
            win_r[2],
            base_r[2]
        );
        tick(&mut rt, 0.275);
    }
}

#[test]
fn shimmer_truncated_and_short_match_base_edge_and_width() {
    struct ShimmerText(String);
    fn view(words: &ShimmerText, _: &mut Cx<ShimmerText>) -> El {
        let theme = Theme::new(true);
        col().w(400.0).h(60.0).child(shimmer(
            &theme,
            Shimmer {
                key: "sh".to_owned(),
                font: theme.text(14.0, 550.0),
                color: None,
                highlight: None,
                active: true,
                reduced_motion: false,
            },
            &words.0,
        ))
    }

    let long_text = "Reading very long path segments across the workspace directory ".repeat(5);
    assert!(long_text.len() >= 300);

    for (label, words) in [("long", long_text), ("short", "Aligned letters".to_owned())] {
        let mut rt = App::new(AppSpec::without_init("shim_w", (400.0, 60.0), view))
            .init(move || ShimmerText(words.clone()))
            .headless_runtime((400.0, 60.0), Env::new(true, 1.0));
        rt.frame(0.0);
        for step in 0..5 {
            let (base_r, _) = rt.presented("sh-base").expect("shimmer base");
            let (hi_r, _) = rt.presented("sh-hi").expect("shimmer highlight");
            assert!(
                (hi_r[0] - base_r[0]).abs() <= 0.5,
                "{label} step {step}: left edge drifted: base={base_r:?} hi={hi_r:?}"
            );
            assert!(
                (hi_r[2] - base_r[2]).abs() <= 0.5,
                "{label} step {step}: width differed: base={base_r:?} hi={hi_r:?}"
            );
            tick(&mut rt, 0.44);
        }
    }
}

#[test]
fn stage_in_drops_old_text_immediately_on_key_change() {
    fn view(step: &usize, _: &mut Cx<usize>) -> El {
        let theme = Theme::new(true);
        col().w(240.0).h(60.0).child(stage_in(
            &theme,
            format!("stg-{step}"),
            &format!("Stage {step}"),
            14.0,
            theme.fg,
            false,
        ))
    }
    let mut rt = App::new(AppSpec::without_init("stage_in", (240.0, 60.0), view))
        .init(|| 0usize)
        .headless_runtime((240.0, 60.0), Env::new(true, 1.0));
    rt.frame(0.0);
    tick(&mut rt, 0.5);
    assert!(rt.presented("stg-0").is_some(), "initial stage visible");

    rt.update(|step, _| *step = 1);
    tick(&mut rt, 0.05);
    assert!(
        rt.presented("stg-0").is_none(),
        "old stage must be gone immediately when key changes"
    );
    let (_, o1) = rt.presented("stg-1").expect("new stage present");
    assert!(o1 < 0.9, "new stage should still be fading in, got {o1}");
}

#[test]
fn calm_ring_has_no_jump_at_seam() {
    let theme = Theme::new(true);
    let stops = calm_ring_stops(theme.accent);
    assert_eq!(stops.len(), 6);
    assert_eq!(stops[0].0, 0.0);
    assert_eq!(stops[5].0, 1.0);
    assert_eq!(stops[0].1, stops[5].1, "360° and 0° must match exactly");
}

#[test]
fn effects_stop_animating_when_removed_and_under_reduced_motion() {
    #[derive(Clone, Copy)]
    struct Flags {
        show: bool,
        rm: bool,
    }
    fn view(f: &Flags, _: &mut Cx<Flags>) -> El {
        let theme = Theme::new(true);
        if !f.show {
            return col().w(300.0).h(200.0).fill(theme.canvas);
        }
        col()
            .w(300.0)
            .h(300.0)
            .gap(8.0)
            .child(condense(
                &theme,
                Condense {
                    key: "fc".to_owned(),
                    stage: CondenseStage::Writing,
                    size: 48.0,
                    reduced_motion: f.rm,
                },
            ))
            .child(snake_border(
                &theme,
                SnakeBorder {
                    key: "fb".to_owned(),
                    reduced_motion: f.rm,
                    ..Default::default()
                },
                el().h(20.0),
            ))
            .child(snake_ring(
                &theme,
                SnakeRing {
                    key: "fr".to_owned(),
                    variant: RingVariant::Calm,
                    reduced_motion: f.rm,
                    ..Default::default()
                },
                el().size(24.0, 24.0),
            ))
            .child(shimmer(
                &theme,
                Shimmer {
                    key: "fs".to_owned(),
                    font: theme.text(13.0, 500.0),
                    color: None,
                    highlight: None,
                    active: true,
                    reduced_motion: f.rm,
                },
                "Shimmer",
            ))
            .child(sweep(
                &theme,
                Sweep::row(true, f.rm),
                None,
                el().w_full().h(20.0),
            ))
            .child(spinner_ring(&theme, 14.0, theme.accent, f.rm))
            .child(stage_in(&theme, "fg", "Label", 12.0, theme.fg, f.rm))
    }

    // Active motion requests frames; removing all effects stops requesting frames.
    let mut rt = App::new(AppSpec::without_init("anim", (300.0, 300.0), view))
        .init(|| Flags {
            show: true,
            rm: false,
        })
        .headless_runtime((300.0, 300.0), Env::new(true, 1.0));
    rt.frame(1.0 / 60.0);
    assert!(rt.animating(), "active effects should animate");

    rt.update(|f, _| f.show = false);
    tick(&mut rt, 0.5);
    assert!(
        !rt.animating(),
        "removed effects must stop requesting frames: {:?}",
        rt.animating_reasons()
    );

    // Reduced motion: nothing animates at all and writing block stays at 0.8.
    let mut rt_rm = App::new(AppSpec::without_init("rm", (300.0, 300.0), view))
        .init(|| Flags {
            show: true,
            rm: true,
        })
        .headless_runtime((300.0, 300.0), Env::new(true, 1.0));
    tick(&mut rt_rm, 0.1);
    assert!(
        !rt_rm.animating(),
        "reduced motion must not request frames: {:?}",
        rt_rm.animating_reasons()
    );
    let (_, bo) = rt_rm.presented("fc-block").expect("rm writing block");
    assert!((bo - 0.8).abs() < 0.02, "rm writing block opacity: {bo}");
}

#[test]
fn pulse_dot_stays_bright_and_glows_and_stops_when_reduced_or_quiet() {
    #[derive(Clone, Copy)]
    struct Opts {
        active: bool,
        rm: bool,
    }
    fn view(o: &Opts, _: &mut Cx<Opts>) -> El {
        let theme = Theme::new(true);
        col()
            .w(40.0)
            .h(40.0)
            .child(pulse_dot("pd", 8.0, theme.accent, o.active, o.rm))
    }

    let mut rt = App::new(AppSpec::without_init("pd_active", (40.0, 40.0), view))
        .init(|| Opts {
            active: true,
            rm: false,
        })
        .headless_runtime((40.0, 40.0), Env::new(true, 1.0));
    rt.frame(0.0);
    let (r0, o0) = rt.presented("pd").expect("active dot at 0");
    assert!(
        (o0 - 1.0).abs() < 0.01,
        "dot itself stays fully bright at 0, got {o0}"
    );
    assert_eq!([r0[2], r0[3]], [8.0, 8.0], "dot size stays 8x8");
    assert!(rt.animating(), "active dot animates its halo");
    assert!(
        !rt.has_layer_effects_in_chunks(),
        "active dot must not use layer effects"
    );

    tick(&mut rt, PULSE_DOT_SECS * 0.5);
    let (r50, o50) = rt.presented("pd").expect("active dot at 50%");
    assert!(
        (o50 - 1.0).abs() < 0.01,
        "dot itself stays fully bright at 50%, got {o50}"
    );
    assert_eq!(r50, r0, "dot rect must not shift while pulsing");
    assert!(
        !rt.has_layer_effects_in_chunks(),
        "active dot must not use layer effects at peak"
    );

    let mut rt_rm = App::new(AppSpec::without_init("pd_rm", (40.0, 40.0), view))
        .init(|| Opts {
            active: true,
            rm: true,
        })
        .headless_runtime((40.0, 40.0), Env::new(true, 1.0));
    rt_rm.frame(0.0);
    let (_, orm) = rt_rm.presented("pd").expect("rm dot");
    assert!((orm - 1.0).abs() < 0.01, "rm dot full opacity: {orm}");
    assert!(!rt_rm.animating(), "rm dot must not animate");

    let mut rt_quiet = App::new(AppSpec::without_init("pd_quiet", (40.0, 40.0), view))
        .init(|| Opts {
            active: false,
            rm: false,
        })
        .headless_runtime((40.0, 40.0), Env::new(true, 1.0));
    rt_quiet.frame(0.0);
    assert!(!rt_quiet.animating(), "quiet dot must not animate");
}
