//! Lines condensing into a single block, scaled around each shape's centre.

use rune::{Beat, Easing, El, LoopSpec, Sequence, el};

use super::{
    CONDENSE_FINISH_SECS, CONDENSE_READ_SECS, CONDENSE_THINK_SECS, CONDENSE_WAIT_SECS,
    CONDENSE_WRITE_SECS, EASE_IN_OUT, EASE_LINEAR, Theme, should_animate,
};

/// Visual stage for [`condense`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CondenseStage {
    Waiting,
    Reading,
    Thinking,
    Writing,
    Finishing,
}

impl CondenseStage {
    pub fn as_str(self) -> &'static str {
        match self {
            CondenseStage::Waiting => "waiting",
            CondenseStage::Reading => "reading",
            CondenseStage::Thinking => "thinking",
            CondenseStage::Writing => "writing",
            CondenseStage::Finishing => "finishing",
        }
    }
}

/// Geometry in the canonical 48×48 coordinate space.
const LINES: [(f32, f32); 4] = [(5.0, 32.0), (12.0, 24.0), (19.0, 29.0), (26.0, 20.0)];
const BLOCK_Y: f32 = 35.0;

const REST_FRAMES: &[Beat] = &[
    Beat::new(0.0).opacity(0.45),
    Beat::new(CONDENSE_WAIT_SECS * 0.5)
        .opacity(0.20)
        .easing(EASE_IN_OUT),
    Beat::new(CONDENSE_WAIT_SECS)
        .opacity(0.45)
        .easing(EASE_IN_OUT),
];

const READ_FRAMES: &[Beat] = &[
    Beat::new(0.0).opacity(0.40),
    Beat::new(CONDENSE_READ_SECS * 0.25)
        .opacity(1.00)
        .easing(EASE_IN_OUT),
    Beat::new(CONDENSE_READ_SECS * 0.60)
        .opacity(0.40)
        .easing(EASE_IN_OUT),
    Beat::new(CONDENSE_READ_SECS)
        .opacity(0.40)
        .easing(EASE_LINEAR),
];

const THINK_FRAMES: &[Beat] = &[
    Beat::new(0.0).opacity(0.40),
    Beat::new(CONDENSE_THINK_SECS * 0.25)
        .opacity(1.00)
        .easing(EASE_IN_OUT),
    Beat::new(CONDENSE_THINK_SECS * 0.60)
        .opacity(0.40)
        .easing(EASE_IN_OUT),
    Beat::new(CONDENSE_THINK_SECS)
        .opacity(0.40)
        .easing(EASE_LINEAR),
];

macro_rules! fold_frames {
    ($drop:expr) => {
        &[
            Beat::new(0.0).opacity(0.0).translate(0.0, -3.0),
            Beat::new(CONDENSE_WRITE_SECS * 0.15)
                .opacity(0.85)
                .translate(0.0, 0.0)
                .easing(EASE_IN_OUT),
            Beat::new(CONDENSE_WRITE_SECS * 0.40)
                .opacity(0.85)
                .translate(0.0, 0.0)
                .easing(EASE_LINEAR),
            Beat::new(CONDENSE_WRITE_SECS * 0.70)
                .opacity(0.0)
                .translate(0.0, $drop)
                .scale(0.58)
                .easing(EASE_IN_OUT),
            Beat::new(CONDENSE_WRITE_SECS)
                .opacity(0.0)
                .translate(0.0, $drop)
                .scale(0.58)
                .easing(EASE_LINEAR),
        ]
    };
}

const FOLD_FULL: [&[Beat]; 4] = [
    fold_frames!(32.0),
    fold_frames!(25.0),
    fold_frames!(18.0),
    fold_frames!(11.0),
];
const FOLD_COMPACT: [&[Beat]; 4] = [
    fold_frames!(24.0),
    fold_frames!(18.75),
    fold_frames!(13.5),
    fold_frames!(8.25),
];

const GATHER_WRITING: &[Beat] = &[
    Beat::new(0.0).opacity(0.45).scale(1.0),
    Beat::new(CONDENSE_WRITE_SECS * 0.35)
        .opacity(0.45)
        .scale(1.0)
        .easing(EASE_LINEAR),
    Beat::new(CONDENSE_WRITE_SECS * 0.75)
        .opacity(1.0)
        .scale(1.08)
        .easing(EASE_IN_OUT),
    Beat::new(CONDENSE_WRITE_SECS)
        .opacity(0.45)
        .scale(1.0)
        .easing(EASE_IN_OUT),
];

const GATHER_FINISHING: &[Beat] = &[
    Beat::new(0.0).opacity(0.45).scale(1.0),
    Beat::new(CONDENSE_FINISH_SECS * 0.35)
        .opacity(0.45)
        .scale(1.0)
        .easing(EASE_LINEAR),
    Beat::new(CONDENSE_FINISH_SECS * 0.75)
        .opacity(1.0)
        .scale(1.08)
        .easing(EASE_IN_OUT),
    Beat::new(CONDENSE_FINISH_SECS)
        .opacity(0.45)
        .scale(1.0)
        .easing(EASE_IN_OUT),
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
    stage: CondenseStage,
    index: usize,
    t_secs: f64,
    reduced_motion: bool,
) -> CondensePose {
    let i = index.min(3);
    if reduced_motion {
        return CondensePose::still(match stage {
            CondenseStage::Waiting => 0.45,
            CondenseStage::Finishing => 0.12,
            _ => 0.75,
        });
    }
    match stage {
        CondenseStage::Waiting => {
            let p = ((t_secs.max(0.0) % CONDENSE_WAIT_SECS) / CONDENSE_WAIT_SECS) as f32;
            let opacity = if p <= 0.5 {
                lerp(0.45, 0.20, ease_in_out(p / 0.5))
            } else {
                lerp(0.20, 0.45, ease_in_out((p - 0.5) / 0.5))
            };
            CondensePose::still(opacity)
        }
        CondenseStage::Reading | CondenseStage::Thinking => {
            let period = if stage == CondenseStage::Reading {
                CONDENSE_READ_SECS
            } else {
                CONDENSE_THINK_SECS
            };
            let t = t_secs - (i as f64 * 0.3);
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
        CondenseStage::Writing => {
            let drop = (BLOCK_Y + 2.0) - LINES[i].0;
            let t = t_secs - (i as f64 * 0.22);
            if t < 0.0 {
                return CondensePose {
                    opacity: 0.0,
                    dy: -3.0,
                    scale_x: 1.0,
                    scale_y: 1.0,
                };
            }
            let p = ((t % CONDENSE_WRITE_SECS) / CONDENSE_WRITE_SECS) as f32;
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
        CondenseStage::Finishing => CondensePose::still(0.12),
    }
}

/// Exact pose for the bottom block at elapsed seconds `t_secs`.
pub fn condense_block_pose(
    stage: CondenseStage,
    t_secs: f64,
    reduced_motion: bool,
) -> CondensePose {
    if reduced_motion {
        return CondensePose::still(match stage {
            CondenseStage::Writing => 0.8,
            CondenseStage::Finishing => 1.0,
            _ => 0.3,
        });
    }
    match stage {
        CondenseStage::Writing => {
            block_gather(((t_secs.max(0.0) % CONDENSE_WRITE_SECS) / CONDENSE_WRITE_SECS) as f32)
        }
        CondenseStage::Finishing => {
            block_gather(((t_secs.max(0.0) % CONDENSE_FINISH_SECS) / CONDENSE_FINISH_SECS) as f32)
        }
        _ => CondensePose::still(0.3),
    }
}

/// Public entry point matching Step 1 naming.
pub fn condense(theme: &Theme, stage: CondenseStage, box_size: f32) -> El {
    summary_animation(theme, stage, box_size, false)
}

/// Lines folding into one block on Rune's shared compositor clock.
pub fn summary_animation(
    theme: &Theme,
    stage: CondenseStage,
    box_size: f32,
    reduced_motion: bool,
) -> El {
    let k = box_size / 48.0;
    let color = if stage == CondenseStage::Waiting {
        theme.muted
    } else {
        theme.accent
    };
    let animate = should_animate(true, reduced_motion);
    let folds = if k < 0.9 { FOLD_COMPACT } else { FOLD_FULL };
    let mut frame = el().size(box_size, box_size).shrink_by(0.0);

    for (i, (y, w)) in LINES.iter().enumerate() {
        let mut bar = el()
            .absolute(8.0 * k, *y * k)
            .size(*w * k, 4.0 * k)
            .radius(2.0 * k)
            .fill(color);
        if !animate {
            bar = bar.opacity(condense_line_pose(stage, i, 0.0, true).opacity);
        } else {
            bar = match stage {
                CondenseStage::Waiting => bar
                    .opacity(0.45)
                    .looping(LoopSpec::sequence(Sequence::new(REST_FRAMES).repeating())),
                CondenseStage::Reading => bar.opacity(0.75).looping(LoopSpec::sequence(
                    Sequence::new(READ_FRAMES).repeating().delay(i as f64 * 0.3),
                )),
                CondenseStage::Thinking => bar.opacity(0.75).looping(LoopSpec::sequence(
                    Sequence::new(THINK_FRAMES)
                        .repeating()
                        .delay(i as f64 * 0.3),
                )),
                CondenseStage::Writing => bar.looping(LoopSpec::sequence(
                    Sequence::new(folds[i]).repeating().delay(i as f64 * 0.22),
                )),
                CondenseStage::Finishing => bar.opacity(0.12),
            };
        }
        frame = frame.child(bar);
    }

    let mut block = el()
        .absolute(8.0 * k, BLOCK_Y * k)
        .size(32.0 * k, 9.0 * k)
        .radius(3.0 * k)
        .fill(color);
    if !animate {
        block = block.opacity(condense_block_pose(stage, 0.0, true).opacity);
    } else {
        block = match stage {
            CondenseStage::Writing => block.opacity(0.45).looping(LoopSpec::sequence(
                Sequence::new(GATHER_WRITING).repeating(),
            )),
            CondenseStage::Finishing => block.opacity(0.45).looping(LoopSpec::sequence(
                Sequence::new(GATHER_FINISHING).repeating(),
            )),
            _ => block.opacity(0.3),
        };
    }
    frame.child(block)
}

/// Renders `condense` at an exact timestamp (for deterministic tests & contact sheets).
pub fn condense_at(
    theme: &Theme,
    stage: CondenseStage,
    box_size: f32,
    t_secs: f64,
    reduced_motion: bool,
) -> El {
    let k = box_size / 48.0;
    let color = if stage == CondenseStage::Waiting {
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
