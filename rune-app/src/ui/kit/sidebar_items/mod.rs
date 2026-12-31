//! Reusable parts for the projects sidebar: project card, section heading, bot row,
//! session row, worktree row, model pill, context gauge and state ring.

mod bot_row;
mod project_card;
mod session_row;
mod workspace_line;

pub use bot_row::{BotNotice, BotRowData, bot_row};
pub use project_card::{GitSummary, HeaderFrame, ProjectCard, project_card};
pub use session_row::{SessionRowData, session_row, worktree_row};
pub use workspace_line::{WorkspaceLine, workspace_line};

use rune::{Color, El, IntoPressHandler, col, el, row, text};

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

/// The "+" at the right edge of a heading; `label` names it and is its tooltip.
pub fn add_button<M>(
    theme: &Theme,
    key: &str,
    label: &str,
    on_press: impl IntoPressHandler<M>,
) -> El {
    focusable(row(), theme)
        .key(key.to_owned())
        .size(24.0, 24.0)
        .shrink_by(0.0)
        .center()
        .radius(radius::S)
        .role("button")
        .label(label.to_owned())
        .help(label.to_owned())
        .hover_fill(theme.hover)
        .on_press(on_press)
        .child(icons::view(&icons::PLUS, 13.0, theme.faint))
}

/// A heading with its "+" at the right edge.
pub fn heading_with_add(heading: El, add: El) -> El {
    row()
        .w_full()
        .min_w(0.0)
        .center_y()
        .child(row().grow(1.0).min_w(0.0).child(heading))
        .child(add)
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

pub(super) fn ring_color(theme: &Theme, notice: BotNotice) -> Option<Color> {
    match notice {
        BotNotice::Unread => Some(theme.success.alpha(0.8)),
        BotNotice::Attention => Some(theme.warn.alpha(0.8)),
        BotNotice::Working | BotNotice::Compacting => Some(theme.accent),
        BotNotice::Waiting => Some(theme.accent.alpha(0.6)),
        BotNotice::None | BotNotice::Compacted => None,
    }
}

/// The accent mark on a selected row's left edge, `top` from the row's top.
pub(super) fn selection_bar(theme: &Theme, height: f32, top: f32) -> El {
    el().absolute(0.0, top)
        .w(3.0)
        .h(height)
        .radius(radius::PILL)
        .fill(theme.accent)
}
