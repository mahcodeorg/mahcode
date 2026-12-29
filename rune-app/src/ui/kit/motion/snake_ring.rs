//! Circular spinning conic-gradient ring sharing [`conic_frame`] with [`super::snake_border`].

use rune::{Color, El, Shadow};

use super::super::{Theme, radius};
use super::{SNAKE_CALM_SECS, SNAKE_SECS, conic_frame, should_animate};

/// Motion variant for [`snake_ring`].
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

/// Six seamless stops for the calm ring (`.bot-border-waiting`), starting and ending at 0.10.
pub fn calm_ring_stops(accent: Color) -> [(f32, Color); 6] {
    [
        (0.0, accent.alpha(0.10)),
        (145.0 / 360.0, accent.alpha(0.10)),
        (210.0 / 360.0, accent.alpha(0.50)),
        (275.0 / 360.0, accent.alpha(0.10)),
        (330.0 / 360.0, accent.alpha(0.50)),
        (1.0, accent.alpha(0.10)),
    ]
}

/// Circular spinning border sharing [`conic_frame`] with [`super::snake_border`].
pub fn snake_ring(theme: &Theme, spec: SnakeRing, inner: El) -> El {
    let accent = spec.color.unwrap_or(theme.accent);
    match spec.variant {
        RingVariant::Active => {
            let stops = [
                (0.0, accent.alpha(0.14)),
                (220.0 / 360.0, accent.alpha(0.14)),
                (285.0 / 360.0, accent.alpha(0.60)),
                (342.0 / 360.0, accent),
                (1.0, accent.alpha(0.14)),
            ];
            let glow = Some(Shadow {
                x: 0.0,
                y: 0.0,
                blur: 14.0,
                spread: -4.0,
                color: accent.alpha(0.50),
                inset: false,
            });
            conic_frame(
                spec.key,
                radius::PILL,
                spec.width,
                theme.hairline,
                &stops,
                SNAKE_SECS,
                glow,
                should_animate(true, spec.reduced_motion),
                inner,
            )
        }
        RingVariant::Calm => {
            let stops = calm_ring_stops(accent);
            let glow = Some(Shadow {
                x: 0.0,
                y: 0.0,
                blur: 10.0,
                spread: -5.0,
                color: accent.alpha(0.35),
                inset: false,
            });
            conic_frame(
                spec.key,
                radius::PILL,
                spec.width,
                theme.hairline,
                &stops,
                SNAKE_CALM_SECS,
                glow,
                should_animate(true, spec.reduced_motion),
                inner,
            )
        }
        RingVariant::Static => conic_frame(
            spec.key,
            radius::PILL,
            spec.width,
            theme.hairline,
            &[],
            SNAKE_SECS,
            None,
            false,
            inner,
        ),
    }
}
