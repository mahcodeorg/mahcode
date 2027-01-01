//! The card of a long run that writes a summary and locks its chat
//! (`SummaryProgressCard.tsx`): running, or failed. Plain data and callbacks only.

use rune::{El, IntoPressHandler, col, el, row, text};

use super::theme::{radius, size, space};
use super::{
    Condense, CondenseStage, SnakeBorder, Sweep, Theme, Tone, condense, icons, small_button,
    snake_border, sweep,
};

/// What a running card says.
pub struct ProgressCard<'a> {
    pub key: &'a str,
    pub headline: &'a str,
    pub stage: CondenseStage,
    pub stage_label: &'a str,
    pub elapsed: Option<String>,
    /// The line under the stage; `warn` for a wait or a retry.
    pub detail: &'a str,
    pub warn: bool,
    /// The segments of the stage bar, and which one is being worked on.
    pub steps: &'a [&'a str],
    pub active: Option<usize>,
    pub cancel_label: &'a str,
    pub cancel_pending: bool,
    pub footnote: &'a str,
    pub narrow: bool,
    pub reduced_motion: bool,
}

fn line(theme: &Theme, words: &str, size: f32, weight: f32, color: rune::Color) -> El {
    text(words.to_owned())
        .font(theme.text(size, weight))
        .color(color)
}

fn steps(theme: &Theme, card: &ProgressCard<'_>) -> El {
    let mut bar = row().w_full().gap(space::XS + 2.0).pt(space::M);
    for (index, label) in card.steps.iter().enumerate() {
        let done = card.active.is_some_and(|a| index < a);
        let current = card.active == Some(index);
        let track = el().w_full().h(4.0).radius(radius::PILL).fill(if done {
            theme.accent
        } else {
            theme.fg.alpha(0.08)
        });
        let track = if current {
            sweep(
                theme,
                Sweep::bar(true, card.reduced_motion),
                Some(theme.accent),
                track,
            )
        } else {
            track
        };
        let (color, weight) = if current {
            (theme.fg, 600.0)
        } else if done {
            (theme.muted, 400.0)
        } else {
            (theme.faint, 400.0)
        };
        let state = if done {
            "done"
        } else if current {
            "active"
        } else {
            "pending"
        };
        bar = bar.child(
            col()
                .key(format!("{}-step-{index}", card.key))
                .grow(1.0)
                .w(0.0)
                .min_w(0.0)
                .gap(space::XS)
                .role("img")
                .label(format!("{label}: {state}"))
                .child(track)
                .child(line(theme, label, size::TINY, weight, color).truncate()),
        );
    }
    bar
}

/// The running card; `cancel` is offered only for a run that can be stopped.
pub fn progress_card<M>(
    theme: &Theme,
    card: ProgressCard<'_>,
    cancel: Option<impl IntoPressHandler<M>>,
) -> El {
    let picture = condense(
        theme,
        Condense {
            key: format!("{}-picture", card.key),
            stage: card.stage,
            size: if card.narrow { 48.0 } else { 56.0 },
            reduced_motion: card.reduced_motion,
        },
    );
    let mut stage_row = row().w_full().gap(space::S).center_y().child(
        line(theme, card.stage_label, size::UI, 400.0, theme.fg)
            .key(format!("{}-stage", card.key))
            .truncate()
            .min_w(0.0)
            .shrink(),
    );
    if let Some(elapsed) = &card.elapsed {
        stage_row = stage_row.child(
            line(theme, elapsed, size::SMALL, 400.0, theme.faint)
                .key(format!("{}-elapsed", card.key))
                .font_features([(*b"tnum", 1)])
                .shrink_by(0.0),
        );
    }
    let words = col()
        .grow(1.0)
        .w(0.0)
        .min_w(0.0)
        .gap(space::HAIR)
        .child(
            line(theme, card.headline, size::BODY, 600.0, theme.fg)
                .key(format!("{}-headline", card.key))
                .wrap()
                .w_full(),
        )
        .child(stage_row)
        // Always there, so that a wait or a retry moves nothing.
        .child(
            line(
                theme,
                if card.detail.is_empty() {
                    "\u{a0}"
                } else {
                    card.detail
                },
                size::SMALL,
                400.0,
                if card.warn {
                    theme.shades(Tone::Warn).ink
                } else {
                    theme.muted
                },
            )
            .key(format!("{}-detail", card.key))
            .truncate()
            .w_full(),
        );
    let mut foot = row().w_full().gap(space::M).pt(space::S).center_y().child(
        line(theme, card.footnote, size::TINY, 400.0, theme.faint)
            .wrap()
            .grow(1.0)
            .w(0.0)
            .min_w(0.0),
    );
    if let Some(cancel) = cancel {
        foot = foot.child(
            small_button(
                theme,
                &format!("{}-cancel", card.key),
                None,
                card.cancel_label,
                super::Look::Quiet,
                cancel,
            )
            .disabled(card.cancel_pending),
        );
    }
    let body = col()
        .w_full()
        .px(space::L)
        .py(space::M)
        .child(
            row()
                .w_full()
                .gap(space::M)
                .center_y()
                .child(picture)
                .child(words),
        )
        .child(steps(theme, &card))
        .child(foot);
    // Only the stage is announced, not the clock or the count.
    let announcement = format!("{} {}", card.headline, card.stage_label);
    col()
        .key(card.key.to_owned())
        .w_full()
        .role("status")
        .label(announcement)
        .child(snake_border(
            theme,
            SnakeBorder {
                key: format!("{}-border", card.key),
                reduced_motion: card.reduced_motion,
                ..SnakeBorder::default().wide()
            },
            body,
        ))
}

/// A failed run: the message and the way to put the card away. `link` follows the message.
pub fn progress_error<M>(
    theme: &Theme,
    key: &str,
    headline: &str,
    error: &str,
    link: Option<El>,
    dismiss: impl IntoPressHandler<M>,
) -> El {
    let words = col()
        .grow(1.0)
        .w(0.0)
        .min_w(0.0)
        .gap(space::XS)
        .child(
            line(theme, headline, size::UI, 600.0, theme.fg)
                .wrap()
                .w_full(),
        )
        .child(
            line(theme, error, size::SMALL, 400.0, theme.danger)
                .key(format!("{key}-message"))
                .wrap()
                .w_full(),
        )
        .children(link.map(|link| row().child(link)));
    row()
        .key(format!("{key}-error"))
        .w_full()
        .px(space::L)
        .py(space::M)
        .gap(space::M)
        .items_start()
        .radius(radius::L)
        .fill(theme.panel)
        .border(1.0, theme.danger.alpha(0.4))
        .role("alert")
        .label(format!("{headline} {error}"))
        .child(icons::view(&icons::TRIANGLE_ALERT, 15.0, theme.danger).mt(2.0))
        .child(words)
        .child(small_button(
            theme,
            &format!("{key}-dismiss"),
            None,
            "Dismiss",
            super::Look::Quiet,
            dismiss,
        ))
}
