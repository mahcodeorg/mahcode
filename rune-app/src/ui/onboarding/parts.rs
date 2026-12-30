//! The guide's own parts, in the web's sizes (`ui/primitives.tsx`): 44 px buttons and inputs.

use rune::{Beat, El, IntoPressHandler, Sequence, TextStyle, col, el, row, text};
use rune_kit::MarkdownStyle;

use crate::ui::State;
use crate::ui::kit::{self, Theme, Tone, focusable, icons};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    Primary,
    Secondary,
    Ghost,
}

/// The web's `Button`, at `height` px.
#[allow(clippy::too_many_arguments)]
pub(super) fn sized<M>(
    theme: &Theme,
    key: &str,
    label: &str,
    kind: Kind,
    disabled: bool,
    height: f32,
    lead: Option<El>,
    on_press: impl IntoPressHandler<M>,
) -> El {
    let ink = match kind {
        Kind::Primary => theme.accent_fg,
        Kind::Secondary => theme.fg,
        Kind::Ghost => theme.muted,
    };
    let small = height < 40.0;
    let mut button = focusable(row(), theme)
        .key(key.to_owned())
        .min_h(height)
        .shrink_by(0.0)
        .px(if small { 10.0 } else { 16.0 })
        .gap(if small { 6.0 } else { 8.0 })
        .radius(8.0)
        .center()
        .role("button")
        .label(label.to_owned());
    button = match kind {
        Kind::Primary => button.fill(if disabled {
            theme.accent.alpha(0.5)
        } else {
            theme.accent
        }),
        Kind::Secondary => button.fill(theme.panel).border(1.0, theme.border),
        Kind::Ghost => button,
    };
    button = if disabled {
        let faded = button.disabled(true);
        if kind == Kind::Primary {
            faded
        } else {
            faded.opacity(0.4)
        }
    } else {
        match kind {
            Kind::Primary => button.hover_fill(theme.accent.alpha(0.9)),
            _ => button.hover_fill(theme.raised),
        }
        .on_press(on_press)
    };
    button.children(lead).child(
        text(label.to_owned())
            .font(theme.text(if small { 12.0 } else { 14.0 }, 500.0))
            .color(ink),
    )
}

pub(super) fn button<M>(
    theme: &Theme,
    key: &str,
    label: &str,
    kind: Kind,
    disabled: bool,
    on_press: impl IntoPressHandler<M>,
) -> El {
    sized(theme, key, label, kind, disabled, 44.0, None, on_press)
}

/// The mahcode mark, still (the web's glows and floats).
pub(super) fn logo(theme: &Theme) -> El {
    row()
        .size(26.0, 26.0)
        .shrink_by(0.0)
        .radius(7.0)
        .center()
        .fill(theme.raised)
        .border(1.0, theme.border)
        .role("img")
        .label("mahcode")
        .child(icons::view(&icons::CHEVRON_RIGHT, 14.0, theme.accent))
        .child(el().size(4.0, 11.0).radius(1.0).fill(theme.warn))
}

const RISE: &[Beat] = &[
    Beat::new(0.0).translate(0.0, 8.0),
    Beat::new(0.5).translate(0.0, 0.0),
];

/// The form comes up 8 px once; nothing moves under Reduce Motion.
pub(super) fn entrance(form: El, reduced_motion: bool) -> El {
    if reduced_motion {
        form
    } else {
        form.sequence(Sequence::new(RISE).release())
    }
}

/// A small line with a ring that turns while something is being looked up.
pub(super) fn busy_line(theme: &Theme, words: &str, reduced_motion: bool) -> El {
    row()
        .w_full()
        .gap(8.0)
        .center_y()
        .child(kit::spinner_ring(theme, 16.0, theme.accent, reduced_motion))
        .child(
            text(words.to_owned())
                .font(theme.text(14.0, 400.0))
                .color(theme.muted)
                .grow(1.0)
                .min_w(0.0)
                .wrap(),
        )
}

pub(super) fn load_error(theme: &Theme) -> El {
    col()
        .key("setup-load-error")
        .w_full()
        .gap(8.0)
        .items_start()
        .child(
            text("Couldn’t reach mahcode. Check the connection and try again.")
                .font(theme.text(14.0, 400.0))
                .color(theme.muted)
                .wrap()
                .w_full(),
        )
        .child(button(
            theme,
            "setup-retry",
            "Try again",
            Kind::Secondary,
            false,
            |s: &mut State| s.retry_setup(),
        ))
}

/// A short line in `tone`'s ink.
pub(super) fn note(theme: &Theme, tone: Tone, words: &str, size: f32) -> El {
    text(words.to_owned())
        .font(theme.text(size, 400.0))
        .color(theme.shades(tone).ink)
        .wrap()
        .w_full()
}

/// The theme with card markdown in the web's `text-xs leading-relaxed text-muted`.
pub(super) fn detail_theme(theme: &Theme) -> Theme {
    let mut small = theme.clone();
    let mut kit = theme.kit.clone();
    let scale = theme.font_scale;
    kit.ty.body = TextStyle::new(12.0 * scale, 400.0).lh((19.5 * scale).round());
    kit.c.text_base = theme.muted;
    small.card_markdown = MarkdownStyle::from_kit(&kit)
        .link(theme.accent)
        .paragraph_margin(0.0, 0.0);
    small
}
