//! Reusable parts for the projects sidebar: project card, section heading, bot row,
//! session row, worktree row, model pill, context gauge and state ring.

use rune::{
    Beat, Color, Easing, El, IntoPressHandler, LoopSpec, Sequence, Spring, col, el, row, text,
};

use super::theme::{radius, size, space};
use super::{Theme, avatar, focusable, icons};

/// Small uppercase letter-spaced faint heading (`BOTS`, `SESSIONS`, `WORKTREES`).
pub fn section_heading(theme: &Theme, label: &str) -> El {
    let spaced = label.to_uppercase();
    row().w_full().h(24.0).px(space::S).center_y().child(
        text(spaced)
            .font(theme.text(size::MICRO, 650.0))
            .color(theme.faint.alpha(0.85)),
    )
}

/// A heading that folds its section.
pub fn fold_heading<M>(
    theme: &Theme,
    key: &str,
    label: &str,
    open: bool,
    on_toggle: impl IntoPressHandler<M>,
) -> El {
    let chevron = if open {
        &icons::CHEVRON_DOWN
    } else {
        &icons::CHEVRON_RIGHT
    };
    let button = focusable(row(), theme)
        .key(key.to_owned())
        .h(24.0)
        .px(space::S)
        .gap(space::XS)
        .center_y()
        .radius(radius::M)
        .role("button")
        .label(format!("{} {label}", if open { "Fold" } else { "Unfold" }))
        .hover_fill(theme.hover)
        .on_press(on_toggle)
        .child(
            text(label.to_uppercase())
                .font(theme.text(size::MICRO, 650.0))
                .color(theme.faint.alpha(0.85)),
        )
        .child(icons::view(chevron, 11.0, theme.faint));
    // Only the words are pressed, not the whole line.
    row().w_full().child(button)
}

/// Faces side by side, for a folded Bots section.
pub fn face_strip(key: &str, faces: impl Iterator<Item = El>) -> El {
    row()
        .key(format!("{key}-faces"))
        .w_full()
        .min_w(0.0)
        .flex_wrap()
        .gap(space::S)
        .px(space::S)
        .py(space::XS)
        .children(faces)
}

/// One bot as a face only, ringed like its row.
pub fn face_button<M>(
    theme: &Theme,
    key: &str,
    face: avatar::Face<'_>,
    notice: BotNotice,
    selected: bool,
    on_press: impl IntoPressHandler<M>,
) -> El {
    let ring = if selected {
        Some(theme.accent)
    } else {
        ring_color(theme, notice)
    };
    let name = face.name.to_owned();
    let mut button = focusable(row(), theme)
        .key(key.to_owned())
        .size(34.0, 34.0)
        .shrink_by(0.0)
        .center()
        .radius(11.0)
        .role("button")
        .label(name.clone())
        .help(name)
        .hover_fill(theme.hover)
        .hover_group()
        .on_press(on_press)
        .child(avatar::view(face, 28.0, theme));
    if let Some(color) = ring {
        button = button.border(1.8, color);
    }
    match notice {
        BotNotice::Compacting => avatar::ring(
            theme,
            avatar::Ring::Compacting,
            format!("{key}-ring"),
            11.0,
            button,
        ),
        BotNotice::Attention => avatar::ring(
            theme,
            avatar::Ring::Attention,
            format!("{key}-ring"),
            11.0,
            button,
        ),
        BotNotice::Unread => avatar::ring(
            theme,
            avatar::Ring::Unread,
            format!("{key}-ring"),
            11.0,
            button,
        ),
        _ => button,
    }
}

/// What an open card with nothing in it says.
pub fn empty_line(theme: &Theme, words: &str) -> El {
    row().w_full().h(24.0).px(space::S).center_y().child(
        text(words.to_owned())
            .font(theme.text(size::TINY, 450.0))
            .color(theme.faint),
    )
}

/// Rows set in under the row they belong to.
pub fn indented(rows: impl IntoIterator<Item = El>) -> El {
    col()
        .w_full()
        .min_w(0.0)
        .pl(space::L)
        .gap(space::HAIR)
        .children(rows)
}

/// "Show 4 more" and "Show less" under a session list.
pub fn more_row<M>(
    theme: &Theme,
    key: &str,
    label: &str,
    on_press: impl IntoPressHandler<M>,
) -> El {
    focusable(row(), theme)
        .key(key.to_owned())
        .w_full()
        .h(24.0)
        .pl(27.0)
        .center_y()
        .radius(radius::M)
        .role("button")
        .label(label.to_owned())
        .hover_fill(theme.hover)
        .on_press(on_press)
        .child(
            text(label.to_owned())
                .font(theme.text(size::TINY, 500.0))
                .color(theme.muted),
        )
}

/// Colour level for the short context gauge.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GaugeTone {
    Ok,
    Warn,
    Danger,
}

/// Short thin context bar (`36×4`) plus percent text.
pub fn context_gauge(theme: &Theme, ratio: Option<f32>, label: &str, tone: GaugeTone) -> El {
    let fill_color = match tone {
        GaugeTone::Ok => theme.accent,
        GaugeTone::Warn => theme.warn,
        GaugeTone::Danger => theme.danger,
    };
    let text_color = match tone {
        GaugeTone::Ok => theme.muted,
        GaugeTone::Warn => theme.working,
        GaugeTone::Danger => theme.danger,
    };
    let bar = row()
        .w(36.0)
        .h(4.0)
        .shrink_by(0.0)
        .radius(radius::PILL)
        .fill(theme.fg.alpha(0.10))
        .children(ratio.map(|r| {
            el().h(4.0)
                .w_frac(r.clamp(0.04, 1.0))
                .radius(radius::PILL)
                .fill(fill_color)
        }));
    row()
        .shrink_by(0.0)
        .gap(space::XS)
        .center_y()
        .child(bar)
        .child(
            text(label.to_owned())
                .font(theme.text(size::TINY, 500.0))
                .font_features([(*b"tnum", 1)])
                .color(text_color)
                .shrink_by(0.0),
        )
}

/// Coloured rounded pill for a model name (`opus`, `gemini 4 neon`, etc.).
pub fn model_pill(theme: &Theme, label: &str, family: &str) -> El {
    let ink = theme.model_color(family);
    row()
        .h(16.0)
        .px(6.0)
        .shrink_by(0.0)
        .radius(radius::PILL)
        .center_y()
        .fill(ink.alpha(0.14))
        .child(
            text(label.to_owned())
                .font(theme.text(size::MICRO, 550.0))
                .color(ink)
                .truncate(),
        )
}

/// Visual state for a session or worktree ring.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RingState {
    NeedsYou,
    Working,
    Failed,
    DoneUnread,
    Done,
    Idle,
}

/// Small 11px state ring for session and worktree rows.
pub fn state_ring(theme: &Theme, state: RingState) -> El {
    let side = 11.0;
    match state {
        RingState::Idle => el()
            .size(side, side)
            .shrink_by(0.0)
            .radius(side / 2.0)
            .border(1.4, theme.faint.alpha(0.65)),
        RingState::Done => el()
            .size(side, side)
            .shrink_by(0.0)
            .radius(side / 2.0)
            .border(1.6, theme.muted.alpha(0.8)),
        RingState::DoneUnread => row()
            .size(side, side)
            .shrink_by(0.0)
            .radius(side / 2.0)
            .center()
            .border(1.6, theme.success)
            .child(el().size(5.0, 5.0).radius(2.5).fill(theme.success)),
        RingState::Working => row()
            .size(side, side)
            .shrink_by(0.0)
            .radius(side / 2.0)
            .center()
            .border(1.8, theme.accent.alpha(0.35))
            .child(el().size(5.0, 5.0).radius(2.5).fill(theme.accent)),
        RingState::Failed => row()
            .size(side, side)
            .shrink_by(0.0)
            .radius(side / 2.0)
            .center()
            .border(1.6, theme.danger)
            .child(el().size(4.5, 4.5).radius(2.25).fill(theme.danger)),
        RingState::NeedsYou => row()
            .size(side, side)
            .shrink_by(0.0)
            .radius(side / 2.0)
            .center()
            .border(1.8, theme.attention)
            .child(el().size(5.0, 5.0).radius(2.5).fill(theme.attention)),
    }
}

/// Optional notice badge and avatar ring on a bot row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BotNotice {
    None,
    Unread,
    Attention,
    Compacting,
    Compacted,
    Working,
    Waiting,
}

/// Plain data for a [`bot_row`].
pub struct BotRowData<'a> {
    pub face: avatar::Face<'a>,
    pub name: &'a str,
    /// Project name chip shown beside the bot's name in flat cross-project views.
    pub project: Option<&'a str>,
    pub status: Option<(&'a str, Color)>,
    pub role: Option<&'a str>,
    pub gauge_ratio: Option<f32>,
    pub gauge_label: &'a str,
    pub gauge_tone: GaugeTone,
    pub model: Option<(&'a str, &'a str)>,
    pub counts: &'a str,
    pub ago: &'a str,
    pub notice: BotNotice,
    pub selected: bool,
    /// Keeps the end of the name line clear for the row's menu button.
    pub menu_room: bool,
    /// Keeps the end of the last line clear for the managed sessions toggle button.
    pub sessions_room: bool,
}

fn ring_color(theme: &Theme, notice: BotNotice) -> Option<Color> {
    match notice {
        BotNotice::Unread => Some(theme.success.alpha(0.8)),
        BotNotice::Attention => Some(theme.warn.alpha(0.8)),
        BotNotice::Working | BotNotice::Compacting => Some(theme.accent),
        BotNotice::Waiting => Some(theme.accent.alpha(0.6)),
        BotNotice::None | BotNotice::Compacted => None,
    }
}

/// Trailing round notice badge (`!` for a new reply, `?` for a question, an icon once
/// compacted).
fn notice_badge(theme: &Theme, notice: BotNotice) -> Option<El> {
    match notice {
        BotNotice::Unread => Some(
            row()
                .size(28.0, 28.0)
                .shrink_by(0.0)
                .radius(radius::PILL)
                .center()
                .fill(theme.success.alpha(0.15))
                .border(1.0, theme.success.alpha(0.45))
                .child(text("!").font(theme.text(16.0, 800.0)).color(theme.success)),
        ),
        BotNotice::Attention => Some(
            row()
                .size(28.0, 28.0)
                .shrink_by(0.0)
                .radius(radius::PILL)
                .center()
                .fill(theme.warn.alpha(0.15))
                .border(1.0, theme.warn.alpha(0.45))
                .child(text("?").font(theme.text(16.0, 800.0)).color(theme.warn)),
        ),
        BotNotice::Compacted => Some(
            row()
                .size(20.0, 20.0)
                .shrink_by(0.0)
                .radius(radius::PILL)
                .center()
                .fill(theme.accent.alpha(0.10))
                .border(1.0, theme.accent.alpha(0.30))
                .child(icons::view(&icons::COMPACT, 12.0, theme.accent.alpha(0.85))),
        ),
        _ => None,
    }
}

/// One bot row matching the web sidebar's density and hierarchy.
pub fn bot_row<M>(
    theme: &Theme,
    key: &str,
    data: BotRowData<'_>,
    on_press: impl IntoPressHandler<M>,
) -> El {
    let outer_radius = (52.0_f32 * 0.23).round();
    let mut avatar_box = match data.notice {
        BotNotice::Working => avatar::snake(
            theme,
            avatar::Snake::Working,
            format!("{key}-avatar"),
            outer_radius,
            avatar::tile(data.face, 48.0, (0.0, Color::TRANSPARENT), theme),
        ),
        BotNotice::Waiting => avatar::snake(
            theme,
            avatar::Snake::Waiting,
            format!("{key}-avatar"),
            outer_radius,
            avatar::tile(data.face, 48.0, (0.0, Color::TRANSPARENT), theme),
        ),
        _ => {
            let ring_color = ring_color(theme, data.notice);
            let border = match ring_color {
                Some(c) => (2.0, c),
                None => (1.0, theme.border.alpha(0.6)),
            };
            avatar::tile(data.face, 52.0, border, theme).key(format!("{key}-avatar"))
        }
    };
    if let Some(kind) = match data.notice {
        BotNotice::Compacting => Some(avatar::Ring::Compacting),
        BotNotice::Attention => Some(avatar::Ring::Attention),
        BotNotice::Unread => Some(avatar::Ring::Unread),
        _ => None,
    } {
        avatar_box = avatar::ring(
            theme,
            kind,
            format!("{key}-avatar-ring"),
            outer_radius,
            avatar_box,
        );
    }

    let mut names = row().grow(1.0).min_w(0.0).gap(6.0).center_y().child(
        text(data.name.to_owned())
            .key(format!("{key}-name"))
            .font(theme.text(13.0, 600.0))
            .color(theme.fg)
            .truncate()
            .min_w(0.0),
    );
    if let Some(project) = data.project {
        names = names.child(
            row()
                .key(format!("{key}-project"))
                .max_w(96.0)
                .shrink_by(0.0)
                .radius(4.0)
                .px(6.0)
                .py(1.0)
                .fill(theme.fg.alpha(0.06))
                .child(
                    text(project.to_owned())
                        .font(theme.text(10.0, 500.0))
                        .color(theme.muted.alpha(0.8))
                        .truncate()
                        .min_w(0.0),
                ),
        );
    }

    let badge = notice_badge(theme, data.notice);

    let mut line1 = row()
        .w_full()
        .min_w(0.0)
        .h(18.0)
        .gap(space::S)
        .center_y()
        .child(names);
    if let Some((status_label, status_color)) = data.status {
        line1 = line1.child(
            text(status_label.to_owned())
                .key(format!("{key}-status"))
                .font(theme.text(size::TINY, 550.0))
                .color(status_color)
                .shrink_by(0.0),
        );
    }
    if data.menu_room && badge.is_none() {
        line1 = line1.child(el().w(16.0).shrink_by(0.0));
    }

    // What does not fit wraps onto a clipped second line, so it goes whole rather than cut.
    let mut facts = row()
        .grow(1.0)
        .min_w(0.0)
        .h(16.0)
        .flex_wrap()
        .gap(5.0)
        .center_y()
        .clip_rounded(0.0)
        .child(context_gauge(
            theme,
            data.gauge_ratio,
            data.gauge_label,
            data.gauge_tone,
        ));
    if let Some((model_label, family)) = data.model {
        facts = facts.child(model_pill(theme, model_label, family));
    }
    if !data.counts.is_empty() {
        facts = facts.child(
            text(data.counts.to_owned())
                .font(theme.text(size::TINY, 450.0))
                .color(theme.faint)
                .shrink_by(0.0),
        );
    }
    let mut line3 = row()
        .key(format!("{key}-facts"))
        .w_full()
        .min_w(0.0)
        .mt(2.0)
        .h(16.0)
        .gap(5.0)
        .center_y()
        .child(facts);
    if !data.ago.is_empty() {
        line3 = line3.child(
            text(data.ago.to_owned())
                .font(theme.text(size::TINY, 450.0))
                .font_features([(*b"tnum", 1)])
                .color(theme.faint)
                .shrink_by(0.0),
        );
    }
    if data.sessions_room && badge.is_none() {
        line3 = line3.child(el().w(34.0).shrink_by(0.0));
    }

    let mut bottom_left = col().w_full().min_w(0.0);
    if let Some(role) = data.role
        && !role.is_empty()
    {
        bottom_left = bottom_left.child(
            row().w_full().min_w(0.0).h(16.0).center_y().child(
                text(role.to_owned())
                    .font(theme.text(size::SMALL, 400.0))
                    .color(theme.muted)
                    .truncate()
                    .w_full(),
            ),
        );
    }
    bottom_left = bottom_left.child(line3);

    let middle = col()
        .key(format!("{key}-text"))
        .grow(1.0)
        .min_w(0.0)
        .child(line1)
        .child(bottom_left);

    let mut body = row()
        .w_full()
        .min_w(0.0)
        .px(space::S)
        .py(6.0)
        .gap(10.0)
        .center_y()
        .child(avatar_box)
        .child(middle);
    // The badge is a column at the end of the whole row, over its full height.
    if let Some(badge) = badge {
        body = body.child(badge.key(format!("{key}-badge")));
        // The menu or sessions toggle button is pinned over the row's end, so the badge makes room.
        if data.sessions_room {
            body = body.child(el().w(34.0).shrink_by(0.0));
        } else if data.menu_room {
            body = body.child(el().w(16.0).shrink_by(0.0));
        }
    }

    let mut card = focusable(row(), theme)
        .hover_group()
        .key(key.to_owned())
        .w_full()
        .min_w(0.0)
        .radius(8.0)
        .role("button")
        .label(data.name.to_owned())
        .on_press(on_press);
    card = card.child(body.grow(1.0).min_w(0.0));
    if data.selected {
        card.fill(theme.accent.alpha(0.12))
            .child(selection_bar(theme, 41.0, 11.5))
    } else {
        card.hover_fill(theme.hover)
    }
}

/// The accent mark on a selected row's left edge, `top` from the row's top.
fn selection_bar(theme: &Theme, height: f32, top: f32) -> El {
    el().absolute(0.0, top)
        .w(3.0)
        .h(height)
        .radius(radius::PILL)
        .fill(theme.accent)
}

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
    pub reduced_motion: bool,
}

const WORKING_BAR_FRAMES: &[Beat] = &[
    Beat::new(0.0).opacity(0.35),
    Beat::new(super::PULSE_DOT_SECS * 0.5)
        .opacity(1.0)
        .easing(Easing::EASE_IN_OUT),
    Beat::new(super::PULSE_DOT_SECS)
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
        super::sweep(
            theme,
            super::Sweep::row(true, data.reduced_motion),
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
        if data.selected {
            row_el.fill(theme.selected_wash).child(rail)
        } else {
            row_el.hover_fill(theme.hover).child(rail)
        }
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

/// Git summary shown beside a project name (`WorkspaceGitSummary`).
#[derive(Clone, Copy, Debug, Default)]
pub struct GitSummary<'a> {
    pub branch: &'a str,
    pub ahead: u32,
    pub behind: u32,
    pub insertions: u32,
    pub deletions: u32,
}

/// Plain data for a [`project_card`].
pub struct ProjectCard<'a> {
    pub key: &'a str,
    pub title: &'a str,
    pub count: usize,
    pub git: Option<GitSummary<'a>>,
    /// Shown on a folded card while something inside wants a look.
    pub mark: Option<RingState>,
    pub open: bool,
}

/// Rounded project card with animated fold chevron, name, faint count, and optional git branch.
pub fn project_card<M>(
    theme: &Theme,
    card: ProjectCard<'_>,
    on_toggle: impl IntoPressHandler<M>,
    body: El,
) -> El {
    let ProjectCard {
        key,
        title,
        count,
        git,
        mark,
        open,
    } = card;
    let chevron = if open {
        &icons::CHEVRON_DOWN
    } else {
        &icons::CHEVRON_RIGHT
    };
    let mut header = focusable(row(), theme)
        .key(format!("{key}-head"))
        .w_full()
        .min_w(0.0)
        .h(32.0)
        .px(space::S)
        .gap(6.0)
        .center_y()
        .radius(radius::L)
        .role("button")
        .label(format!("{} {title}", if open { "Fold" } else { "Unfold" }))
        .hover_fill(theme.hover)
        .on_press(on_toggle)
        .child(icons::view(chevron, 12.0, theme.faint))
        .child(
            text(title.to_owned())
                .font(theme.text(size::UI, 600.0))
                .color(if open { theme.fg } else { theme.muted })
                .truncate()
                .min_w(0.0),
        )
        .child(
            text(count.to_string())
                .font(theme.text(size::TINY, 450.0))
                .font_features([(*b"tnum", 1)])
                .color(theme.faint)
                .shrink_by(0.0),
        );
    if let Some(git) = git
        && !git.branch.is_empty()
    {
        // The branch gives way before the name does, but stays readable.
        let mut git_row = row()
            .min_w(48.0)
            .shrink_by(4.0)
            .gap(4.0)
            .center_y()
            .child(icons::view(&icons::GIT_BRANCH, 11.0, theme.faint))
            .child(
                text(git.branch.to_owned())
                    .font(theme.mono(size::TINY))
                    .color(theme.faint)
                    .truncate(),
            );
        if git.ahead > 0 {
            git_row = git_row.child(
                text(format!("↑{}", git.ahead))
                    .font(theme.mono(size::TINY))
                    .color(theme.faint)
                    .shrink_by(0.0),
            );
        }
        if git.behind > 0 {
            git_row = git_row.child(
                text(format!("↓{}", git.behind))
                    .font(theme.mono(size::TINY))
                    .color(theme.faint)
                    .shrink_by(0.0),
            );
        }
        if git.insertions > 0 || git.deletions > 0 {
            git_row = git_row.child(
                row()
                    .shrink_by(0.0)
                    .center_y()
                    .child(
                        text(format!("+{}", git.insertions))
                            .font(theme.mono(size::TINY))
                            .color(theme.success),
                    )
                    .child(text("/").font(theme.mono(size::TINY)).color(theme.faint))
                    .child(
                        text(format!("−{}", git.deletions))
                            .font(theme.mono(size::TINY))
                            .color(theme.danger),
                    ),
            );
        }
        header = header.child(git_row);
    }

    if let Some(mark) = mark {
        header = header
            .child(el().grow(1.0).min_w(0.0))
            .child(state_ring(theme, mark));
    }

    let mut inner = col()
        .w_full()
        .min_w(0.0)
        .px(space::HAIR)
        .pb(space::S)
        .gap(space::HAIR)
        .child(
            el().w_full()
                .h(1.0)
                .mb(space::XS)
                .fill(theme.sidebar_card_border),
        )
        .child(body);
    if !open {
        inner = inner.inert();
    }

    col()
        .key(key.to_owned())
        .w_full()
        .min_w(0.0)
        .shrink_by(0.0)
        .radius(radius::L)
        .fill(theme.sidebar_card)
        .border(1.0, theme.sidebar_card_border)
        // The header's hover fill stays inside the border.
        .px(1.0)
        .py(1.0)
        .child(header)
        .child(
            col()
                .key(format!("{key}-body"))
                .w_full()
                .min_w(0.0)
                .animated_height_auto(open, Spring::SMOOTH)
                .child(inner),
        )
}
