//! Session and worktree rows under a project card.

use rune::{Beat, Easing, El, IntoPressHandler, LoopSpec, Sequence, col, el, row, text};

use super::super::theme::{radius, size, space};
use super::super::{PULSE_DOT_SECS, Theme, focusable, icons, sweep};
use super::{GaugeTone, RingState, model_pill, selection_bar, state_ring};

/// Plain data for a [`session_row`].
pub struct SessionRowData<'a> {
    pub title: &'a str,
    pub state: RingState,
    /// What the daemon is doing to it, such as `Compacting`.
    pub note: Option<&'a str>,
    /// Context percent, or a dash.
    pub gauge: &'a str,
    pub gauge_tone: GaugeTone,
    pub model: Option<(&'a str, &'a str)>,
    pub ago: &'a str,
    pub pinned: bool,
    pub selected: bool,
    pub multi_selected: bool,
    pub menu_room: bool,
    pub reduced_motion: bool,
}

const WORKING_BAR_FRAMES: &[Beat] = &[
    Beat::new(0.0).opacity(0.35),
    Beat::new(PULSE_DOT_SECS * 0.5)
        .opacity(1.0)
        .easing(Easing::EASE_IN_OUT),
    Beat::new(PULSE_DOT_SECS)
        .opacity(0.35)
        .easing(Easing::EASE_IN_OUT),
];

/// Compact session row under a project card (`SESSIONS`).
pub fn session_row<M>(
    theme: &Theme,
    key: &str,
    data: SessionRowData<'_>,
    on_press: impl IntoPressHandler<M>,
) -> El {
    let unread = data.state == RingState::DoneUnread;
    let working = data.state == RingState::Working;
    let mut first = row().w_full().min_w(0.0).gap(space::S).center_y().child(
        text(data.title.to_owned())
            .font(theme.text(size::UI, if unread { 600.0 } else { 500.0 }))
            .color(if data.selected || unread {
                theme.fg
            } else {
                theme.chat_fg
            })
            .truncate()
            .grow(1.0)
            .min_w(0.0),
    );
    if let Some(note) = data.note {
        first = first.child(
            text(note.to_owned())
                .font(theme.text(size::TINY, 500.0))
                .color(theme.accent)
                .shrink_by(0.0),
        );
    }
    if data.pinned {
        first = first.child(icons::view(&icons::PIN, 10.0, theme.faint));
    }
    if data.menu_room {
        first = first.child(el().w(20.0).shrink_by(0.0));
    }
    let gauge_color = if data.gauge == "—" {
        theme.faint
    } else {
        match data.gauge_tone {
            GaugeTone::Ok => theme.muted,
            GaugeTone::Warn => theme.working,
            GaugeTone::Danger => theme.danger,
        }
    };
    let mut meta = row()
        .w_full()
        .min_w(0.0)
        .h(14.0)
        .gap(space::S)
        .center_y()
        .child(
            text(data.gauge.to_owned())
                .font(theme.text(size::TINY, 450.0))
                .font_features([(*b"tnum", 1)])
                .color(gauge_color)
                .shrink_by(0.0),
        );
    if let Some((label, family)) = data.model {
        meta = meta.child(model_pill(theme, label, family));
    }
    meta = meta.child(el().grow(1.0).min_w(0.0));
    if !data.ago.is_empty() {
        meta = meta.child(
            text(data.ago.to_owned())
                .font(theme.text(size::TINY, 450.0))
                .font_features([(*b"tnum", 1)])
                .color(theme.faint)
                .shrink_by(0.0),
        );
    }
    let words = col().grow(1.0).min_w(0.0).gap(2.0).child(first).child(meta);

    let inner = row()
        .w_full()
        .min_w(0.0)
        .px(space::S)
        .py(6.0)
        .gap(space::S)
        .center_y()
        .child(state_ring(theme, data.state))
        .child(words);
    let inner = if working {
        sweep(
            theme,
            super::super::Sweep::row(true, data.reduced_motion),
            None,
            inner,
        )
    } else {
        inner
    };

    let mut row_el = focusable(row(), theme)
        .key(key.to_owned())
        .w_full()
        .min_w(0.0)
        .radius(radius::M)
        .role("button")
        .label(data.title.to_owned())
        .on_press(on_press);
    row_el = row_el.child(inner.grow(1.0).min_w(0.0));
    if working {
        let mut bar = el().w(2.0).grow(0.6).radius(2.0).fill(theme.accent);
        if !data.selected && !data.reduced_motion {
            bar = bar.looping(LoopSpec::sequence(Sequence::new(WORKING_BAR_FRAMES)));
        }
        let rail = col()
            .pin(Some(0.0), Some(0.0), None, Some(0.0))
            .w(2.0)
            .child(el().grow(0.2).w_full())
            .child(bar)
            .child(el().grow(0.2).w_full());
        if data.multi_selected {
            row_el.fill(theme.unread.alpha(0.20)).child(rail)
        } else if data.selected {
            row_el.fill(theme.selected_wash).child(rail)
        } else {
            row_el.hover_fill(theme.hover).child(rail)
        }
    } else if data.multi_selected {
        row_el.fill(theme.unread.alpha(0.20))
    } else if data.selected {
        row_el
            .fill(theme.selected_wash)
            .child(selection_bar(theme, 22.0, 11.0))
    } else {
        row_el.hover_fill(theme.hover)
    }
}

/// Worktree row under a project card (`WORKTREES`).
pub fn worktree_row<M>(
    theme: &Theme,
    key: &str,
    name: &str,
    branch: Option<&str>,
    state: RingState,
    selected: bool,
    on_press: Option<impl IntoPressHandler<M>>,
) -> El {
    let mut words = col().grow(1.0).min_w(0.0).gap(1.0).child(
        text(name.to_owned())
            .font(theme.text(size::SMALL, 500.0))
            .color(if selected { theme.fg } else { theme.muted })
            .truncate()
            .w_full(),
    );
    if let Some(branch) = branch
        && !branch.is_empty()
        && branch != name
    {
        words = words.child(
            text(branch.to_owned())
                .font(theme.mono(size::MICRO))
                .color(theme.faint)
                .truncate()
                .w_full(),
        );
    }

    let mut line = row()
        .key(key.to_owned())
        .w_full()
        .min_w(0.0)
        .px(space::S)
        .py(4.0)
        .gap(space::S)
        .center_y()
        .radius(radius::M)
        .child(state_ring(theme, state))
        .child(words);
    if selected {
        line = line.fill(theme.selected_wash);
    }
    if let Some(on_press) = on_press {
        line = focusable(line, theme)
            .role("button")
            .label(name.to_owned())
            .hover_fill(theme.hover)
            .on_press(on_press);
    }
    line
}
