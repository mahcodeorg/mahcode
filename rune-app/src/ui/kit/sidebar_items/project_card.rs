//! Collapsible project card for the sidebar.

use rune::{El, IntoPressHandler, Spring, col, el, row, text};

use super::super::theme::{radius, size, space};
use super::super::{Theme, focusable, icons};
use super::{RingState, state_ring};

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
    /// A button at the header's right edge.
    pub add: Option<El>,
    /// Lays out the header with its "+" instead, to put more buttons on it.
    pub frame: Option<HeaderFrame<'a>>,
}

/// Takes the header and the "+".
pub type HeaderFrame<'a> = Box<dyn FnOnce(El, El) -> El + 'a>;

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
        add,
        frame,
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
        .child(match (add, frame) {
            (Some(add), Some(frame)) => frame(header, add),
            (Some(add), None) => super::heading_with_add(header, add),
            (None, _) => header,
        })
        .child(
            col()
                .key(format!("{key}-body"))
                .w_full()
                .min_w(0.0)
                .animated_height_auto(open, Spring::SMOOTH)
                .child(inner),
        )
}
