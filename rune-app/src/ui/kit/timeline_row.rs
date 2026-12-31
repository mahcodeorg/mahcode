//! 28 px timeline-row primitive (`timeline/TimelineRow.tsx`): 16 px left icon slot, optional
//! badge, faint prefix, truncated title + subtitle, right-aligned meta, ↗ opener, ⌄ toggle,
//! and running/failed tones. On phones (`narrow`), the touch target is at least 40 px high
//! without changing how the 28 px visual row looks.

use rune::{Color, El, IntoPressHandler, col, el, row, text};

use super::motion::{Shimmer, shimmer};
use super::quiet_line::detail_rail;
use super::theme::{radius, size, space};
use super::{Theme, focusable, icons};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TimelineTone {
    #[default]
    Default,
    Running,
    Failed,
}

pub struct TimelineRow<'a> {
    pub key: &'a str,
    pub icon: El,
    pub badge: Option<El>,
    pub prefix: Option<&'a str>,
    pub title: &'a str,
    pub subtitle: Option<&'a str>,
    pub meta: Option<&'a str>,
    pub open_label: &'a str,
    pub open: bool,
    pub tone: TimelineTone,
    pub narrow: bool,
    pub reduced_motion: bool,
    pub aria_label: &'a str,
}

impl<'a> TimelineRow<'a> {
    pub fn build<M1, M2>(
        self,
        theme: &Theme,
        on_open: Option<impl IntoPressHandler<M1>>,
        on_toggle: Option<impl IntoPressHandler<M2>>,
        details: Option<El>,
    ) -> El {
        let has_open = on_open.is_some();
        let expandable = details.is_some() && on_toggle.is_some();
        let running = self.tone == TimelineTone::Running;
        let failed = self.tone == TimelineTone::Failed;

        let (border_color, bg_color) = if running {
            (theme.accent.alpha(0.25), theme.accent.alpha(0.04))
        } else if failed {
            (theme.danger.alpha(0.25), Color::TRANSPARENT)
        } else {
            (Color::TRANSPARENT, Color::TRANSPARENT)
        };

        let title_color = if failed { theme.danger } else { theme.chat_fg };

        let title_el = if running && !self.reduced_motion {
            shimmer(
                theme,
                Shimmer {
                    key: format!("{}-shimmer", self.key),
                    font: theme.text(size::SMALL, 600.0),
                    color: Some(theme.muted),
                    highlight: Some(theme.fg),
                    active: true,
                    reduced_motion: false,
                },
                self.title,
            )
        } else {
            text(self.title.to_owned())
                .font(theme.text(size::SMALL, 600.0))
                .color(title_color)
                .truncate()
        };
        let title_el = title_el.min_w(0.0);

        let mut label_row = row().grow(1.0).min_w(0.0).gap(8.0).center_y().child(
            row()
                .size(16.0, 16.0)
                .shrink_by(0.0)
                .center()
                .child(self.icon),
        );
        if let Some(badge) = self.badge {
            label_row = label_row.child(row().shrink_by(0.0).center().child(badge));
        }
        if let Some(prefix) = self.prefix {
            label_row = label_row.child(
                text(prefix.to_owned())
                    .font(theme.text(size::SMALL, 400.0))
                    .color(theme.faint)
                    .shrink_by(0.0),
            );
        }
        label_row = label_row.child(title_el);
        if let Some(sub) = self.subtitle.filter(|s| !s.is_empty()) {
            label_row = label_row.child(
                text(sub.to_owned())
                    .font(theme.text(size::TINY, 400.0))
                    .color(theme.muted)
                    .truncate()
                    .min_w(0.0)
                    .grow(1.0),
            );
        } else {
            label_row = label_row.child(el().grow(1.0));
        }

        let mut right_items: Vec<El> = Vec::new();
        let mut main_btn_open = None;
        let mut main_btn_toggle = None;

        match (on_open, on_toggle) {
            (Some(open_cb), Some(toggle_cb)) if expandable => {
                // Both opener (↗) and expander (⌄) are separate buttons.
                let open_btn = focusable(row(), theme)
                    .key(format!("{}-open", self.key))
                    .size(
                        if self.narrow { 32.0 } else { 20.0 },
                        if self.narrow { 36.0 } else { 20.0 },
                    )
                    .hit_slop_xy(0.0, if self.narrow { 2.0 } else { 0.0 })
                    .shrink_by(0.0)
                    .center()
                    .radius(radius::S)
                    .hover_fill(theme.raised)
                    .role("button")
                    .label(self.open_label.to_owned())
                    .help(self.open_label.to_owned())
                    .on_press(open_cb)
                    .child(icons::view(&icons::OPEN, 14.0, theme.faint));
                right_items.push(open_btn);
                if let Some(meta) = self.meta.filter(|m| !m.is_empty()) {
                    right_items.push(meta_el(theme, meta));
                }
                let chevron = if self.open {
                    &icons::CHEVRON_UP
                } else {
                    &icons::CHEVRON_DOWN
                };
                let toggle_btn = focusable(row(), theme)
                    .key(format!("{}-toggle", self.key))
                    .size(
                        if self.narrow { 32.0 } else { 20.0 },
                        if self.narrow { 36.0 } else { 20.0 },
                    )
                    .hit_slop_xy(0.0, if self.narrow { 2.0 } else { 0.0 })
                    .shrink_by(0.0)
                    .center()
                    .radius(radius::S)
                    .hover_fill(theme.raised)
                    .role("button")
                    .label(if self.open {
                        "Collapse details"
                    } else {
                        "Expand details"
                    })
                    .on_press(toggle_cb)
                    .child(icons::view(chevron, 14.0, theme.faint));
                right_items.push(toggle_btn);
            }
            (Some(open_cb), _) => {
                main_btn_open = Some(open_cb);
                if let Some(meta) = self.meta.filter(|m| !m.is_empty()) {
                    right_items.push(meta_el(theme, meta));
                }
                right_items.push(
                    row()
                        .size(20.0, 20.0)
                        .shrink_by(0.0)
                        .center()
                        .child(icons::view(&icons::OPEN, 14.0, theme.faint)),
                );
            }
            (None, Some(toggle_cb)) if expandable => {
                main_btn_toggle = Some(toggle_cb);
                if let Some(meta) = self.meta.filter(|m| !m.is_empty()) {
                    right_items.push(meta_el(theme, meta));
                }
                let chevron = if self.open {
                    &icons::CHEVRON_UP
                } else {
                    &icons::CHEVRON_DOWN
                };
                right_items.push(
                    row()
                        .size(20.0, 20.0)
                        .shrink_by(0.0)
                        .center()
                        .child(icons::view(chevron, 14.0, theme.faint)),
                );
            }
            _ => {
                if let Some(meta) = self.meta.filter(|m| !m.is_empty()) {
                    right_items.push(meta_el(theme, meta));
                }
            }
        }

        let pill = row()
            .w_full()
            .min_h(28.0)
            .px(space::S)
            .py(2.0)
            .gap(8.0)
            .center_y()
            .radius(radius::M)
            .fill(bg_color)
            .border(1.0, border_color)
            .child(label_row);
        let pill = right_items.into_iter().fold(pill, |p, item| p.child(item));

        let head = if let Some(open_cb) = main_btn_open {
            let mut btn = focusable(row(), theme)
                .key(self.key.to_owned())
                .w_full()
                .center_y()
                .radius(radius::M)
                .role("button")
                .label(self.aria_label.to_owned())
                .on_press(open_cb);
            if !running {
                btn = btn.hover_fill(theme.raised.alpha(0.6));
            }
            if self.narrow {
                btn = btn.min_h(40.0);
            }
            btn.child(pill)
        } else if let Some(toggle_cb) = main_btn_toggle {
            let mut btn = focusable(row(), theme)
                .key(self.key.to_owned())
                .w_full()
                .center_y()
                .radius(radius::M)
                .role("button")
                .label(self.aria_label.to_owned())
                .on_press(toggle_cb);
            if !running {
                btn = btn.hover_fill(theme.raised.alpha(0.6));
            }
            if self.narrow {
                btn = btn.min_h(40.0);
            }
            btn.child(pill)
        } else {
            let mut box_row = row().key(self.key.to_owned()).w_full().center_y();
            if self.narrow && has_open {
                box_row = box_row.min_h(40.0);
            }
            box_row.child(pill)
        };

        let shell = col().w_full().py(2.0).child(head);
        match (self.open, details) {
            (true, Some(body)) if expandable => shell.child(detail_rail(theme, body)),
            _ => shell,
        }
    }
}

fn meta_el(theme: &Theme, meta: &str) -> El {
    text(meta.to_owned())
        .font(theme.text(size::TINY, 400.0))
        .font_features([(*b"tnum", 1)])
        .color(theme.faint)
        .shrink_by(0.0)
}
