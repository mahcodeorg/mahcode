//! Measures glyph alignment of `kit::shimmer` and `kit::activity_line` across display scales.

use mahcode_app::ui::kit::{self, ActivityLine, Shimmer, Theme, activity_line};
use rune::render::Kind;
use rune::{App, AppSpec, Color, Env, Runtime, col};

#[derive(Clone)]
struct MeasureState {
    text: String,
    pad_x: f32,
    pad_y: f32,
    elapsed_ms: Option<i64>,
    tokens: Option<u64>,
}

fn measure_shimmer_view(s: &MeasureState, _: &mut rune::Cx<MeasureState>) -> rune::El {
    let theme = Theme::new(true);
    let mut font = theme.text(13.0, 400.0);
    font.line_height = 20.0;
    col()
        .w_full()
        .h_full()
        .pl(s.pad_x)
        .pt(s.pad_y)
        .child(kit::shimmer(
            &theme,
            Shimmer {
                key: "m-shimmer".into(),
                font,
                color: Some(theme.muted),
                highlight: Some(theme.fg),
                active: true,
                reduced_motion: false,
            },
            &s.text,
        ))
}

fn measure_activity_view(s: &MeasureState, _: &mut rune::Cx<MeasureState>) -> rune::El {
    let theme = Theme::new(true);
    col()
        .w_full()
        .h_full()
        .pl(s.pad_x)
        .pt(s.pad_y)
        .child(activity_line(
            &theme,
            ActivityLine {
                key: "m-act",
                label: "Working",
                detail: None,
                elapsed_ms: s.elapsed_ms,
                tokens: s.tokens,
                active: true,
                reduced_motion: false,
                expandable: false,
                expanded: false,
                aria_label: None,
                touch: false,
            },
            None::<fn(&mut MeasureState, &mut rune::Tx)>,
        ))
}

fn color_matches(fill: [f32; 4], want: Color, srgb: bool) -> bool {
    let p = if srgb {
        want.premul_srgb(1.0)
    } else {
        want.premul(1.0)
    };
    // `fill` is premultiplied; bright copy may be faded by clip_fade_x or opacity.
    if fill[3] < 0.05 {
        return false;
    }
    let r = fill[0] / fill[3];
    let g = fill[1] / fill[3];
    let b = fill[2] / fill[3];
    let wr = p[0] / p[3].max(1e-6);
    let wg = p[1] / p[3].max(1e-6);
    let wb = p[2] / p[3].max(1e-6);
    (r - wr).abs() < 0.05 && (g - wg).abs() < 0.05 && (b - wb).abs() < 0.05
}

/// Collects all unique `(x, y, w, h)` glyph rectangles for the highlight copy (`Kind::Image`
/// from `text_gradient`, or `Kind::Glyph` in `hi_c` if flat-tinted).
fn hi_glyph_rects(rt: &Runtime<MeasureState>, hi_c: Color) -> Vec<[f32; 4]> {
    let srgb = rt.srgb_blend();
    let mut rects = Vec::new();
    for inst in rt.instances() {
        let kind = inst.kind();
        if kind == Some(Kind::Image) && inst.fill[3] > 0.05 {
            rects.push(inst.rect);
        } else if kind == Some(Kind::Glyph) && color_matches(inst.fill, hi_c, srgb) {
            rects.push(inst.rect);
        }
    }
    rects
}

fn max_frame_to_frame_drift(prev: &[[f32; 4]], curr: &[[f32; 4]]) -> (f32, f32) {
    let mut worst_x = 0.0f32;
    let mut worst_y = 0.0f32;
    for l in curr {
        if let Some(d) = prev
            .iter()
            .filter(|d| (d[2] - l[2]).abs() < 3.0 && (d[3] - l[3]).abs() < 3.0)
            .min_by(|a, b| {
                let da = (l[0] - a[0]).hypot(l[1] - a[1]);
                let db = (l[0] - b[0]).hypot(l[1] - b[1]);
                da.total_cmp(&db)
            })
        {
            let dx = l[0] - d[0];
            let dy = l[1] - d[1];
            if dx.abs() > worst_x.abs() {
                worst_x = dx;
            }
            if dy.abs() > worst_y.abs() {
                worst_y = dy;
            }
        }
    }
    (worst_x, worst_y)
}

#[test]
fn measure_shimmer_glyph_offsets_across_scales() {
    let theme = Theme::new(true);
    let scales = [1.0f32, 1.25, 1.5, 2.0];
    let texts = [
        "Working…",
        "Thinking",
        "Investigating layout shift across sidebar sessions and overview rows",
    ];
    let offsets = [(10.37f32, 10.25f32), (24.0, 16.0)];

    let mut report = Vec::new();
    for &scale in &scales {
        let mut scale_worst_x = 0.0f32;
        let mut scale_worst_y = 0.0f32;
        for &text in &texts {
            for &(pad_x, pad_y) in &offsets {
                let state = MeasureState {
                    text: text.to_owned(),
                    pad_x,
                    pad_y,
                    elapsed_ms: None,
                    tokens: None,
                };
                let spec =
                    AppSpec::without_init("shimmer_glyphs", (360.0, 80.0), measure_shimmer_view);
                let mut rt = App::new(spec)
                    .init(move || state.clone())
                    .headless_runtime((360.0, 80.0), Env::new(true, scale));
                rt.frame(1.0 / 60.0);
                // Sample every frame of a full 2.2 s loop at 60 fps.
                let mut baseline_hi: Vec<[f32; 4]> = Vec::new();
                let mut total_hi = 0usize;
                for _ in 0..135 {
                    rt.frame(1.0 / 60.0);
                    let hi = hi_glyph_rects(&rt, theme.fg);
                    total_hi += hi.len();
                    if !hi.is_empty() {
                        if baseline_hi.is_empty() {
                            baseline_hi = hi;
                        } else {
                            let (dx, dy) = max_frame_to_frame_drift(&baseline_hi, &hi);
                            if dx.abs() > scale_worst_x.abs() {
                                scale_worst_x = dx;
                            }
                            if dy.abs() > scale_worst_y.abs() {
                                scale_worst_y = dy;
                            }
                        }
                    }
                }
                assert!(
                    total_hi > 0,
                    "scale {scale} text {text:?}: no hi glyphs across loop"
                );
            }
        }
        report.push((scale, scale_worst_x, scale_worst_y));
        eprintln!(
            "SHIMMER_MEASURE scale={scale:.2} worst_dx={scale_worst_x:.4}px worst_dy={scale_worst_y:.4}px"
        );
    }

    // Assert zero offset (within float error) — expected to fail before fix if bright copy shifts.
    for (scale, dx, dy) in report {
        assert!(
            dx.abs() <= 1e-3 && dy.abs() <= 1e-3,
            "scale {scale}: bright glyph shifted by ({dx:.4}, {dy:.4}) px"
        );
    }
}

#[test]
fn activity_line_words_stay_still_when_elapsed_and_tokens_tick() {
    let theme = Theme::new(true);
    let state = MeasureState {
        text: "Working…".into(),
        pad_x: 16.37,
        pad_y: 12.25,
        elapsed_ms: Some(0),
        tokens: Some(0),
    };
    let spec = AppSpec::without_init("activity_tick", (420.0, 80.0), measure_activity_view);
    let mut rt = App::new(spec)
        .init(move || state.clone())
        .headless_runtime((420.0, 80.0), Env::new(true, 1.0));
    rt.frame(1.0 / 60.0);

    let base_positions = |rt: &Runtime<MeasureState>| -> Vec<[f32; 4]> {
        let srgb = rt.srgb_blend();
        rt.instances()
            .iter()
            .filter(|i| i.kind() == Some(Kind::Glyph) && color_matches(i.fill, theme.muted, srgb))
            .map(|i| i.rect)
            .collect()
    };

    let initial = base_positions(&rt);
    assert!(!initial.is_empty(), "expected base glyphs for Working…");

    // Tick 5 seconds at 60 fps, updating elapsed_ms and tokens as a running session would.
    for frame in 1..=300 {
        let ms = (frame as i64 * 1000) / 60;
        let tok = (frame as u64) * 43;
        rt.update(|s, _| {
            s.elapsed_ms = Some(ms);
            s.tokens = Some(tok);
        });
        rt.frame(1.0 / 60.0);
        let current = base_positions(&rt);
        assert_eq!(
            current.len(),
            initial.len(),
            "frame {frame}: base glyph count changed"
        );
        for (idx, (a, b)) in initial.iter().zip(current.iter()).enumerate() {
            assert!(
                (a[0] - b[0]).abs() <= 1e-3 && (a[1] - b[1]).abs() <= 1e-3,
                "frame {frame} glyph {idx} moved when elapsed/tokens ticked: {a:?} -> {b:?}"
            );
        }
    }
}
