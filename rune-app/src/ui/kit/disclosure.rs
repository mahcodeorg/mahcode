//! A one-line row that opens to show more, such as a tool call.

use rune::{Color, El, IntoPressHandler, col, row, text};

use super::theme::{radius, size, space};
use super::{Theme, dot, focusable, icons};

pub struct Disclosure<'a> {
    pub key: &'a str,
    /// The state dot and what it says aloud.
    pub mark: (Color, &'a str),
    pub title: &'a str,
    pub tag: &'a str,
    pub brief: &'a str,
    pub trailing: Option<String>,
    pub open: bool,
}

impl Disclosure<'_> {
    pub fn build<M>(
        self,
        theme: &Theme,
        on_press: impl IntoPressHandler<M>,
        details: Option<El>,
    ) -> El {
        let mut head = focusable(row(), theme)
            .key(format!("line-{}", self.key))
            .w_full()
            .h(32.0)
            .px(space::M)
            .gap(space::S)
            .center_y()
            .role("button")
            .label(format!("{} {}", self.title, self.brief))
            .hover_fill(theme.raised)
            .on_press(on_press)
            .child(dot(self.mark.0, 6.0).label(self.mark.1.to_owned()))
            .child(
                text(self.title.to_owned())
                    .font(theme.mono(size::SMALL))
                    .color(theme.fg)
                    .max_w(240.0)
                    .truncate(),
            );
        if !self.tag.is_empty() {
            head = head.child(
                text(self.tag.to_owned())
                    .font(theme.text(size::TINY, 500.0))
                    .color(theme.faint)
                    .max_w(120.0)
                    .truncate(),
            );
        }
        head = head.child(
            text(self.brief.to_owned())
                .font(theme.mono(size::SMALL))
                .color(theme.faint)
                .min_w(0.0)
                .truncate()
                .grow(1.0),
        );
        if let Some(trailing) = self.trailing {
            head = head.child(
                text(trailing)
                    .font(theme.text(size::TINY, 400.0))
                    .color(theme.faint),
            );
        }
        let chevron = if self.open {
            &icons::CHEVRON_DOWN
        } else {
            &icons::CHEVRON_RIGHT
        };
        let shell = col()
            .w_full()
            .radius(radius::M)
            .clip_rounded(radius::M)
            .fill(theme.panel)
            .border(1.0, theme.hairline)
            .child(head.child(icons::view(chevron, 12.0, theme.faint)));
        match details {
            Some(details) => shell.child(
                col()
                    .w_full()
                    .px(space::M)
                    .py(space::M)
                    .gap(space::M)
                    .border_sides([1.0, 0.0, 0.0, 0.0], theme.hairline)
                    .child(details),
            ),
            None => shell,
        }
    }
}

/// A labelled block of machine text.
pub fn code_block(theme: &Theme, label: &str, body: &str, color: Color) -> El {
    code_block_with(theme, label, body, color, None)
}

/// [`code_block`] with something at the right of its label, such as a button that shows while the
/// block is hovered.
pub fn code_block_with(
    theme: &Theme,
    label: &str,
    body: &str,
    color: Color,
    action: Option<El>,
) -> El {
    let title = text(label.to_owned())
        .font(theme.text(size::TINY, 600.0))
        .color(theme.faint);
    let head = match action {
        Some(action) => row()
            .w_full()
            .min_w(0.0)
            .gap(space::S)
            .center_y()
            .child(title.min_w(0.0).grow(1.0))
            .child(action),
        None => title,
    };
    col()
        .w_full()
        .gap(space::XS)
        .hover_group()
        .child(head)
        .child(
            text(body.to_owned())
                .font(theme.mono(size::SMALL))
                .color(color)
                .wrap()
                .selectable(true)
                .selection_color(theme.selection),
        )
}
