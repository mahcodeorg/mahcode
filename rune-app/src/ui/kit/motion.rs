//! Animated kit primitives matching the web app's compaction and Bot Context motion.
//!
//! Every periodic loop is renderer-owned (`LoopSpec`), so it stops cleanly when the element leaves
//! the tree and holds a calm static pose under system Reduce Motion.

use rune::{Beat, Color, Curve, Easing, El, LoopSpec, Sequence, Transition, col, el, row, text};

use super::theme::{radius, size, space};
use super::{Theme, focusable};

/// A utility model call queued behind the daemon's limit on parallel calls.
pub const WAITING_FOR_SLOT: &str = "Waiting for a free slot";

/// Format a millisecond duration matching `frontend/src/lib/format.ts` (`0s`, `1m 05s`, `1h 02m`).
pub fn format_duration(ms: i64) -> String {
    let total = ms.max(0) / 1000;
    if total < 60 {
        return format!("{total}s");
    }
    let m = total / 60;
    let s = total % 60;
    if m < 60 {
        return format!("{m}m {s:02}s");
    }
    let h = m / 60;
    format!("{h}h {:02}m", m % 60)
}

/// Format a retry note matching `frontend/src/lib/format.ts`.
pub fn retry_text(attempt: u32, max_retries: u32, retry_in_seconds: u64) -> String {
    format!("Retrying {attempt} of {max_retries} in {retry_in_seconds}s")
}

/// Stage of the condensing-lines summary animation (mirrors `SummaryStage` in the web app).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SummaryStage {
    Waiting,
    Reading,
    Thinking,
    Writing,
    Finishing,
}

impl SummaryStage {
    pub fn as_str(self) -> &'static str {
        match self {
            SummaryStage::Waiting => "waiting",
            SummaryStage::Reading => "reading",
            SummaryStage::Thinking => "thinking",
            SummaryStage::Writing => "writing",
            SummaryStage::Finishing => "finishing",
        }
    }
}

/// Message lines above the block they condense into (48x48 viewBox scaled to `box_size`).
const LINES: [(f32, f32); 4] = [(5.0, 32.0), (12.0, 24.0), (19.0, 29.0), (26.0, 20.0)];
const BLOCK_Y: f32 = 35.0;

const REST_FRAMES: &[Beat] = &[
    Beat::new(0.0).opacity(0.45),
    Beat::new(1.8).opacity(0.20).easing(Easing::EASE_IN_OUT),
    Beat::new(3.6).opacity(0.45).easing(Easing::EASE_IN_OUT),
];

const READ_FRAMES: &[Beat] = &[
    Beat::new(0.0).opacity(0.40),
    Beat::new(0.7).opacity(1.00).easing(Easing::EASE_IN_OUT),
    Beat::new(1.68).opacity(0.40).easing(Easing::EASE_IN_OUT),
    Beat::new(2.8).opacity(0.40).easing(Easing::LINEAR),
];

const THINK_FRAMES: &[Beat] = &[
    Beat::new(0.0).opacity(0.40),
    Beat::new(1.05).opacity(1.00).easing(Easing::EASE_IN_OUT),
    Beat::new(2.52).opacity(0.40).easing(Easing::EASE_IN_OUT),
    Beat::new(4.2).opacity(0.40).easing(Easing::LINEAR),
];

// One repeating fold sequence per line so each line drops the exact distance to the block.
const FOLD_0: &[Beat] = &[
    Beat::new(0.0).opacity(0.0).translate(0.0, -3.0),
    Beat::new(0.6)
        .opacity(0.85)
        .translate(0.0, 0.0)
        .easing(Easing::EASE_IN_OUT),
    Beat::new(1.6)
        .opacity(0.85)
        .translate(0.0, 0.0)
        .easing(Easing::LINEAR),
    Beat::new(2.8)
        .opacity(0.0)
        .translate(0.0, 32.0)
        .scale(0.58)
        .easing(Easing::EASE_IN_OUT),
    Beat::new(4.0)
        .opacity(0.0)
        .translate(0.0, 32.0)
        .scale(0.58)
        .easing(Easing::LINEAR),
];
const FOLD_1: &[Beat] = &[
    Beat::new(0.0).opacity(0.0).translate(0.0, -3.0),
    Beat::new(0.6)
        .opacity(0.85)
        .translate(0.0, 0.0)
        .easing(Easing::EASE_IN_OUT),
    Beat::new(1.6)
        .opacity(0.85)
        .translate(0.0, 0.0)
        .easing(Easing::LINEAR),
    Beat::new(2.8)
        .opacity(0.0)
        .translate(0.0, 25.0)
        .scale(0.58)
        .easing(Easing::EASE_IN_OUT),
    Beat::new(4.0)
        .opacity(0.0)
        .translate(0.0, 25.0)
        .scale(0.58)
        .easing(Easing::LINEAR),
];
const FOLD_2: &[Beat] = &[
    Beat::new(0.0).opacity(0.0).translate(0.0, -3.0),
    Beat::new(0.6)
        .opacity(0.85)
        .translate(0.0, 0.0)
        .easing(Easing::EASE_IN_OUT),
    Beat::new(1.6)
        .opacity(0.85)
        .translate(0.0, 0.0)
        .easing(Easing::LINEAR),
    Beat::new(2.8)
        .opacity(0.0)
        .translate(0.0, 18.0)
        .scale(0.58)
        .easing(Easing::EASE_IN_OUT),
    Beat::new(4.0)
        .opacity(0.0)
        .translate(0.0, 18.0)
        .scale(0.58)
        .easing(Easing::LINEAR),
];
const FOLD_3: &[Beat] = &[
    Beat::new(0.0).opacity(0.0).translate(0.0, -3.0),
    Beat::new(0.6)
        .opacity(0.85)
        .translate(0.0, 0.0)
        .easing(Easing::EASE_IN_OUT),
    Beat::new(1.6)
        .opacity(0.85)
        .translate(0.0, 0.0)
        .easing(Easing::LINEAR),
    Beat::new(2.8)
        .opacity(0.0)
        .translate(0.0, 11.0)
        .scale(0.58)
        .easing(Easing::EASE_IN_OUT),
    Beat::new(4.0)
        .opacity(0.0)
        .translate(0.0, 11.0)
        .scale(0.58)
        .easing(Easing::LINEAR),
];

const FOLD_0_SCALED: &[Beat] = &[
    Beat::new(0.0).opacity(0.0).translate(0.0, -2.25),
    Beat::new(0.6)
        .opacity(0.85)
        .translate(0.0, 0.0)
        .easing(Easing::EASE_IN_OUT),
    Beat::new(1.6)
        .opacity(0.85)
        .translate(0.0, 0.0)
        .easing(Easing::LINEAR),
    Beat::new(2.8)
        .opacity(0.0)
        .translate(0.0, 24.0)
        .scale(0.58)
        .easing(Easing::EASE_IN_OUT),
    Beat::new(4.0)
        .opacity(0.0)
        .translate(0.0, 24.0)
        .scale(0.58)
        .easing(Easing::LINEAR),
];
const FOLD_1_SCALED: &[Beat] = &[
    Beat::new(0.0).opacity(0.0).translate(0.0, -2.25),
    Beat::new(0.6)
        .opacity(0.85)
        .translate(0.0, 0.0)
        .easing(Easing::EASE_IN_OUT),
    Beat::new(1.6)
        .opacity(0.85)
        .translate(0.0, 0.0)
        .easing(Easing::LINEAR),
    Beat::new(2.8)
        .opacity(0.0)
        .translate(0.0, 18.75)
        .scale(0.58)
        .easing(Easing::EASE_IN_OUT),
    Beat::new(4.0)
        .opacity(0.0)
        .translate(0.0, 18.75)
        .scale(0.58)
        .easing(Easing::LINEAR),
];
const FOLD_2_SCALED: &[Beat] = &[
    Beat::new(0.0).opacity(0.0).translate(0.0, -2.25),
    Beat::new(0.6)
        .opacity(0.85)
        .translate(0.0, 0.0)
        .easing(Easing::EASE_IN_OUT),
    Beat::new(1.6)
        .opacity(0.85)
        .translate(0.0, 0.0)
        .easing(Easing::LINEAR),
    Beat::new(2.8)
        .opacity(0.0)
        .translate(0.0, 13.5)
        .scale(0.58)
        .easing(Easing::EASE_IN_OUT),
    Beat::new(4.0)
        .opacity(0.0)
        .translate(0.0, 13.5)
        .scale(0.58)
        .easing(Easing::LINEAR),
];
const FOLD_3_SCALED: &[Beat] = &[
    Beat::new(0.0).opacity(0.0).translate(0.0, -2.25),
    Beat::new(0.6)
        .opacity(0.85)
        .translate(0.0, 0.0)
        .easing(Easing::EASE_IN_OUT),
    Beat::new(1.6)
        .opacity(0.85)
        .translate(0.0, 0.0)
        .easing(Easing::LINEAR),
    Beat::new(2.8)
        .opacity(0.0)
        .translate(0.0, 8.25)
        .scale(0.58)
        .easing(Easing::EASE_IN_OUT),
    Beat::new(4.0)
        .opacity(0.0)
        .translate(0.0, 8.25)
        .scale(0.58)
        .easing(Easing::LINEAR),
];

const GATHER_WRITING: &[Beat] = &[
    Beat::new(0.0).opacity(0.45).scale(1.0),
    Beat::new(1.4)
        .opacity(0.45)
        .scale(1.0)
        .easing(Easing::LINEAR),
    Beat::new(3.0)
        .opacity(1.0)
        .scale(1.08)
        .easing(Easing::EASE_IN_OUT),
    Beat::new(4.0)
        .opacity(0.45)
        .scale(1.0)
        .easing(Easing::EASE_IN_OUT),
];

const GATHER_FINISHING: &[Beat] = &[
    Beat::new(0.0).opacity(0.65).scale(1.0),
    Beat::new(0.98)
        .opacity(0.65)
        .scale(1.0)
        .easing(Easing::LINEAR),
    Beat::new(2.1)
        .opacity(1.0)
        .scale(1.08)
        .easing(Easing::EASE_IN_OUT),
    Beat::new(2.8)
        .opacity(0.65)
        .scale(1.0)
        .easing(Easing::EASE_IN_OUT),
];

const STAGE_IN_FRAMES: &[Beat] = &[
    Beat::new(0.0).opacity(0.0).translate(0.0, 4.0),
    Beat::new(0.3)
        .opacity(1.0)
        .translate(0.0, 0.0)
        .easing(Easing::EASE_OUT),
];

/// Exact sampled pose of one condensing line or block at a given time.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CondensePose {
    pub opacity: f32,
    pub dy: f32,
    pub scale_x: f32,
    pub scale_y: f32,
}

impl CondensePose {
    const fn still(opacity: f32) -> Self {
        Self {
            opacity,
            dy: 0.0,
            scale_x: 1.0,
            scale_y: 1.0,
        }
    }
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

fn ease_in_out(t: f32) -> f32 {
    Easing::EASE_IN_OUT.eval(t.clamp(0.0, 1.0))
}

fn block_gather(p: f32) -> CondensePose {
    if p <= 0.35 {
        CondensePose::still(0.45)
    } else if p <= 0.75 {
        let t = ease_in_out((p - 0.35) / 0.40);
        CondensePose {
            opacity: lerp(0.45, 1.0, t),
            dy: 0.0,
            scale_x: lerp(1.0, 1.06, t),
            scale_y: lerp(1.0, 1.12, t),
        }
    } else {
        let t = ease_in_out((p - 0.75) / 0.25);
        CondensePose {
            opacity: lerp(1.0, 0.45, t),
            dy: 0.0,
            scale_x: lerp(1.06, 1.0, t),
            scale_y: lerp(1.12, 1.0, t),
        }
    }
}

/// Exact pose for line `index` (0..4) at elapsed seconds `t_secs`.
pub fn condense_line_pose(
    stage: SummaryStage,
    index: usize,
    t_secs: f64,
    reduced_motion: bool,
) -> CondensePose {
    let i = index.min(3);
    if reduced_motion {
        return CondensePose::still(match stage {
            SummaryStage::Waiting => 0.45,
            SummaryStage::Finishing => 0.12,
            _ => 0.75,
        });
    }
    match stage {
        SummaryStage::Waiting => {
            let p = ((t_secs.max(0.0) % 3.6) / 3.6) as f32;
            let opacity = if p <= 0.5 {
                lerp(0.45, 0.20, ease_in_out(p / 0.5))
            } else {
                lerp(0.20, 0.45, ease_in_out((p - 0.5) / 0.5))
            };
            CondensePose::still(opacity)
        }
        SummaryStage::Reading | SummaryStage::Thinking => {
            let period = if stage == SummaryStage::Reading {
                2.8
            } else {
                4.2
            };
            let delay = i as f64 * 0.3;
            let t = t_secs - delay;
            if t < 0.0 {
                return CondensePose::still(0.75);
            }
            let p = ((t % period) / period) as f32;
            let opacity = if p <= 0.25 {
                lerp(0.40, 1.0, ease_in_out(p / 0.25))
            } else if p <= 0.60 {
                lerp(1.0, 0.40, ease_in_out((p - 0.25) / 0.35))
            } else {
                0.40
            };
            CondensePose::still(opacity)
        }
        SummaryStage::Writing => {
            let drop = (BLOCK_Y + 2.0) - LINES[i].0;
            let delay = i as f64 * 0.22;
            let t = t_secs - delay;
            if t < 0.0 {
                return CondensePose {
                    opacity: 0.0,
                    dy: -3.0,
                    scale_x: 1.0,
                    scale_y: 1.0,
                };
            }
            let p = ((t % 4.0) / 4.0) as f32;
            if p <= 0.15 {
                let e = ease_in_out(p / 0.15);
                CondensePose {
                    opacity: lerp(0.0, 0.85, e),
                    dy: lerp(-3.0, 0.0, e),
                    scale_x: 1.0,
                    scale_y: 1.0,
                }
            } else if p <= 0.40 {
                CondensePose::still(0.85)
            } else if p <= 0.70 {
                let e = ease_in_out((p - 0.40) / 0.30);
                CondensePose {
                    opacity: lerp(0.85, 0.0, e),
                    dy: lerp(0.0, drop, e),
                    scale_x: lerp(1.0, 0.6, e),
                    scale_y: lerp(1.0, 0.5, e),
                }
            } else {
                CondensePose {
                    opacity: 0.0,
                    dy: drop,
                    scale_x: 0.6,
                    scale_y: 0.5,
                }
            }
        }
        SummaryStage::Finishing => CondensePose::still(0.12),
    }
}

/// Exact pose for the bottom summary block at elapsed seconds `t_secs`.
pub fn condense_block_pose(stage: SummaryStage, t_secs: f64, reduced_motion: bool) -> CondensePose {
    if reduced_motion {
        return CondensePose::still(match stage {
            SummaryStage::Writing => 0.8,
            SummaryStage::Finishing => 1.0,
            _ => 0.3,
        });
    }
    match stage {
        SummaryStage::Writing => block_gather(((t_secs.max(0.0) % 4.0) / 4.0) as f32),
        SummaryStage::Finishing => block_gather(((t_secs.max(0.0) % 2.8) / 2.8) as f32),
        _ => CondensePose::still(0.3),
    }
}

/// Exact `slide_in` open fraction (0..=1) at `elapsed_secs` using 300 ms ease-out.
pub fn slide_in_fraction(elapsed_secs: f64, opening: bool, reduced_motion: bool) -> f32 {
    if reduced_motion {
        return if opening { 1.0 } else { 0.0 };
    }
    let t = (elapsed_secs / 0.3).clamp(0.0, 1.0) as f32;
    let eased = Easing::EASE_OUT.eval(t);
    if opening { eased } else { 1.0 - eased }
}

/// Convenience alias matching Step 1 naming: `condense(theme, stage, size)`.
pub fn condense(theme: &Theme, stage: SummaryStage, box_size: f32) -> El {
    summary_animation(theme, stage, box_size, false)
}

/// Renders the condensing illustration at an exact timestamp (for deterministic tests & sheets).
pub fn condense_at(
    theme: &Theme,
    stage: SummaryStage,
    box_size: f32,
    t_secs: f64,
    reduced_motion: bool,
) -> El {
    let k = box_size / 48.0;
    let color = if stage == SummaryStage::Waiting {
        theme.muted
    } else {
        theme.accent
    };
    let mut frame = el().size(box_size, box_size).shrink_by(0.0);
    for (i, (y, w)) in LINES.iter().enumerate() {
        let pose = condense_line_pose(stage, i, t_secs, reduced_motion);
        frame = frame.child(
            el().absolute(8.0 * k, (*y + pose.dy) * k)
                .size(*w * k, 4.0 * k)
                .radius(2.0 * k)
                .fill(color)
                .opacity(pose.opacity)
                .scale_xy(pose.scale_x, pose.scale_y),
        );
    }
    let bp = condense_block_pose(stage, t_secs, reduced_motion);
    frame.child(
        el().absolute(8.0 * k, (BLOCK_Y + bp.dy) * k)
            .size(32.0 * k, 9.0 * k)
            .radius(3.0 * k)
            .fill(color)
            .opacity(bp.opacity)
            .scale_xy(bp.scale_x, bp.scale_y),
    )
}

/// Message lines folding into one block, matching `SummaryAnimation.tsx` and `.condense-*`.
pub fn summary_animation(
    theme: &Theme,
    stage: SummaryStage,
    box_size: f32,
    reduced_motion: bool,
) -> El {
    let k = box_size / 48.0;
    let color = if stage == SummaryStage::Waiting {
        theme.muted
    } else {
        theme.accent
    };
    let mut frame = el().size(box_size, box_size).shrink_by(0.0);
    let compact_scale = k < 0.9;
    let folds = if compact_scale {
        [FOLD_0_SCALED, FOLD_1_SCALED, FOLD_2_SCALED, FOLD_3_SCALED]
    } else {
        [FOLD_0, FOLD_1, FOLD_2, FOLD_3]
    };

    for (i, (y, w)) in LINES.iter().enumerate() {
        let mut bar = el()
            .absolute(8.0 * k, *y * k)
            .size(*w * k, 4.0 * k)
            .radius(2.0 * k)
            .fill(color);
        if reduced_motion {
            bar = bar.opacity(match stage {
                SummaryStage::Waiting => 0.45,
                SummaryStage::Finishing => 0.12,
                SummaryStage::Writing => 0.55,
                SummaryStage::Reading | SummaryStage::Thinking => 0.75,
            });
        } else {
            bar = match stage {
                SummaryStage::Waiting => bar
                    .opacity(0.45)
                    .looping(LoopSpec::sequence(Sequence::new(REST_FRAMES).repeating())),
                SummaryStage::Reading => bar.opacity(0.75).looping(LoopSpec::sequence(
                    Sequence::new(READ_FRAMES).repeating().delay(i as f64 * 0.3),
                )),
                SummaryStage::Thinking => bar.opacity(0.75).looping(LoopSpec::sequence(
                    Sequence::new(THINK_FRAMES)
                        .repeating()
                        .delay(i as f64 * 0.3),
                )),
                SummaryStage::Writing => bar.looping(LoopSpec::sequence(
                    Sequence::new(folds[i]).repeating().delay(i as f64 * 0.22),
                )),
                SummaryStage::Finishing => bar.opacity(0.12),
            };
        }
        frame = frame.child(bar);
    }

    let mut block = el()
        .absolute(8.0 * k, BLOCK_Y * k)
        .size(32.0 * k, 9.0 * k)
        .radius(3.0 * k)
        .fill(color);
    if reduced_motion {
        block = block.opacity(match stage {
            SummaryStage::Writing => 0.8,
            SummaryStage::Finishing => 1.0,
            _ => 0.3,
        });
    } else {
        block = match stage {
            SummaryStage::Writing => block.opacity(0.45).looping(LoopSpec::sequence(
                Sequence::new(GATHER_WRITING).repeating(),
            )),
            SummaryStage::Finishing => block.opacity(1.0).looping(LoopSpec::sequence(
                Sequence::new(GATHER_FINISHING).repeating(),
            )),
            _ => block.opacity(0.3),
        };
    }
    frame.child(block)
}

/// Spinning conic-gradient border matching `.snake-border` and `.snake-border-glow`.
///
/// When `lively` is false, renders a calm static border (`danger` red when failed).
pub fn snake_border(
    theme: &Theme,
    key: impl Into<String>,
    lively: bool,
    tight_glow: bool,
    danger: bool,
    inner: El,
) -> El {
    let key = key.into();
    let content = col()
        .w_full()
        .radius(radius::L - 1.5)
        .fill(theme.panel)
        .clip_rounded(radius::L - 1.5)
        .child(inner);
    if !lively {
        let border = if danger {
            theme.danger.alpha(0.45)
        } else {
            theme.hairline
        };
        return col()
            .key(key)
            .w_full()
            .padding(1.5)
            .radius(radius::L)
            .fill(border)
            .child(content);
    }
    let stops = [
        (0.0, theme.accent.alpha(0.0)),
        (255.0 / 360.0, theme.accent.alpha(0.0)),
        (295.0 / 360.0, theme.accent.alpha(0.25)),
        (348.0 / 360.0, theme.accent),
        (1.0, theme.accent.alpha(0.0)),
    ];
    let glow_alpha = if tight_glow { 0.60 } else { 0.55 };
    let glow_blur = if tight_glow { 10.0 } else { 24.0 };
    col()
        .key(key)
        .w_full()
        .padding(1.5)
        .radius(radius::L)
        .clip_rounded(radius::L)
        .fill(theme.hairline)
        .conic_gradient([0.5, 0.5], 0.0, stops)
        .looping(LoopSpec::conic_angle(2.2))
        .shadow(0.0, glow_blur, theme.accent.alpha(glow_alpha))
        .child(content)
}

/// 12-step spinner ring matching `.spinner-ring` (`1s steps(12, end) infinite`).
pub fn spinner_ring(theme: &Theme, dim: f32, color: Color) -> El {
    let stops = [
        (0.0, color),
        (0.25, color),
        (0.26, color.alpha(0.22)),
        (1.0, color.alpha(0.22)),
    ];
    let inner_dim = (dim - 4.0).max(2.0);
    el().size(dim, dim)
        .shrink_by(0.0)
        .radius(radius::PILL)
        .clip_rounded(radius::PILL)
        .conic_gradient([0.5, 0.5], 0.0, stops)
        .looping(LoopSpec::conic_angle(1.0).fps(12.0))
        .child(
            el().absolute(2.0, 2.0)
                .size(inner_dim, inner_dim)
                .radius(radius::PILL)
                .fill(theme.panel),
        )
}

/// Indeterminate horizontal progress sweep matching `.stage-sweep` (`2.4s ease-in-out infinite`).
pub fn stage_sweep(theme: &Theme, done: bool, active: bool, reduced_motion: bool) -> El {
    let track_bg = if done {
        theme.accent
    } else {
        theme.fg.alpha(0.08)
    };
    let mut track = el()
        .w_full()
        .h(4.0)
        .radius(radius::PILL)
        .fill(track_bg)
        .clip_rounded(radius::PILL);
    if active {
        let mut sweep = el().w_full().h(4.0).radius(radius::PILL).fill(theme.accent);
        if reduced_motion {
            sweep = sweep.opacity(0.55);
        } else {
            sweep = sweep.looping(LoopSpec::slide(2.4, [-1.0, 0.0], [1.0, 0.0]));
        }
        track = track.child(sweep);
    }
    track
}

/// Stage name easing in smoothly whenever `key` changes (matching `.stage-in`, 0.3s ease-out).
pub fn stage_in(
    theme: &Theme,
    key: impl Into<String>,
    words: &str,
    font_size: f32,
    color: Color,
    reduced_motion: bool,
) -> El {
    let mut label = text(words.to_owned())
        .key(key.into())
        .font(theme.text(font_size, 400.0))
        .color(color)
        .truncate()
        .min_w(0.0);
    if !reduced_motion {
        label = label.sequence(Sequence::new(STAGE_IN_FRAMES));
    }
    label
}

/// Convenience alias matching Step 1 naming: `shimmer(theme, words, font)`.
pub fn shimmer(theme: &Theme, words: &str, font: rune::TextStyle) -> El {
    shimmer_text(theme, "shimmer", words, font, true, theme.fg, false)
}

/// Headline text with a calm progress shimmer when `lively` (matching `.shimmer-progress` and
/// `@keyframes shimmer-sweep`: right-to-left `100% -> -150%` over 2.2 s linear).
pub fn shimmer_text(
    theme: &Theme,
    key: impl Into<String>,
    words: &str,
    font: rune::TextStyle,
    lively: bool,
    fallback_color: Color,
    reduced_motion: bool,
) -> El {
    let base = text(words.to_owned())
        .key(key.into())
        .font(font)
        .color(if lively && !reduced_motion {
            theme.muted
        } else {
            fallback_color
        })
        .truncate()
        .min_w(0.0);
    if !lively || reduced_motion {
        return base;
    }
    // Sweeps right-to-left matching CSS `@keyframes shimmer-sweep` (`100% -> -150%`).
    let sheen = el()
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .linear_gradient(
            100.0_f32.to_radians(),
            [
                (0.0, theme.accent.alpha(0.0)),
                (0.40, theme.accent.alpha(0.0)),
                (0.50, theme.accent.alpha(0.45)),
                (0.60, theme.accent.alpha(0.0)),
                (1.0, theme.accent.alpha(0.0)),
            ],
        )
        .looping(LoopSpec::slide(2.2, [1.0, 0.0], [-1.5, 0.0]).easing(Easing::LINEAR));
    row()
        .min_w(0.0)
        .clip_rounded(radius::S)
        .child(base)
        .child(sheen)
}

/// Opens and closes an overview card without making siblings below jump (matching `SlideIn.tsx`:
/// 300 ms ease-out height + opacity).
pub fn slide_in(key: impl Into<String>, visible: bool, child: El) -> El {
    let anim = Curve::tween(0.3, Easing::EASE_OUT);
    col()
        .key(key.into())
        .w_full()
        .animated_height_auto(visible, anim)
        .opacity(if visible { 1.0 } else { 0.0 })
        .transition(Transition::opacity())
        .clip_rounded(0.0)
        .child(child)
}

/// One option of [`segmented`].
pub struct Segment<'a, T: Copy + PartialEq + 'static> {
    pub value: T,
    pub label: String,
    pub _marker: std::marker::PhantomData<&'a ()>,
}

impl<T: Copy + PartialEq + 'static> Segment<'_, T> {
    pub fn new(value: T, label: impl Into<String>) -> Self {
        Self {
            value,
            label: label.into(),
            _marker: std::marker::PhantomData,
        }
    }
}

/// Reusable segmented tab bar matching `frontend/src/components/ui/Segmented.tsx`.
pub fn segmented<S: 'static, T: Copy + PartialEq + 'static>(
    theme: &Theme,
    key: &str,
    aria_label: &str,
    options: &[Segment<'_, T>],
    active: T,
    on_change: impl Fn(&mut S, T) + Clone + 'static,
) -> El {
    let mut bar = row()
        .key(key.to_owned())
        .w_full()
        .padding(3.0)
        .gap(2.0)
        .radius(radius::M)
        .fill(theme.fg.alpha(if theme.dark { 0.06 } else { 0.05 }))
        .border(1.0, theme.hairline)
        .role("tablist")
        .label(aria_label.to_owned());
    for (idx, opt) in options.iter().enumerate() {
        let selected = opt.value == active;
        let val = opt.value;
        let cb = on_change.clone();
        let tab = focusable(row(), theme)
            .key(format!("{key}-{idx}"))
            .grow(1.0)
            .min_w(0.0)
            .h(30.0)
            .px(space::S)
            .center()
            .radius(radius::S)
            .role("tab")
            .checked(selected)
            .label(opt.label.clone())
            .fill(if selected {
                theme.panel
            } else {
                Color::srgb_u8(0, 0, 0).alpha(0.0)
            })
            .hover_fill(if selected { theme.panel } else { theme.hover })
            .border(
                1.0,
                if selected {
                    theme.border
                } else {
                    Color::srgb_u8(0, 0, 0).alpha(0.0)
                },
            )
            .transition(Transition::opacity())
            .on_press(move |s: &mut S| cb(s, val))
            .child(
                text(opt.label.clone())
                    .font(theme.text(size::SMALL, if selected { 600.0 } else { 450.0 }))
                    .color(if selected { theme.fg } else { theme.muted })
                    .truncate(),
            );
        bar = bar.child(tab);
    }
    bar
}
