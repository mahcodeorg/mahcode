//! A card that folds: a header that says what it holds, and a body whose height springs open
//! and shut (Rune snaps it under Reduce Motion).

use rune::{Color, El, Icon, IntoPressHandler, Spring, col, el, row, text};

use super::theme::{radius, size, space};
use super::{Theme, Tone, focusable, icons};

/// What a section's header says.
pub struct Head<'a> {
    pub icon: &'static Icon,
    pub title: &'a str,
    /// A small counter beside the title.
    pub count: Option<(String, Tone)>,
    /// A few words at the right, shown folded or not.
    pub note: Option<(String, Color)>,
    /// A line under the header, for a note too long to sit beside the title.
    pub summary: Option<(String, Color)>,
}

/// A raised card on the panel.
pub fn card(theme: &Theme) -> El {
    col()
        .w_full()
        .shrink_by(0.0)
        .radius(radius::L)
        .fill(theme.canvas)
        .border(1.0, theme.hairline)
}

/// The thin line between two sections of one card.
pub fn rule(theme: &Theme) -> El {
    el().w_full()
        .h(1.0)
        .shrink_by(0.0)
        .fill(theme.border.alpha(0.6))
}

/// `key` names the card; its header button is `<key>-head` and its body `<key>-body`. `action`
/// sits in the header beside the fold button.
pub fn section<M>(
    theme: &Theme,
    key: &str,
    head: Head<'_>,
    action: Option<El>,
    open: bool,
    on_toggle: impl IntoPressHandler<M>,
    body: El,
) -> El {
    let mut title = focusable(row(), theme)
        .key(format!("{key}-head"))
        .grow(1.0)
        .min_w(0.0)
        .h(34.0)
        .pl(space::XS)
        .pr(space::S)
        .gap(space::S)
        .center_y()
        .radius(radius::L)
        .role("button")
        .label(format!(
            "{} {}",
            if open { "Fold" } else { "Unfold" },
            head.title
        ))
        .on_press(on_toggle)
        .child(icons::view(head.icon, 14.0, theme.muted))
        .child(
            text(head.title.to_uppercase())
                .font(theme.text(size::TINY, 650.0))
                .color(theme.muted)
                .shrink_by(0.0),
        );
    if let Some((count, tone)) = head.count {
        title = title.child(count_pill(theme, tone, &count));
    }
    let mut note = row().grow(1.0).min_w(0.0).justify_end();
    if let Some((words, color)) = head.note {
        note = note.child(
            text(words)
                .font(theme.text(size::TINY, 500.0))
                .color(color)
                .truncate(),
        );
    }
    let chevron = if open {
        &icons::CHEVRON_DOWN
    } else {
        &icons::CHEVRON_RIGHT
    };
    title = title
        .child(note)
        .child(icons::view(chevron, 13.0, theme.faint));
    let mut header = row().w_full().center_y().child(title);
    if let Some(action) = action {
        header = header.child(row().pr(space::S).shrink_by(0.0).child(action));
    }
    let mut inner = col()
        .w_full()
        .px(space::XS)
        .pb(space::S)
        .gap(space::XS)
        .child(body);
    // Folded content stays mounted for the animation, out of reach of the pointer and keyboard.
    if !open {
        inner = inner.inert();
    }
    let summary = head.summary.map(|(words, color)| {
        text(words)
            .font(theme.text(size::TINY, 500.0))
            .color(color)
            .wrap()
            .w_full()
            .px(space::XS)
            .pb(space::S)
    });
    col()
        .w_full()
        .shrink_by(0.0)
        .key(key.to_owned())
        .child(header)
        .children(summary)
        .child(
            col()
                .key(format!("{key}-body"))
                .w_full()
                .animated_height_auto(open, Spring::SMOOTH)
                .child(inner),
        )
}

/// A round counter.
pub fn count_pill(theme: &Theme, tone: Tone, label: &str) -> El {
    let shades = theme.shades(tone);
    row()
        .h(18.0)
        .min_w(18.0)
        .px(space::XS + 2.0)
        .shrink_by(0.0)
        .radius(radius::PILL)
        .center()
        .fill(shades.pill)
        .border(1.0, shades.pill_border)
        .child(
            text(label.to_owned())
                .font(theme.text(size::TINY, 600.0))
                .color(shades.ink),
        )
}
