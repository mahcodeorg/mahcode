//! Four lines condensing into a block, built once in 48×48 space and scaled uniformly.

use rune::{Beat, El, LoopSpec, Sequence, el};

use super::super::Theme;
use super::{
    CONDENSE_FINISH_SECS, CONDENSE_READ_SECS, CONDENSE_THINK_SECS, CONDENSE_WAIT_SECS,
    CONDENSE_WRITE_SECS, EASE_IN_OUT, EASE_LINEAR, should_animate,
};

/// Stage of [`condense`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum CondenseStage {
    Waiting,
    #[default]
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

/// Plain-data spec for [`condense`].
#[derive(Clone, Debug)]
pub struct Condense {
    pub key: String,
    pub stage: CondenseStage,
    pub size: f32,
    pub reduced_motion: bool,
}

impl Default for Condense {
    fn default() -> Self {
        Self {
            key: "condense".to_owned(),
            stage: CondenseStage::Reading,
            size: 36.0,
            reduced_motion: false,
        }
    }
}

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

// Canonical 48×48 drops: (BLOCK_Y + 2.0) - line_y = 37 - y.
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

const FOLD: [&[Beat]; 4] = [
    fold_frames!(32.0),
    fold_frames!(25.0),
    fold_frames!(18.0),
    fold_frames!(11.0),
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

/// Renders the condensing illustration once in 48×48 space and scales it uniformly to `spec.size`.
pub fn condense(theme: &Theme, spec: Condense) -> El {
    let color = if spec.stage == CondenseStage::Waiting {
        theme.muted
    } else {
        theme.accent
    };
    let animate = should_animate(true, spec.reduced_motion);
    let mut inner = el().size(48.0, 48.0);

    for (i, (y, w)) in LINES.iter().enumerate() {
        let mut bar = el()
            .key(format!("{}-l{i}", spec.key))
            .absolute(8.0, *y)
            .size(*w, 4.0)
            .radius(2.0)
            .fill(color);
        if !animate {
            bar = bar.opacity(match spec.stage {
                CondenseStage::Waiting => 0.45,
                CondenseStage::Finishing => 0.12,
                _ => 0.75,
            });
        } else {
            bar = match spec.stage {
                CondenseStage::Waiting => {
                    bar.looping(LoopSpec::sequence(Sequence::new(REST_FRAMES).repeating()))
                }
                CondenseStage::Reading => bar.looping(LoopSpec::sequence(
                    Sequence::new(READ_FRAMES).repeating().delay(i as f64 * 0.3),
                )),
                CondenseStage::Thinking => bar.looping(LoopSpec::sequence(
                    Sequence::new(THINK_FRAMES)
                        .repeating()
                        .delay(i as f64 * 0.3),
                )),
                CondenseStage::Writing => bar.looping(LoopSpec::sequence(
                    Sequence::new(FOLD[i]).repeating().delay(i as f64 * 0.22),
                )),
                CondenseStage::Finishing => bar.opacity(0.12),
            };
        }
        inner = inner.child(bar);
    }

    let mut block = el()
        .key(format!("{}-block", spec.key))
        .absolute(8.0, BLOCK_Y)
        .size(32.0, 9.0)
        .radius(3.0)
        .fill(color);
    if !animate {
        block = block.opacity(match spec.stage {
            CondenseStage::Writing => 0.8,
            CondenseStage::Finishing => 1.0,
            _ => 0.3,
        });
    } else {
        block = match spec.stage {
            CondenseStage::Writing => block.looping(LoopSpec::sequence(
                Sequence::new(GATHER_WRITING).repeating(),
            )),
            CondenseStage::Finishing => block.looping(LoopSpec::sequence(
                Sequence::new(GATHER_FINISHING).repeating(),
            )),
            _ => block.opacity(0.3),
        };
    }
    inner = inner.child(block);

    let s = spec.size / 48.0;
    let offset = (spec.size - 48.0) * 0.5;
    el().key(spec.key)
        .size(spec.size, spec.size)
        .shrink_by(0.0)
        .child(inner.absolute(offset, offset).scale(s))
}
