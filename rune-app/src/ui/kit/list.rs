//! The parts of a pick-from-a-list surface: rows, section titles and key hints.

use rune::{El, col, el, row, text};

use super::Theme;
use super::theme::{radius, size, space};

/// How one row of a list stands.
pub struct Row<'a> {
    pub key: &'a str,
    /// Under the keyboard or the pointer.
    pub active: bool,
    /// The current value.
    pub selected: bool,
    pub height: f32,
}

/// A pressable row; the caller fills it and gives it its handlers.
pub fn list_row(theme: &Theme, spec: Row<'_>) -> El {
    let fill = match (spec.selected, spec.active) {
        (true, true) => Some(theme.accent.alpha(0.20)),
        (true, false) => Some(theme.accent.alpha(0.12)),
        (false, true) => Some(theme.hover),
        (false, false) => None,
    };
    let mut view = row()
        .key(spec.key.to_owned())
        .w_full()
        .min_h(spec.height)
        .shrink_by(0.0)
        .px(space::M)
        .gap(space::M)
        .center_y()
        .radius(radius::M)
        .role("option")
        .cursor(rune::Cursor::Pointer);
    if let Some(fill) = fill {
        view = view.fill(fill);
    }
    if spec.selected {
        view = view.child(
            el().pin(Some(0.0), Some(space::S), None, Some(space::S))
                .w(2.0)
                .radius(1.0)
                .fill(theme.accent),
        );
    }
    view
}

/// An uppercase heading with a mark before it and a count at its end.
pub fn section_title(theme: &Theme, mark: Option<El>, label: &str, count: Option<&str>) -> El {
    let mut view = row()
        .w_full()
        .shrink_by(0.0)
        .px(space::M)
        .pt(space::M)
        .gap(space::S)
        .center_y()
        .children(mark)
        .child(
            text(label.to_uppercase())
                .font(theme.text(size::TINY, 700.0))
                .color(theme.faint)
                .grow(1.0)
                .truncate(),
        );
    if let Some(count) = count {
        view = view.child(
            text(count.to_owned())
                .font(theme.text(size::TINY, 400.0))
                .color(theme.faint),
        );
    }
    col().w_full().shrink_by(0.0).pb(space::XS).child(view)
}

/// A key cap and what the key does.
pub fn key_hint(theme: &Theme, keys: &str, label: &str) -> El {
    row()
        .gap(space::XS)
        .center_y()
        .child(
            row()
                .h(18.0)
                .px(space::XS)
                .center()
                .radius(radius::S)
                .border(1.0, theme.border)
                .child(
                    text(keys.to_owned())
                        .font(theme.text(size::TINY, 400.0))
                        .color(theme.muted),
                ),
        )
        .child(
            text(label.to_owned())
                .font(theme.text(size::TINY, 400.0))
                .color(theme.faint),
        )
}
