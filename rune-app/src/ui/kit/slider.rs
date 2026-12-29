//! A slider with a few named stops: a pill track filled up to a round thumb.

use rune::{Cursor, El, Tx, el, row};

use super::Theme;

const HEIGHT: f32 = 24.0;
const THUMB: f32 = 18.0;
/// From the track's ends to the first and last stops.
const INSET: f32 = 10.0;

/// The stop nearest to `x` on a track `width` wide.
fn stop_at(x: f32, width: f32, stops: usize) -> usize {
    let rail = width - 2.0 * INSET;
    if stops < 2 || rail <= 0.0 {
        return 0;
    }
    let ratio = ((x - INSET) / rail).clamp(0.0, 1.0);
    (ratio * (stops - 1) as f32).round() as usize
}

/// `at` is `None` while nothing is chosen. Click or drag to a stop.
pub fn step_slider<S: 'static>(
    theme: &Theme,
    key: &str,
    width: f32,
    stops: usize,
    at: Option<usize>,
    label: &str,
    on_pick: impl Fn(&mut S, usize, &mut Tx) + 'static,
) -> El {
    let rail = width - 2.0 * INSET;
    let x = |stop: usize| INSET + rail * stop as f32 / stops.saturating_sub(1).max(1) as f32;
    let dot = |centre: f32, side: f32| {
        el().pin(
            Some(centre - side / 2.0),
            Some((HEIGHT - side) / 2.0),
            None,
            None,
        )
        .size(side, side)
        .radius(side / 2.0)
    };
    let mut track = row()
        .key(key.to_owned())
        .size(width, HEIGHT)
        .shrink_by(0.0)
        .radius(HEIGHT / 2.0)
        .fill(theme.raised)
        .role("slider")
        .label(label.to_owned())
        .cursor(Cursor::Pointer)
        .on_drag(move |s: &mut S, drag, tx| {
            let stop = stop_at(drag.x, drag.w, stops);
            if at != Some(stop) {
                on_pick(s, stop, tx);
            }
        });
    if let Some(at) = at {
        track = track.child(
            el().pin(Some(0.0), Some(0.0), None, Some(0.0))
                .w(x(at) + INSET)
                .radius(HEIGHT / 2.0)
                .fill(theme.accent.alpha(0.22)),
        );
    }
    for stop in 0..stops {
        let lit = at.is_some_and(|at| stop <= at);
        track = track.child(dot(x(stop), 4.0).fill(if lit { theme.accent } else { theme.faint }));
    }
    if let Some(at) = at {
        track = track.child(
            dot(x(at), THUMB)
                .fill(theme.accent)
                .border(2.0, theme.panel),
        );
    }
    track
}
