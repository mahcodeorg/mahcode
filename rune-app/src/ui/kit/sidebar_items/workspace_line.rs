//! A workspace's own line in a flat list (`WorkspaceCard.tsx`, the section header): its state,
//! its name, and its branch on the same line, a pin and a note when it has them.

use rune::{El, IntoPressHandler, el, row, text};

use super::super::theme::{radius, size, space};
use super::super::{Theme, focusable, icons};
use super::project_card::git_line;
use super::{GitSummary, RingState, state_ring};

/// Plain data for a [`workspace_line`].
pub struct WorkspaceLine<'a> {
    pub key: &'a str,
    pub name: &'a str,
    pub git: Option<GitSummary<'a>>,
    pub state: RingState,
    pub selected: bool,
    pub pinned: bool,
    /// The note, when there is one; shown as a glyph that says it on hover.
    pub note: Option<&'a str>,
}

/// The room at the end of the line where the "⋯" button lies when it shows.
pub const MENU_ROOM: f32 = 20.0;

pub fn workspace_line<M>(
    theme: &Theme,
    line: WorkspaceLine<'_>,
    on_press: impl IntoPressHandler<M>,
) -> El {
    let WorkspaceLine {
        key,
        name,
        git,
        state,
        selected,
        pinned,
        note,
    } = line;
    let mut out = row()
        .key(key.to_owned())
        .w_full()
        .min_w(0.0)
        .px(space::S)
        .py(space::XS)
        .gap(6.0)
        .center_y()
        .radius(radius::S)
        .child(state_ring(theme, state))
        .child(
            text(name.to_owned())
                .font(theme.text(size::SMALL, 500.0))
                .color(theme.fg)
                .truncate()
                .min_w(0.0)
                .grow(1.0),
        );
    if let Some(git) = git
        && !git.branch.is_empty()
    {
        // A short branch is narrower than the line's floor: it ends where the long ones end.
        out = out.child(git_line(theme, &git, theme.muted).justify_end());
    }
    if pinned {
        out = out.child(
            icons::view(&icons::PIN, 11.0, theme.faint)
                .shrink_by(0.0)
                .help("Pinned".to_owned()),
        );
    }
    if let Some(note) = note {
        out = out.child(
            icons::view(&icons::STICKY_NOTE, 12.0, theme.faint)
                .shrink_by(0.0)
                .help(note.to_owned()),
        );
    }
    out = out.child(el().size(MENU_ROOM, MENU_ROOM).shrink_by(0.0));
    if selected {
        out = out.fill(theme.selected_wash);
    }
    focusable(out, theme)
        .role("button")
        .label(name.to_owned())
        .hover_fill(theme.hover)
        .on_press(on_press)
}
