//! A rounded frame with a light running clockwise around its border.

use rune::{Color, El, Shadow, col};

use super::super::{Theme, radius};
use super::{SNAKE_SECS, conic_frame, should_animate};

/// Plain-data spec for [`snake_border`]. Works on compact cards and full dialogs.
#[derive(Clone, Debug)]
pub struct SnakeBorder {
    pub key: String,
    pub radius: f32,
    pub width: f32,
    pub color: Option<Color>,
    pub seconds: f64,
    pub glow_blur: f32,
    pub glow_spread: f32,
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
            // Tight glow matches `.snake-border-glow.context-card-glow`.
            glow_blur: 10.0,
            glow_spread: -4.0,
            glow_alpha: 0.60,
            active: true,
            danger: false,
            reduced_motion: false,
        }
    }
}

impl SnakeBorder {
    /// Wide dialog glow matching `.snake-border-glow` (`blur: 28, spread: -8, alpha: 0.55`).
    pub fn wide(mut self) -> Self {
        self.glow_blur = 28.0;
        self.glow_spread = -8.0;
        self.glow_alpha = 0.55;
        self
    }
}

/// Renders a rounded border with a spinning conic light; calm mode keeps identical outer size.
pub fn snake_border(theme: &Theme, spec: SnakeBorder, inner: El) -> El {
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
    let glow = (spec.glow_blur > 0.0).then_some(Shadow {
        x: 0.0,
        y: 0.0,
        blur: spec.glow_blur,
        spread: spec.glow_spread,
        color: accent.alpha(spec.glow_alpha),
        inset: false,
    });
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
        &stops,
        spec.seconds,
        glow,
        should_animate(spec.active, spec.reduced_motion),
        wrapped,
    )
    .w_full()
}
