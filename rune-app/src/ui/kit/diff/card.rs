//! Collapsible diff card matching `frontend/src/components/session/tools/DiffToolCard.tsx`.

use std::f32::consts::FRAC_PI_2;
use std::sync::Arc;

use rune::{El, IntoPressHandler, Spring, Tx, col, el, row, text};

use crate::model::diff::{DiffStats, DiffVerb, FileStatus, short_path};

use super::super::theme::{radius, size, space};
use super::super::{Theme, dot, focusable, icons};
use super::prepare::PreparedFileDiff;
use super::view::{DIFF_PREVIEW_ROWS, DiffViewProps, ROW_HEIGHT, diff_view};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DiffCardStatus {
    Running,
    Done,
    Failed,
    NoResult,
}

#[derive(Clone)]
pub struct DiffCardData {
    pub key: String,
    pub verb: DiffVerb,
    pub status: DiffCardStatus,
    pub replace_all: bool,
    pub stats: DiffStats,
    pub files: Vec<Arc<PreparedFileDiff>>,
    /// Shown in the header while `files` is still being prepared in the background.
    pub hint_path: Option<String>,
    pub output: Option<String>,
    pub raw_args: String,
}

/// `+12 −3` stats badge with green/red colours and screen-reader label.
pub fn diff_stats_badge(theme: &Theme, stats: DiffStats) -> El {
    let label = format!("{} added, {} removed", stats.added, stats.removed);
    row()
        .shrink_by(0.0)
        .gap(space::XS)
        .center_y()
        .label(label)
        .child(
            text(format!("+{}", stats.added))
                .font(theme.mono(size::SMALL))
                .color(theme.success),
        )
        .child(
            text(format!("−{}", stats.removed))
                .font(theme.mono(size::SMALL))
                .color(theme.danger),
        )
}

fn verb_label(verb: DiffVerb) -> &'static str {
    match verb {
        DiffVerb::Edit => "Edit",
        DiffVerb::Write => "Write",
        DiffVerb::Patch => "Patch",
    }
}

fn verb_icon(verb: DiffVerb) -> &'static rune::Icon {
    match verb {
        DiffVerb::Edit => &icons::PENCIL,
        DiffVerb::Write => &icons::FILE_PLUS,
        DiffVerb::Patch => &icons::FILE_DIFF,
    }
}

fn status_badge_label(status: FileStatus) -> Option<&'static str> {
    match status {
        FileStatus::Added => Some("new"),
        FileStatus::Deleted => Some("deleted"),
        FileStatus::Renamed => Some("renamed"),
        FileStatus::Modified => None,
    }
}

fn status_icon(theme: &Theme, status: DiffCardStatus) -> El {
    match status {
        DiffCardStatus::Running => dot(theme.working, 6.0).label("Running"),
        DiffCardStatus::Done => icons::view(&icons::TICK, 14.0, theme.success),
        DiffCardStatus::Failed => icons::view(&icons::CLOSE, 14.0, theme.danger),
        DiffCardStatus::NoResult => dot(theme.faint, 6.0).label("No result"),
    }
}

pub struct DiffCardView<'a> {
    pub data: &'a DiffCardData,
    pub open: bool,
    /// True while a fold/unfold animation is in flight so content stays mounted during close
    /// and the chevron rotates. When false at rest, closed cards build only the header and
    /// open/closed chevrons draw untransformed icons for fast scroll-only frames.
    pub animating: bool,
    pub raw_open: bool,
    pub show_all_files: &'a [bool],
    pub touch: bool,
    /// When false (below 640 px), the `"all"` badge for `replace_all` is hidden.
    pub show_all_badge: bool,
    /// If set, displays a placeholder matching the final preview height while preparing.
    pub placeholder_rows: Option<usize>,
    /// Hide `+N −M` counts while the background diff is still being prepared.
    pub hide_stats: bool,
}

/// Renders a collapsible diff card with animated height and rotating chevron.
pub fn diff_card<S, M, N>(
    theme: &Theme,
    view: DiffCardView<'_>,
    on_toggle: impl IntoPressHandler<M>,
    on_toggle_raw: impl IntoPressHandler<N>,
    on_show_more: impl Fn(&mut S, usize, &mut Tx) + Clone + 'static,
) -> El
where
    S: 'static,
{
    let data = view.data;
    let is_error = data.status == DiffCardStatus::Failed;
    let multi = data.files.len() > 1;
    let header_path = if multi {
        format!("{} files", data.files.len())
    } else if let Some(first) = data.files.first() {
        short_path(&first.path)
    } else {
        data.hint_path
            .as_deref()
            .map(short_path)
            .unwrap_or_default()
    };
    let min_h = 44.0;
    let button_min_h = if view.touch { 44.0 } else { 32.0 };
    let border_color = if is_error {
        theme.danger.alpha(0.40)
    } else {
        theme.border
    };
    let verb_color = if is_error { theme.danger } else { theme.fg };
    let icon_color = if is_error { theme.danger } else { theme.muted };
    let a11y_label = format!(
        "{} {}, {} added, {} removed, {}",
        verb_label(data.verb),
        header_path,
        data.stats.added,
        data.stats.removed,
        if view.open { "expanded" } else { "collapsed" }
    );

    let mut header = focusable(row(), theme)
        .key(format!("{}-head", data.key))
        .w_full()
        .min_w(0.0)
        .min_h(min_h)
        .px(space::M)
        .py(space::S)
        .gap(space::S)
        .center_y()
        .hover_fill(theme.raised.alpha(0.60))
        .role("button")
        .label(a11y_label)
        .on_press(on_toggle)
        .child(status_icon(theme, data.status))
        .child(icons::view(verb_icon(data.verb), 16.0, icon_color))
        .child(
            text(verb_label(data.verb))
                .font(theme.text(size::UI, 500.0))
                .color(verb_color)
                .shrink_by(0.0),
        )
        .child(
            text(header_path)
                .font(theme.mono(size::SMALL))
                .color(theme.muted)
                .grow(1.0)
                .min_w(0.0)
                .truncate_head(),
        );

    if data.replace_all && view.show_all_badge {
        header = header.child(
            row()
                .shrink_by(0.0)
                .px(6.0)
                .py(2.0)
                .radius(radius::S)
                .fill(theme.raised)
                .child(
                    text("all")
                        .font(theme.text(size::TINY, 500.0))
                        .color(theme.muted),
                ),
        );
    }

    let chevron = if view.animating {
        icons::view(&icons::CHEVRON_RIGHT, 16.0, theme.faint)
            .rotate(if view.open { FRAC_PI_2 } else { 0.0 })
            .rotate_motion(Spring::SMOOTH)
    } else if view.open {
        icons::view(&icons::CHEVRON_DOWN, 16.0, theme.faint)
    } else {
        icons::view(&icons::CHEVRON_RIGHT, 16.0, theme.faint)
    };

    if !view.hide_stats {
        header = header.child(diff_stats_badge(theme, data.stats));
    }
    header = header.child(chevron);

    let frame = col()
        .key(data.key.clone())
        .w_full()
        .min_w(0.0)
        .radius(radius::M)
        .clip_rounded(radius::M)
        .fill(theme.panel)
        .border(1.0, border_color)
        .child(header);

    // Closed and settled: build only the header.
    if !view.open && !view.animating {
        return frame;
    }

    let mut body = col()
        .w_full()
        .min_w(0.0)
        .px(space::M)
        .py(space::M)
        .gap(10.0)
        .border_sides([1.0, 0.0, 0.0, 0.0], theme.border);

    if is_error && let Some(err) = data.output.as_deref() {
        body = body.child(
            col()
                .w_full()
                .gap(space::XS)
                .child(
                    text("Failed")
                        .font(theme.text(size::TINY, 600.0))
                        .color(theme.danger),
                )
                .child(
                    row()
                        .w_full()
                        .px(space::M)
                        .py(space::S)
                        .radius(radius::S)
                        .fill(theme.danger.alpha(0.08))
                        .border(1.0, theme.danger.alpha(0.25))
                        .child(
                            text(err.to_owned())
                                .font(theme.mono(size::SMALL))
                                .color(theme.danger)
                                .wrap()
                                .min_w(0.0),
                        ),
                ),
        );
    }

    if let Some(rows_est) = view.placeholder_rows {
        let shown = rows_est.min(DIFF_PREVIEW_ROWS);
        let more_h = if rows_est > DIFF_PREVIEW_ROWS {
            36.0
        } else {
            0.0
        };
        let est_h = (shown as f32 * ROW_HEIGHT + 4.0 + more_h).max(36.0);
        body = body.child(
            el().key(format!("{}-pending", data.key))
                .w_full()
                .h(est_h)
                .radius(8.0)
                .fill(theme.canvas)
                .border(1.0, theme.border.alpha(0.65)),
        );
    } else {
        for (i, file) in data.files.iter().enumerate() {
            let show_all = view.show_all_files.get(i).copied().unwrap_or(false);
            let mut block = col().w_full().min_w(0.0).gap(space::XS);
            if multi {
                let name = if file.path.is_empty() {
                    "(unknown file)".to_owned()
                } else {
                    file.path.clone()
                };
                let mut fh = row().w_full().min_w(0.0).gap(space::S).center_y().child(
                    text(name)
                        .font(theme.mono(size::SMALL))
                        .color(theme.fg)
                        .grow(1.0)
                        .min_w(0.0)
                        .truncate_head(),
                );
                if let Some(badge) = status_badge_label(file.status) {
                    fh = fh.child(
                        text(badge)
                            .font(theme.mono(size::TINY))
                            .color(theme.faint)
                            .shrink_by(0.0),
                    );
                }
                fh = fh.child(diff_stats_badge(theme, file.stats));
                block = block.child(fh);
            }
            let cb = on_show_more.clone();
            block = block.child(diff_view::<S, _>(
                theme,
                DiffViewProps {
                    key: &format!("{}-f{i}", data.key),
                    file,
                    show_all,
                    dimmed: is_error,
                },
                move |state: &mut S, tx: &mut Tx| cb(state, i, tx),
            ));
            body = body.child(block);
        }
    }

    let mut footer = row().w_full().min_w(0.0).gap(space::M).center_y();
    if !is_error && let Some(out) = data.output.as_deref() {
        footer = footer.child(
            text(out.to_owned())
                .font(theme.text(size::SMALL, 400.0))
                .color(theme.faint)
                .grow(1.0)
                .min_w(0.0)
                .truncate(),
        );
    } else {
        footer = footer.child(row().grow(1.0).min_w(0.0));
    }
    let raw_label = if view.raw_open { "Hide raw" } else { "Raw" };
    footer = footer.child(
        focusable(row(), theme)
            .key(format!("{}-raw", data.key))
            .min_h(button_min_h)
            .px(space::S)
            .gap(space::XS)
            .radius(radius::S)
            .shrink_by(0.0)
            .center_y()
            .hover_fill(theme.raised)
            .role("button")
            .label(raw_label.to_owned())
            .on_press(on_toggle_raw)
            .child(icons::view(&icons::BRACES, 14.0, theme.muted))
            .child(
                text(raw_label)
                    .font(theme.text(size::SMALL, 500.0))
                    .color(theme.muted),
            ),
    );
    body = body.child(footer);

    if view.raw_open {
        body = body.child(
            col()
                .w_full()
                .min_w(0.0)
                .gap(space::XS)
                .child(
                    text("Arguments")
                        .font(theme.text(size::TINY, 600.0))
                        .color(theme.faint),
                )
                .child(
                    col()
                        .w_full()
                        .min_w(0.0)
                        .px(space::S)
                        .py(space::S)
                        .radius(radius::S)
                        .fill(theme.canvas)
                        .border(1.0, theme.border)
                        .scroll_x()
                        .child(
                            text(data.raw_args.clone())
                                .font(theme.mono(size::SMALL))
                                .color(theme.muted)
                                .nowrap()
                                .selectable(true),
                        ),
                ),
        );
    }

    if !view.open {
        body = body.inert();
    }

    frame.child(
        col()
            .key(format!("{}-body", data.key))
            .w_full()
            .min_w(0.0)
            .animated_height_auto(view.open, Spring::SMOOTH)
            .child(body),
    )
}
