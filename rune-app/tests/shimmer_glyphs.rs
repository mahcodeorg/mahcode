//! Measures glyph alignment of `kit::shimmer` and `kit::activity_line` across display scales.

use mahcode_app::ui::kit::{self, ActivityLine, Shimmer, Theme, activity_line};
use rune::render::Kind;
use rune::{App, AppSpec, Color, Env, Runtime, col};

#[derive(Clone)]
struct MeasureState {
    text: String,
    pad_x: f32,
    pad_y: f32,
    highlight: Option<Color>,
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
                highlight: Some(s.highlight.unwrap_or(theme.fg)),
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

/// Asserts that no edge (x0, y0, x1, y1) of any bright glyph differs from a dim rect by more
/// than `1.0` device px (when ink colours differ, glyph masks can grow by 1 px).
fn assert_hi_within_one_px_of_base(
    hi: &[[f32; 4]],
    base: &[[f32; 4]],
    scale: f32,
    text: &str,
    frame: usize,
) -> usize {
    let mut matched = 0usize;
    for l in hi {
        let found = base.iter().any(|d| {
            let (lx0, ly0, lx1, ly1) = (l[0], l[1], l[0] + l[2], l[1] + l[3]);
            let (dx0, dy0, dx1, dy1) = (d[0], d[1], d[0] + d[2], d[1] + d[3]);
            (lx0 - dx0).abs() <= 1.0 + 1e-3
                && (ly0 - dy0).abs() <= 1.0 + 1e-3
                && (lx1 - dx1).abs() <= 1.0 + 1e-3
                && (ly1 - dy1).abs() <= 1.0 + 1e-3
        });
        assert!(
            found,
            "scale {scale} frame {frame} text {text:?}: bright glyph {l:?} >1px from dim {base:?}"
        );
        matched += 1;
    }
    matched
}

/// Collects the dim base glyph rects and bright highlight glyph rects (`Kind::Glyph`).
fn split_base_and_hi_rects(
    rt: &Runtime<MeasureState>,
    base_c: Color,
    hi_c: Color,
) -> (Vec<[f32; 4]>, Vec<[f32; 4]>) {
    let srgb = rt.srgb_blend();
    let mut base = Vec::new();
    let mut hi = Vec::new();
    for inst in rt.instances() {
        if inst.kind() != Some(Kind::Glyph) {
            continue;
        }
        if color_matches(inst.fill, base_c, srgb) {
            base.push(inst.rect);
        } else if color_matches(inst.fill, hi_c, srgb) {
            hi.push(inst.rect);
        }
    }
    (base, hi)
}

/// Checks that every bright glyph rect has an exact-matching dim glyph rect (x, y, w, h within 1e-3).
fn assert_hi_matches_base_exact(
    hi: &[[f32; 4]],
    base: &[[f32; 4]],
    scale: f32,
    text: &str,
    frame: usize,
) -> usize {
    let mut matched = 0usize;
    for l in hi {
        let found = base.iter().any(|d| {
            (d[0] - l[0]).abs() <= 1e-3
                && (d[1] - l[1]).abs() <= 1e-3
                && (d[2] - l[2]).abs() <= 1e-3
                && (d[3] - l[3]).abs() <= 1e-3
        });
        if !found {
            panic!(
                "scale {scale} frame {frame} text {text:?}: bright glyph {l:?} has no exact dim match in {base:?}"
            );
        }
        matched += 1;
    }
    matched
}
/// Records each bright glyph's rect the first time it appears and returns the max `(dx, dy)`
/// change if any bright glyph at that position later shifts its rect.
fn check_bright_glyph_stability(seen: &mut Vec<[f32; 4]>, curr: &[[f32; 4]]) -> (f32, f32) {
    let mut worst_x = 0.0f32;
    let mut worst_y = 0.0f32;
    for &l in curr {
        if let Some(prev) = seen.iter().find(|p| {
            (p[0] - l[0]).abs() < 2.0
                && (p[1] - l[1]).abs() < 2.0
                && (p[2] - l[2]).abs() < 2.0
                && (p[3] - l[3]).abs() < 2.0
        }) {
            let dx = l[0] - prev[0];
            let dy = l[1] - prev[1];
            if dx.abs() > worst_x.abs() {
                worst_x = dx;
            }
            if dy.abs() > worst_y.abs() {
                worst_y = dy;
            }
        } else {
            seen.push(l);
        }
    }
    (worst_x, worst_y)
}

#[test]
fn same_ink_colour_spans_match_dim_rects_exactly() {
    let theme = Theme::new(true);
    let scales = [1.0f32, 1.25, 1.5, 2.0];
    let texts = [
        ("Working…", 360.0f32),
        ("Thinking", 360.0),
        (
            "Investigating layout shift across sidebar sessions and overview rows",
            360.0,
        ),
        (
            "Investigating layout shift across sidebar sessions and overview rows",
            140.0,
        ),
    ];
    let offsets = [(24.0f32, 16.0f32), (10.37f32, 10.25f32)];
    for &scale in &scales {
        for &(text, width) in &texts {
            for &(pad_x, pad_y) in &offsets {
                let state = MeasureState {
                    text: text.to_owned(),
                    pad_x,
                    pad_y,
                    highlight: Some(theme.muted),
                    elapsed_ms: None,
                    tokens: None,
                };
                let spec = AppSpec::without_init("same_ink", (width, 80.0), measure_shimmer_view);
                let mut rt = App::new(spec)
                    .init(move || state.clone())
                    .headless_runtime((width, 80.0), Env::new(true, scale));
                rt.frame(1.0 / 60.0);
                let mut total_matched = 0usize;
                for frame in 0..135 {
                    rt.frame(1.0 / 60.0);
                    // With highlight == base_color, split by first `base` run vs remaining `hi`.
                    let srgb = rt.srgb_blend();
                    let all: Vec<[f32; 4]> = rt
                        .instances()
                        .iter()
                        .filter(|i| {
                            i.kind() == Some(Kind::Glyph)
                                && color_matches(i.fill, theme.muted, srgb)
                                && i.fill[3] > 0.05
                        })
                        .map(|i| i.rect)
                        .collect();
                    assert!(!all.is_empty(), "scale {scale} text {text:?}: no glyphs");
                    let first_x = all[0][0];
                    let split_at = all[1..]
                        .iter()
                        .position(|r| r[0] <= first_x + 1e-3)
                        .map(|p| p + 1)
                        .unwrap_or(all.len());
                    let (base, hi) = all.split_at(split_at);
                    total_matched += assert_hi_matches_base_exact(hi, base, scale, text, frame);
                }
                assert!(
                    total_matched > 0,
                    "scale {scale} text {text:?}: no same-ink highlight glyphs matched"
                );
            }
        }
    }
}

#[test]
fn measure_shimmer_glyph_offsets_across_scales() {
    let theme = Theme::new(true);
    let scales = [1.0f32, 1.25, 1.5, 2.0];
    let texts = [
        ("Working…", 360.0f32),
        ("Thinking", 360.0),
        (
            "Investigating layout shift across sidebar sessions and overview rows",
            360.0,
        ),
        (
            "Investigating layout shift across sidebar sessions and overview rows",
            140.0,
        ),
    ];
    let offsets = [(24.0f32, 16.0f32), (10.37f32, 10.25f32)];

    let mut report = Vec::new();
    for &scale in &scales {
        let mut scale_worst_x = 0.0f32;
        let mut scale_worst_y = 0.0f32;
        for &(text, width) in &texts {
            for &(pad_x, pad_y) in &offsets {
                let state = MeasureState {
                    text: text.to_owned(),
                    pad_x,
                    pad_y,
                    highlight: None,
                    elapsed_ms: None,
                    tokens: None,
                };
                let spec =
                    AppSpec::without_init("shimmer_glyphs", (width, 80.0), measure_shimmer_view);
                let mut rt = App::new(spec)
                    .init(move || state.clone())
                    .headless_runtime((width, 80.0), Env::new(true, scale));
                rt.frame(1.0 / 60.0);
                // Sample every frame of a full 2.2 s loop at 60 fps.
                let mut seen_hi: Vec<[f32; 4]> = Vec::new();
                let mut total_hi = 0usize;
                for frame in 0..135 {
                    rt.frame(1.0 / 60.0);
                    let (base, hi) = split_base_and_hi_rects(&rt, theme.muted, theme.fg);
                    assert!(
                        !base.is_empty(),
                        "scale {scale} text {text:?}: no dim glyphs"
                    );
                    total_hi += assert_hi_within_one_px_of_base(&hi, &base, scale, text, frame);
                    let (dx, dy) = check_bright_glyph_stability(&mut seen_hi, &hi);
                    if dx.abs() > scale_worst_x.abs() {
                        scale_worst_x = dx;
                    }
                    if dy.abs() > scale_worst_y.abs() {
                        scale_worst_y = dy;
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
        highlight: None,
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
        let glyphs: Vec<[f32; 4]> = rt
            .instances()
            .iter()
            .filter(|i| i.kind() == Some(Kind::Glyph) && color_matches(i.fill, theme.muted, srgb))
            .map(|i| i.rect)
            .collect();
        if !glyphs.is_empty() {
            return glyphs;
        }
        // When `base` uses `text_gradient`, take its first opaque Kind::Image run.
        let mut base = Vec::new();
        let mut first_x = None;
        for inst in rt.instances() {
            if inst.kind() == Some(Kind::Image) && inst.fill[3] > 0.999 {
                if let Some(fx) = first_x {
                    if inst.rect[0] <= fx + 1e-3 {
                        break;
                    }
                } else {
                    first_x = Some(inst.rect[0]);
                }
                base.push(inst.rect);
            }
        }
        base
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

#[test]
fn shimmer_sweep_center_moves_monotonically_left_to_right() {
    use rune::render::cpu_boot::{self, Scene, Target};

    let theme = Theme::new(true);
    let cases = [
        ("Working…", 160u32),
        (
            "Investigating layout shift across sidebar sessions and overview rows",
            240u32,
        ),
    ];
    for (text, w) in cases {
        let h = 40u32;
        let state = MeasureState {
            text: text.to_owned(),
            pad_x: 8.0,
            pad_y: 8.0,
            highlight: None,
            elapsed_ms: None,
            tokens: None,
        };
        let spec =
            AppSpec::without_init("shimmer_sweep", (w as f32, h as f32), measure_shimmer_view);
        let mut rt = App::new(spec)
            .init(move || state.clone())
            .headless_runtime((w as f32, h as f32), Env::new(true, 2.0));
        rt.frame(0.0);

        let pw = w * 2;
        let ph = h * 2;
        let sample_center = |rt: &Runtime<MeasureState>| -> (f64, f64) {
            let mut px = vec![0u8; (pw * ph * 4) as usize];
            let scene = Scene::new(
                rt.instances(),
                &rt.text.atlas,
                &rt.images,
                (pw, ph),
                [0.0, 0.0, 0.0, 1.0],
            )
            .srgb_blend(rt.srgb_blend())
            .spatial_nodes(rt.spatial_nodes());
            cpu_boot::paint(&scene, &mut Target::new(&mut px, pw, ph), 1).unwrap();
            let mut num = 0.0f64;
            let mut den = 0.0f64;
            for y in 0..ph {
                for x in 0..pw {
                    let i = ((y * pw + x) * 4) as usize;
                    let lum = (0.2126 * f64::from(px[i + 2])
                        + 0.7152 * f64::from(px[i + 1])
                        + 0.0722 * f64::from(px[i]))
                        / 255.0;
                    let excess = (lum - 0.74).max(0.0);
                    if excess > 0.0 {
                        num += f64::from(x) * excess;
                        den += excess;
                    }
                }
            }
            let cx = if den > 1e-6 { num / den } else { f64::NAN };
            (cx, den)
        };

        // 12-frame summary over 2.2 s.
        let mut centers = Vec::new();
        let dt12 = 2.2 / 12.0;
        for f in 0..12 {
            if f > 0 {
                rt.frame(dt12);
            }
            let (cx, den) = sample_center(&rt);
            centers.push((f, cx, den));
        }
        eprintln!("SWEEP_CENTERS text={text:?}: {centers:?}");

        // 60 fps smoothness check across the active sweep window on the 240pt title (many glyphs,
        // so discrete glyph widths average out).
        if text != "Working…" {
            let mut rt60 = App::new(AppSpec::without_init(
                "shimmer_sweep_60",
                (w as f32, h as f32),
                measure_shimmer_view,
            ))
            .init(move || MeasureState {
                text: text.to_owned(),
                pad_x: 8.0,
                pad_y: 8.0,
                highlight: None,
                elapsed_ms: None,
                tokens: None,
            })
            .headless_runtime((w as f32, h as f32), Env::new(true, 2.0));
            rt60.frame(0.0);
            for _ in 0..13 {
                rt60.frame(1.0 / 60.0);
            }
            let mut xs = Vec::new();
            for _ in 0..10 {
                rt60.frame(1.0 / 60.0);
                let (cx, den) = sample_center(&rt60);
                if den > 30.0 {
                    xs.push(cx);
                }
            }
            let steps: Vec<f64> = xs.windows(2).map(|w| w[1] - w[0]).collect();
            let avg = steps.iter().sum::<f64>() / steps.len() as f64;
            assert!(avg > 1.0, "expected left-to-right sweep, avg={avg}");
            for (idx, &step) in steps.iter().enumerate() {
                assert!(
                    step >= avg * 0.5 && step <= avg * 2.0,
                    "60fps step {idx} out of [0.5*avg, 2.0*avg]: step={step:.3} avg={avg:.3} steps={steps:?}"
                );
            }
        }
        let _ = theme;
    }
}
