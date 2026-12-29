//! Deterministic clock-driven tests for Step 1 animation building blocks.

use mahcode_app::ui::kit::{
    SummaryStage, Theme, condense_block_pose, condense_line_pose, slide_in, slide_in_fraction,
};
use rune::{App, AppSpec, Cx, El, Env, col, el};

fn approx(a: f32, b: f32, eps: f32, label: &str) {
    assert!((a - b).abs() <= eps, "{label}: expected {b}, got {a}");
}

#[test]
fn waiting_line_and_block_at_keyframes() {
    let period = 3.6;
    for (frac, exp_opacity) in [
        (0.0, 0.45),
        (0.25, 0.325),
        (0.5, 0.20),
        (0.75, 0.325),
        (1.0, 0.45),
    ] {
        let lp = condense_line_pose(SummaryStage::Waiting, 0, period * frac, false);
        approx(
            lp.opacity,
            exp_opacity,
            0.01,
            &format!("waiting line @{frac}"),
        );
        approx(lp.dy, 0.0, 1e-4, "waiting dy");
        let bp = condense_block_pose(SummaryStage::Waiting, period * frac, false);
        approx(bp.opacity, 0.3, 1e-4, "waiting block opacity");
    }
}

#[test]
fn reading_and_thinking_lines_at_keyframes() {
    for (stage, period) in [(SummaryStage::Reading, 2.8), (SummaryStage::Thinking, 4.2)] {
        // Line 0 has delay 0.
        let p0 = condense_line_pose(stage, 0, 0.0, false);
        approx(p0.opacity, 0.4, 0.01, "0%");
        let p25 = condense_line_pose(stage, 0, period * 0.25, false);
        approx(p25.opacity, 1.0, 0.01, "25%");
        let p50 = condense_line_pose(stage, 0, period * 0.50, false);
        assert!(
            p50.opacity > 0.4 && p50.opacity < 1.0,
            "50% mid decay: {}",
            p50.opacity
        );
        let p75 = condense_line_pose(stage, 0, period * 0.75, false);
        approx(p75.opacity, 0.4, 0.01, "75%");
        let p100 = condense_line_pose(stage, 0, period, false);
        approx(p100.opacity, 0.4, 0.01, "100%");
    }
}

#[test]
fn writing_line_and_block_at_keyframes_and_delay() {
    let period = 4.0;
    // Line 1 (y=12, drop = 37 - 12 = 25) before its delay (0.22s) shows 0% state.
    let pre = condense_line_pose(SummaryStage::Writing, 1, 0.1, false);
    approx(pre.opacity, 0.0, 1e-4, "pre-delay opacity");
    approx(pre.dy, -3.0, 1e-4, "pre-delay dy");

    // Line 0 (y=5, drop = 37 - 5 = 32, delay 0).
    let l0 = condense_line_pose(SummaryStage::Writing, 0, 0.0, false);
    approx(l0.opacity, 0.0, 1e-4, "writing l0 @0%");
    approx(l0.dy, -3.0, 1e-4, "writing l0 dy @0%");

    let l25 = condense_line_pose(SummaryStage::Writing, 0, period * 0.25, false);
    approx(l25.opacity, 0.85, 1e-4, "writing l0 @25%");
    approx(l25.dy, 0.0, 1e-4, "writing l0 dy @25%");

    let l50 = condense_line_pose(SummaryStage::Writing, 0, period * 0.50, false);
    assert!(l50.opacity > 0.0 && l50.opacity < 0.85, "mid fold opacity");
    assert!(l50.dy > 0.0 && l50.dy < 32.0, "mid fold dy");

    let l75 = condense_line_pose(SummaryStage::Writing, 0, period * 0.75, false);
    approx(l75.opacity, 0.0, 1e-4, "writing l0 @75%");
    approx(l75.dy, 32.0, 1e-4, "writing l0 dy @75%");
    approx(l75.scale_x, 0.6, 1e-4, "writing l0 sx @75%");
    approx(l75.scale_y, 0.5, 1e-4, "writing l0 sy @75%");

    let l100 = condense_line_pose(SummaryStage::Writing, 0, period, false);
    approx(l100.opacity, 0.0, 1e-4, "writing l0 @100%");

    // Block: 0-35% resting 0.45 scale 1, 75% opacity 1 scale (1.06, 1.12), 100% back to 0.45 scale 1.
    for frac in [0.0, 0.25] {
        let bp = condense_block_pose(SummaryStage::Writing, period * frac, false);
        approx(bp.opacity, 0.45, 1e-4, "writing block rest opacity");
        approx(bp.scale_x, 1.0, 1e-4, "writing block rest sx");
        approx(bp.scale_y, 1.0, 1e-4, "writing block rest sy");
    }
    let bp50 = condense_block_pose(SummaryStage::Writing, period * 0.50, false);
    assert!(bp50.opacity > 0.45 && bp50.opacity < 1.0);
    let bp75 = condense_block_pose(SummaryStage::Writing, period * 0.75, false);
    approx(bp75.opacity, 1.0, 1e-4, "writing block peak opacity");
    approx(bp75.scale_x, 1.06, 1e-4, "writing block peak sx");
    approx(bp75.scale_y, 1.12, 1e-4, "writing block peak sy");
    let bp100 = condense_block_pose(SummaryStage::Writing, period, false);
    approx(bp100.opacity, 0.45, 1e-4, "writing block end opacity");
}

#[test]
fn finishing_keeps_lines_still_and_runs_block_in_2_8s() {
    let lp = condense_line_pose(SummaryStage::Finishing, 2, 1.2, false);
    approx(lp.opacity, 0.12, 1e-4, "finishing line opacity");
    let bp75 = condense_block_pose(SummaryStage::Finishing, 2.8 * 0.75, false);
    approx(bp75.opacity, 1.0, 1e-4, "finishing block peak");
    approx(bp75.scale_x, 1.06, 1e-4, "finishing block sx");
    approx(bp75.scale_y, 1.12, 1e-4, "finishing block sy");
}

#[test]
fn reduced_motion_stays_still_with_writing_block_at_0_8() {
    for t in [0.0, 0.5, 1.5, 3.0] {
        let lp = condense_line_pose(SummaryStage::Writing, 0, t, true);
        approx(lp.opacity, 0.75, 1e-4, "rm writing line");
        approx(lp.dy, 0.0, 1e-4, "rm writing dy");
        let bp = condense_block_pose(SummaryStage::Writing, t, true);
        approx(bp.opacity, 0.8, 1e-4, "rm writing block");
        approx(bp.scale_x, 1.0, 1e-4, "rm writing sx");
    }
    approx(
        slide_in_fraction(0.05, true, true),
        1.0,
        1e-4,
        "rm slide open",
    );
    approx(
        slide_in_fraction(0.05, false, true),
        0.0,
        1e-4,
        "rm slide close",
    );
}

#[test]
fn slide_in_fraction_and_headless_height_start_mid_end() {
    approx(slide_in_fraction(0.0, true, false), 0.0, 1e-4, "start");
    let mid = slide_in_fraction(0.15, true, false);
    assert!(
        mid > 0.5 && mid < 1.0,
        "ease-out mid should be > 0.5, got {mid}"
    );
    approx(slide_in_fraction(0.30, true, false), 1.0, 1e-4, "end");
    approx(
        slide_in_fraction(0.30, false, false),
        0.0,
        1e-4,
        "close end",
    );

    fn view(open: &bool, _: &mut Cx<bool>) -> El {
        let theme = Theme::new(true);
        col().w(200.0).child(slide_in(
            "s",
            *open,
            el().w_full().h(80.0).fill(theme.panel),
        ))
    }
    let mut rt = App::new(AppSpec::without_init("slide", (300.0, 200.0), view))
        .init(|| false)
        .headless_runtime((300.0, 200.0), Env::new(true, 1.0));
    rt.frame(1.0 / 60.0);
    let h0 = rt.presented("s").map_or(0.0, |(r, _)| r[3]);
    assert!(h0 < 1.0, "closed start height: {h0}");

    rt.update(|open, _| *open = true);
    for _ in 0..5 {
        rt.frame(1.0 / 60.0);
    }
    let h_mid = rt.presented("s").map_or(0.0, |(r, _)| r[3]);
    assert!(h_mid > 10.0 && h_mid < 80.0, "opening mid height: {h_mid}");

    for _ in 0..40 {
        rt.frame(1.0 / 60.0);
    }
    let h_end = rt.presented("s").map_or(0.0, |(r, _)| r[3]);
    assert!((h_end - 80.0).abs() < 1.0, "opened end height: {h_end}");

    // Closing back to 0 height.
    rt.update(|open, _| *open = false);
    for _ in 0..40 {
        rt.frame(1.0 / 60.0);
    }
    let h_closed = rt.presented("s").map_or(0.0, |(r, _)| r[3]);
    assert!(h_closed < 1.0, "closed end height: {h_closed}");
}

#[test]
fn idle_window_requests_no_frames() {
    fn static_view(_: &(), _: &mut Cx<()>) -> El {
        let theme = Theme::new(true);
        col().w(200.0).h(100.0).fill(theme.canvas)
    }
    let mut rt = App::new(AppSpec::without_init("idle", (200.0, 100.0), static_view))
        .init(|| ())
        .headless_runtime((200.0, 100.0), Env::new(true, 1.0));
    rt.frame(1.0 / 60.0);
    let t0 = std::time::Instant::now();
    for _ in 0..60 {
        rt.frame(1.0 / 60.0);
    }
    let avg_ms = t0.elapsed().as_secs_f64() * 1000.0 / 60.0;
    assert!(
        avg_ms < 1.0,
        "idle frame unexpectedly heavy: {avg_ms:.3} ms"
    );
}
