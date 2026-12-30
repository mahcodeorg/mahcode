//! A quiet one-line tool row without a box, and the left-lined rail for its opened details.

use rune::{El, Icon, IntoPressHandler, col, el, row, text};

use super::theme::{radius, size, space};
use super::{Theme, focusable, icons, spinner_ring};

pub struct QuietLine<'a> {
    pub key: &'a str,
    pub icon: &'static Icon,
    pub verb: &'a str,
    pub target: &'a str,
    pub mono: bool,
    pub running: bool,
    pub failed: bool,
    /// Spoken status so running, failed and "no result" stay distinct for screen readers.
    pub status_label: &'a str,
    pub open: bool,
    pub reduced_motion: bool,
    /// A button after the line that shows while the line is hovered, such as "Copy command".
    pub action: Option<El>,
    /// Optional trailing element rendered before the chevron (e.g. a process chip).
    pub trailing: Option<El>,
    /// Extra spoken words for `trailing`, included in the row's accessible label.
    pub trailing_label: Option<&'a str>,
}

impl QuietLine<'_> {
    pub fn build<M>(
        self,
        theme: &Theme,
        on_press: impl IntoPressHandler<M>,
        details: Option<El>,
    ) -> El {
        let base_label = if self.target.is_empty() {
            format!("{} ({})", self.verb, self.status_label)
        } else {
            format!("{} {} ({})", self.verb, self.target, self.status_label)
        };
        let a11y_label = match self.trailing_label {
            Some(extra) if !extra.is_empty() => format!("{base_label}, {extra}"),
            _ => base_label,
        };
        let verb_color = if self.failed {
            theme.danger
        } else {
            theme.faint
        };
        let target_color = if self.failed { theme.danger } else { theme.fg };
        let glyph = if self.running {
            spinner_ring(theme, 14.0, theme.muted, self.reduced_motion)
        } else {
            icons::view(self.icon, 14.0, verb_color)
        };
        let mut head = focusable(row(), theme)
            .key(format!("line-{}", self.key))
            .grow(1.0)
            .min_w(0.0)
            .min_h(24.0)
            .px(4.0)
            .py(2.0)
            .gap(8.0)
            .radius(4.0)
            .center_y()
            .hover_group()
            .role("button")
            .label(a11y_label)
            .hover_fill(theme.raised.alpha(0.6))
            .on_press(on_press)
            .child(row().size(14.0, 14.0).shrink_by(0.0).center().child(glyph))
            .child(
                text(self.verb.to_owned())
                    .font(theme.text(size::UI, 400.0))
                    .color(verb_color)
                    .shrink_by(0.0),
            );
        if !self.target.is_empty() {
            let font = if self.mono {
                theme.mono(size::SMALL)
            } else {
                theme.text(size::UI, 400.0)
            };
            head = head.child(
                text(self.target.to_owned())
                    .font(font)
                    .color(target_color)
                    .min_w(0.0)
                    .truncate()
                    .grow(1.0),
            );
        } else {
            head = head.child(el().grow(1.0));
        }
        if self.failed {
            head = head.child(
                row()
                    .px(6.0)
                    .py(2.0)
                    .radius(radius::S)
                    .fill(theme.danger.alpha(0.15))
                    .shrink_by(0.0)
                    .child(
                        text("Failed")
                            .font(theme.text(size::MICRO, 500.0))
                            .color(theme.danger),
                    ),
            );
        }
        // Reveal the chevron via Rune's hover/focus group so hovering never rebuilds app state.
        let chevron_el = if self.open {
            icons::view(&icons::CHEVRON_DOWN, 14.0, theme.faint)
        } else {
            icons::view(&icons::CHEVRON_RIGHT, 14.0, theme.faint).group_opacity(0.0, 1.0)
        };
        let line_row = if self.action.is_some() || self.trailing.is_some() {
            // Keep interactive trailing chips as siblings so buttons never nest inside buttons.
            row()
                .w_full()
                .gap(4.0)
                .center_y()
                .hover_group()
                .child(head)
                .children(self.action)
                .children(self.trailing)
                .child(chevron_el)
        } else {
            head.child(chevron_el)
        };

        let shell = col().w_full().child(line_row);
        match details {
            Some(content) => shell.child(detail_rail(theme, content)),
            None => shell,
        }
    }
}

/// Indented detail column with the 2px left rail shared by tool steps and thinking.
pub fn detail_rail(theme: &Theme, content: El) -> El {
    col().w_full().pl(7.0).child(
        col()
            .w_full()
            .pl(16.0)
            .py(space::XS)
            .gap(space::M)
            .border_sides([0.0, 0.0, 0.0, 2.0], theme.border)
            .child(content),
    )
}
