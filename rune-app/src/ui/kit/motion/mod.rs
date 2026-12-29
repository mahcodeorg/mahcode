//! General renderer-owned animation building blocks shared across the whole app.
//!
//! Nothing here knows about domain concepts (compaction, bots, sessions). Every periodic loop is
//! owned by Rune's compositor clock (`LoopSpec`) and stops cleanly when removed or when Reduce
//! Motion is active.

pub mod condense;

pub use condense::CondenseStage as SummaryStage;
pub use condense::{
    CondensePose, CondenseStage, condense, condense_at, condense_block_pose, condense_line_pose,
    summary_animation,
};

use rune::{Beat, Color, Curve, Easing, El, LoopSpec, Sequence, Transition, col, el, row, text};

use super::theme::{radius, size, space};
use super::{Theme, focusable};

// ── Shared timing & easing constants ────────────────────────────────────────────────────────────
pub const SNAKE_SECS: f64 = 2.2;
pub const SNAKE_CALM_SECS: f64 = 4.2;
pub const SHIMMER_SECS: f64 = 2.2;
pub const SLIDE_SECS: f32 = 0.3;
pub const STAGE_IN_SECS: f64 = 0.3;
pub const STAGE_SWEEP_SECS: f64 = 2.4;
pub const ROW_SWEEP_SECS: f64 = 3.0;
pub const ROW_SWEEP_FAST_SECS: f64 = 1.8;
pub const SPINNER_SECS: f64 = 1.0;

pub const CONDENSE_WAIT_SECS: f64 = 3.6;
pub const CONDENSE_READ_SECS: f64 = 2.8;
pub const CONDENSE_THINK_SECS: f64 = 4.2;
pub const CONDENSE_WRITE_SECS: f64 = 4.0;
pub const CONDENSE_FINISH_SECS: f64 = 2.8;

pub const EASE_OUT_SLIDE: Easing = Easing::EASE_OUT;
pub const EASE_IN_OUT: Easing = Easing::EASE_IN_OUT;
pub const EASE_LINEAR: Easing = Easing::LINEAR;

/// One shared helper for respecting system Reduce Motion across all motion parts.
pub(crate) fn should_animate(active: bool, reduced_motion: bool) -> bool {
    active && !reduced_motion
}

/// Shared note for a queued operation waiting for a slot.
pub const WAITING_FOR_SLOT: &str = "Waiting for a free slot";

/// Format a millisecond duration (`0s`, `1m 05s`, `1h 02m`).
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

/// Format a retry countdown note.
pub fn retry_text(attempt: u32, max_retries: u32, retry_in_seconds: u64) -> String {
    format!("Retrying {attempt} of {max_retries} in {retry_in_seconds}s")
}

// ── Shared conic-gradient border / ring primitive ───────────────────────────────────────────────

/// Shared conic-gradient frame used by both [`snake_border`] and [`snake_ring`].
#[allow(clippy::too_many_arguments)]
fn conic_frame(
    key: String,
    outer_radius: f32,
    line_width: f32,
    base_fill: Color,
    stops: [(f32, Color); 5],
    seconds: f64,
    glow_blur: f32,
    glow_color: Color,
    animate: bool,
    inner: El,
) -> El {
    let inner_radius = (outer_radius - line_width).max(0.0);
    let content = col()
        .w_full()
        .radius(inner_radius)
        .clip_rounded(inner_radius)
        .child(inner);
    if !animate {
        return col()
            .key(key)
            .padding(line_width)
            .radius(outer_radius)
            .fill(base_fill)
            .child(content);
    }
    let mut frame = col()
        .key(key)
        .padding(line_width)
        .radius(outer_radius)
        .clip_rounded(outer_radius)
        .fill(base_fill)
        .conic_gradient([0.5, 0.5], 0.0, stops)
        .looping(LoopSpec::conic_angle(seconds));
    if glow_blur > 0.0 {
        frame = frame.shadow(0.0, glow_blur, glow_color);
    }
    frame.child(content)
}

// ── snake_border ────────────────────────────────────────────────────────────────────────────────

/// Plain-data specification for [`snake_border`]. Works on compact cards and full dialogs.
#[derive(Clone, Debug)]
pub struct SnakeBorder {
    pub key: String,
    pub radius: f32,
    pub width: f32,
    pub color: Option<Color>,
    pub seconds: f64,
    pub glow: f32,
    pub glow_alpha: f32,
    pub active: bool,
    pub danger: bool,
    pub reduced_motion: bool,
}

impl Default for SnakeBorder {
    fn default() -> Self {
        Self {
            key: "snake-border".to_owned(),
            radius: radius::L,
            width: 1.5,
            color: None,
            seconds: SNAKE_SECS,
            glow: 10.0,
            glow_alpha: 0.60,
            active: true,
            danger: false,
            reduced_motion: false,
        }
    }
}

/// A rounded frame with a light travelling clockwise around its border. Calm mode keeps the
/// exact same outer dimensions with a plain hairline border.
pub fn snake_border_spec(theme: &Theme, spec: SnakeBorder, inner: El) -> El {
    let accent = spec.color.unwrap_or(theme.accent);
    let base_fill = if spec.danger && !spec.active {
        theme.danger.alpha(0.45)
    } else {
        theme.hairline
    };
    let stops = [
        (0.0, accent.alpha(0.0)),
        (255.0 / 360.0, accent.alpha(0.0)),
        (295.0 / 360.0, accent.alpha(0.25)),
        (348.0 / 360.0, accent),
        (1.0, accent.alpha(0.0)),
    ];
    let inner_r = (spec.radius - spec.width).max(0.0);
    let wrapped = col()
        .w_full()
        .radius(inner_r)
        .fill(theme.panel)
        .child(inner);
    conic_frame(
        spec.key,
        spec.radius,
        spec.width,
        base_fill,
        stops,
        spec.seconds,
        spec.glow,
        accent.alpha(spec.glow_alpha),
        should_animate(spec.active, spec.reduced_motion),
        wrapped,
    )
    .w_full()
}

/// Compatibility helper matching existing callers in `overview/` and `summary.rs`.
pub fn snake_border(
    theme: &Theme,
    key: impl Into<String>,
    lively: bool,
    tight_glow: bool,
    danger: bool,
    inner: El,
) -> El {
    snake_border_spec(
        theme,
        SnakeBorder {
            key: key.into(),
            glow: if tight_glow { 10.0 } else { 24.0 },
            glow_alpha: if tight_glow { 0.60 } else { 0.55 },
            active: lively,
            danger,
            ..Default::default()
        },
        inner,
    )
}

// ── snake_ring ──────────────────────────────────────────────────────────────────────────────────

/// Motion style for [`snake_ring`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum RingVariant {
    /// Single bright arc spinning in 2.2 s (`.bot-border-active`).
    #[default]
    Active,
    /// Calmer dual-arc ring spinning in 4.2 s (`.bot-border-waiting`).
    Calm,
    /// Plain static hairline ring with the same outer size.
    Static,
}

/// Plain-data specification for [`snake_ring`].
#[derive(Clone, Debug)]
pub struct SnakeRing {
    pub key: String,
    pub width: f32,
    pub color: Option<Color>,
    pub variant: RingVariant,
    pub reduced_motion: bool,
}

impl Default for SnakeRing {
    fn default() -> Self {
        Self {
            key: "snake-ring".to_owned(),
            width: 2.0,
            color: None,
            variant: RingVariant::Active,
            reduced_motion: false,
        }
    }
}

/// Circular spinning border sharing [`conic_frame`] with [`snake_border`].
pub fn snake_ring(theme: &Theme, spec: SnakeRing, inner: El) -> El {
    let accent = spec.color.unwrap_or(theme.accent);
    let (stops, seconds, glow_blur, glow_alpha, active) = match spec.variant {
        RingVariant::Active => (
            [
                (0.0, accent.alpha(0.14)),
                (220.0 / 360.0, accent.alpha(0.14)),
                (285.0 / 360.0, accent.alpha(0.60)),
                (342.0 / 360.0, accent),
                (1.0, accent.alpha(0.14)),
            ],
            SNAKE_SECS,
            14.0,
            0.50,
            true,
        ),
        RingVariant::Calm => (
            [
                (0.0, accent.alpha(0.10)),
                (145.0 / 360.0, accent.alpha(0.10)),
                (210.0 / 360.0, accent.alpha(0.50)),
                (275.0 / 360.0, accent.alpha(0.10)),
                (1.0, accent.alpha(0.50)),
            ],
            SNAKE_CALM_SECS,
            10.0,
            0.35,
            true,
        ),
        RingVariant::Static => ([(0.0, theme.hairline); 5], SNAKE_SECS, 0.0, 0.0, false),
    };
    conic_frame(
        spec.key,
        radius::PILL,
        spec.width,
        theme.hairline,
        stops,
        seconds,
        glow_blur,
        accent.alpha(glow_alpha),
        should_animate(active, spec.reduced_motion),
        inner,
    )
}

// ── sweep ───────────────────────────────────────────────────────────────────────────────────────

/// Plain-data specification for [`sweep`].
#[derive(Clone, Copy, Debug)]
pub struct SweepSpec {
    pub seconds: f64,
    pub alpha: f32,
    pub active: bool,
    pub reduced_motion: bool,
}

impl SweepSpec {
    /// Progress-bar sweep (`.stage-sweep`, 2.4 s ease-in-out).
    pub const fn bar(active: bool, reduced_motion: bool) -> Self {
        Self {
            seconds: STAGE_SWEEP_SECS,
            alpha: 1.0,
            active,
            reduced_motion,
        }
    }
    /// Soft card highlight sweep (`.session-card-running`, 3.0 s ease-in-out, 12%).
    pub const fn row(active: bool, reduced_motion: bool) -> Self {
        Self {
            seconds: ROW_SWEEP_SECS,
            alpha: 0.12,
            active,
            reduced_motion,
        }
    }
    /// Faster active card sweep (`.session-card-activity`, 1.8 s ease-in-out, 18%).
    pub const fn row_fast(active: bool, reduced_motion: bool) -> Self {
        Self {
            seconds: ROW_SWEEP_FAST_SECS,
            alpha: 0.18,
            active,
            reduced_motion,
        }
    }
}

/// Passes a soft horizontal band of light across any clipped card or bar.
pub fn sweep(theme: &Theme, spec: SweepSpec, color: Option<Color>, child: El) -> El {
    let tint = color.unwrap_or(theme.accent);
    let mut wrap = el().w_full().clip_rounded(radius::M).child(child);
    if spec.active {
        let mut band = el().absolute(0.0, 0.0).w_full().h_full().linear_gradient(
            90.0_f32.to_radians(),
            [
                (0.0, tint.alpha(0.0)),
                (0.5, tint.alpha(spec.alpha)),
                (1.0, tint.alpha(0.0)),
            ],
        );
        if should_animate(true, spec.reduced_motion) {
            band = band.looping(
                LoopSpec::slide(spec.seconds, [-1.0, 0.0], [1.0, 0.0]).easing(EASE_IN_OUT),
            );
        } else {
            band = band.opacity(spec.alpha * 0.55);
        }
        wrap = wrap.child(band);
    }
    wrap
}

/// Indeterminate horizontal progress track (`.stage-sweep`).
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
        let mut bar = el().w_full().h(4.0).radius(radius::PILL).fill(theme.accent);
        if should_animate(true, reduced_motion) {
            bar = bar.looping(
                LoopSpec::slide(STAGE_SWEEP_SECS, [-1.0, 0.0], [1.0, 0.0]).easing(EASE_IN_OUT),
            );
        } else {
            bar = bar.opacity(0.55);
        }
        track = track.child(bar);
    }
    track
}

// ── spinner_ring, stage_in, shimmer, slide_in, segmented ────────────────────────────────────────

/// 12-step spinner ring (`1s steps(12, end) infinite`).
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
        .looping(LoopSpec::conic_angle(SPINNER_SECS).fps(12.0))
        .child(
            el().absolute(2.0, 2.0)
                .size(inner_dim, inner_dim)
                .radius(radius::PILL)
                .fill(theme.panel),
        )
}

const STAGE_IN_FRAMES: &[Beat] = &[
    Beat::new(0.0).opacity(0.0).translate(0.0, 4.0),
    Beat::new(STAGE_IN_SECS)
        .opacity(1.0)
        .translate(0.0, 0.0)
        .easing(EASE_OUT_SLIDE),
];

/// Text easing in on `key` change (`0.3 s` ease-out, opacity 0→1, `+4 px`→0).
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
    if should_animate(true, reduced_motion) {
        label = label.sequence(Sequence::new(STAGE_IN_FRAMES));
    }
    label
}

/// Plain-data specification for [`shimmer`].
#[derive(Clone, Debug)]
pub struct ShimmerSpec {
    pub key: String,
    pub font: rune::TextStyle,
    pub color: Option<Color>,
    pub highlight: Option<Color>,
    pub active: bool,
    pub reduced_motion: bool,
}

/// Text with a 100° band sweeping right-to-left (`100% -> -150%`) over `2.2 s` linear.
pub fn shimmer(theme: &Theme, spec: ShimmerSpec, words: &str) -> El {
    let animate = should_animate(spec.active, spec.reduced_motion);
    let base_color = if animate {
        spec.color.unwrap_or(theme.muted)
    } else if spec.reduced_motion {
        spec.color.unwrap_or(theme.fg)
    } else {
        spec.color.unwrap_or(theme.muted)
    };
    let base = text(words.to_owned())
        .key(spec.key)
        .font(spec.font)
        .color(base_color)
        .truncate()
        .min_w(0.0);
    if !animate {
        return base;
    }
    let hi = spec.highlight.unwrap_or(theme.accent);
    let sheen = el()
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .linear_gradient(
            100.0_f32.to_radians(),
            [
                (0.0, hi.alpha(0.0)),
                (0.40, hi.alpha(0.0)),
                (0.50, hi.alpha(0.45)),
                (0.60, hi.alpha(0.0)),
                (1.0, hi.alpha(0.0)),
            ],
        )
        .looping(LoopSpec::slide(SHIMMER_SECS, [1.0, 0.0], [-1.5, 0.0]).easing(EASE_LINEAR));
    row()
        .min_w(0.0)
        .clip_rounded(radius::S)
        .child(base)
        .child(sheen)
}

/// Compatibility wrapper for existing callers.
pub fn shimmer_text(
    theme: &Theme,
    key: impl Into<String>,
    words: &str,
    font: rune::TextStyle,
    lively: bool,
    fallback_color: Color,
    reduced_motion: bool,
) -> El {
    shimmer(
        theme,
        ShimmerSpec {
            key: key.into(),
            font,
            color: Some(if lively && !reduced_motion {
                theme.muted
            } else {
                fallback_color
            }),
            highlight: None,
            active: lively,
            reduced_motion,
        },
        words,
    )
}

/// Exact `slide_in` open fraction (`0..=1`) at `elapsed_secs` using `300 ms` ease-out.
pub fn slide_in_fraction(elapsed_secs: f64, opening: bool, reduced_motion: bool) -> f32 {
    if reduced_motion {
        return if opening { 1.0 } else { 0.0 };
    }
    let t = (elapsed_secs / f64::from(SLIDE_SECS)).clamp(0.0, 1.0) as f32;
    let eased = EASE_OUT_SLIDE.eval(t);
    if opening { eased } else { 1.0 - eased }
}

/// Opens and closes any child smoothly (`300 ms` ease-out height + opacity).
pub fn slide_in(key: impl Into<String>, visible: bool, child: El) -> El {
    col()
        .key(key.into())
        .w_full()
        .animated_height_auto(visible, Curve::tween(SLIDE_SECS, EASE_OUT_SLIDE))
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

/// Reusable segmented tab bar.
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
