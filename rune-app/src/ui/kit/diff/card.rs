//! Collapsible diff card matching `frontend/src/components/session/tools/DiffToolCard.tsx`.

use std::f32::consts::FRAC_PI_2;
use std::sync::Arc;

use rune::{El, IntoPressHandler, Spring, Tx, col, el, row, text};

use crate::model::diff::{DiffStats, DiffVerb, FileStatus, short_path};

use super::super::theme::{radius, size, space};
use super::super::{Theme, dot, focusable, icons};
use super::prepare::PreparedFileDiff;
use super::view::{
    DIFF_PREVIEW_ROWS, DIFF_WHOLE_MAX_ROWS, DiffViewProps, ROW_HEIGHT, SHOW_MORE_HEIGHT, diff_view,
};

/// Files shown before the "Show N more files" button in a multi-file patch.
pub const DIFF_PREVIEW_FILES: usize = 3;
/// Maximum characters shown on the single footer output line before shaping.
pub const FOOTER_OUTPUT_MAX_CHARS: usize = 200;

/// Returns the first line of `s`, truncated to at most `max_chars` characters.
pub fn first_line_preview(s: &str, max_chars: usize) -> String {
    let first = s.lines().next().unwrap_or("");
    if let Some((idx, _)) = first.char_indices().nth(max_chars) {
        format!("{}…", &first[..idx])
    } else {
        first.to_owned()
    }
}

/// Height of the placeholder box matching the finished preview height for `est_lines`.
pub fn preview_placeholder_height(est_lines: usize) -> f32 {
    let can_collapse = est_lines > DIFF_WHOLE_MAX_ROWS;
    let shown = if can_collapse {
        DIFF_PREVIEW_ROWS
    } else {
        est_lines
    };
    let more_h = if can_collapse { SHOW_MORE_HEIGHT } else { 0.0 };
    // +4.0 inner py(2.0) top+bottom; border(1.0) is an inset stroke and does not add height.
    (shown as f32 * ROW_HEIGHT + 4.0 + more_h).max(SHOW_MORE_HEIGHT)
}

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
    pub output: Option<Arc<str>>,
    pub raw_args: Option<Arc<str>>,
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
    /// True while a fold/unfold animation is in flight so content stays mounted during close.
    pub animating: bool,
    /// When true, body open/close and chevron changes happen immediately with no motion.
    pub reduced_motion: bool,
    pub raw_open: bool,
    pub show_all_files: &'a [bool],
    /// When true, all files of a multi-file patch are rendered instead of the first 3.
    pub show_all_patch_files: bool,
    pub touch: bool,
    /// When false (below 640 px), the `"all"` badge for `replace_all` is hidden.
    pub show_all_badge: bool,
    /// If set, displays a placeholder matching the final preview height while preparing.
    pub placeholder_rows: Option<usize>,
    /// Hide `+N −M` counts while the background diff is still being prepared.
    pub hide_stats: bool,
    /// Optional borrowed output override to avoid cloning `String` into `Arc<str>` every frame.
    pub output_override: Option<&'a str>,
    /// When `false`, code joins an enclosing selection group (the transcript).
    pub own_selection_group: bool,
}

/// Renders a collapsible diff card with animated height and rotating chevron.
pub fn diff_card<S, M, N, P>(
    theme: &Theme,
    view: DiffCardView<'_>,
    on_toggle: impl IntoPressHandler<M>,
    on_toggle_raw: impl IntoPressHandler<N>,
    on_show_more: impl Fn(&mut S, usize, &mut Tx) + Clone + 'static,
    on_show_more_files: impl IntoPressHandler<P>,
) -> El
where
    S: 'static,
{
    diff_card_with(
        theme,
        view,
        None,
        on_toggle,
        on_toggle_raw,
        on_show_more,
        on_show_more_files,
    )
}

/// [`diff_card`] with a button beside the label of the raw arguments.
pub fn diff_card_with<S, M, N, P>(
    theme: &Theme,
    view: DiffCardView<'_>,
    args_action: Option<El>,
    on_toggle: impl IntoPressHandler<M>,
    on_toggle_raw: impl IntoPressHandler<N>,
    on_show_more: impl Fn(&mut S, usize, &mut Tx) + Clone + 'static,
    on_show_more_files: impl IntoPressHandler<P>,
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
    let footer_h = if view.touch { 44.0 } else { 28.0 };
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
        let badge = text("all")
            .font(theme.text(size::TINY, 500.0))
            .color(theme.muted);
        header = header.child(
            row()
                .shrink_by(0.0)
                .px(6.0)
                .py(2.0)
                .radius(radius::S)
                .fill(theme.raised)
                .child(badge),
        );
    }

    let chevron = if view.animating && !view.reduced_motion {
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

    if !view.open && (!view.animating || view.reduced_motion) {
        return frame;
    }

    let mut body = col()
        .w_full()
        .min_w(0.0)
        .px(space::M)
        .pt(space::M)
        .pb(space::S)
        .gap(space::S)
        .border_sides([1.0, 0.0, 0.0, 0.0], theme.border);

    let output_text = view.output_override.or(data.output.as_deref());
    if is_error && let Some(err) = output_text {
        // A column, so that the text takes the box's width and wraps inside it; a path has no
        // spaces, so it breaks anywhere when it has to.
        let err_box = col()
            .key(format!("{}-error", data.key))
            .w_full()
            .min_w(0.0)
            .px(space::M)
            .py(space::S)
            .radius(radius::S)
            .fill(theme.danger.alpha(0.08))
            .border(1.0, theme.danger.alpha(0.25))
            .child(
                text(err.to_owned())
                    .key(format!("{}-error-text", data.key))
                    .font(theme.mono(size::SMALL))
                    .color(theme.danger)
                    .wrap_anywhere()
                    .w_full()
                    .min_w(0.0)
                    .selectable(true)
                    .selection_color(theme.selection),
            );
        let label = text("Failed")
            .font(theme.text(size::TINY, 600.0))
            .color(theme.danger);
        body = body.child(
            col()
                .w_full()
                .min_w(0.0)
                .gap(space::XS)
                .child(label)
                .child(err_box),
        );
    }

    if let Some(rows_est) = view.placeholder_rows {
        let est_h = preview_placeholder_height(rows_est);
        body = body.child(
            el().key(format!("{}-pending", data.key))
                .w_full()
                .h(est_h)
                .radius(8.0)
                .fill(theme.canvas)
                .border(1.0, theme.border.alpha(0.65)),
        );
    } else {
        let visible_files = if !view.show_all_patch_files && data.files.len() > DIFF_PREVIEW_FILES {
            DIFF_PREVIEW_FILES
        } else {
            data.files.len()
        };
        let hidden_files = data.files.len().saturating_sub(visible_files);
        let mut files_col = col().w_full().min_w(0.0).gap(10.0);
        for (i, file) in data.files[..visible_files].iter().enumerate() {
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
                    reduced_motion: view.reduced_motion,
                    own_selection_group: view.own_selection_group,
                },
                move |state: &mut S, tx: &mut Tx| cb(state, i, tx),
            ));
            files_col = files_col.child(block);
        }
        if hidden_files > 0 {
            let word = if hidden_files == 1 { "file" } else { "files" };
            let label = format!("Show {hidden_files} more {word}");
            files_col = files_col.child(
                focusable(row(), theme)
                    .key(format!("{}-more-files", data.key))
                    .w_full()
                    .h(SHOW_MORE_HEIGHT)
                    .radius(8.0)
                    .border(1.0, theme.border.alpha(0.65))
                    .fill(theme.canvas)
                    .center()
                    .hover_fill(theme.raised)
                    .role("button")
                    .label(label.clone())
                    .on_press(on_show_more_files)
                    .child(
                        text(label)
                            .font(theme.text(size::SMALL, 500.0))
                            .color(theme.accent),
                    ),
            );
        }
        body = body.child(files_col);
    }

    let mut footer = row()
        .w_full()
        .min_w(0.0)
        .h(footer_h)
        .gap(space::M)
        .center_y();
    if !is_error && let Some(out) = output_text {
        let preview = first_line_preview(out, FOOTER_OUTPUT_MAX_CHARS);
        footer = footer.child(
            text(preview)
                .font(theme.text(size::SMALL, 400.0))
                .color(theme.faint)
                .grow(1.0)
                .min_w(0.0)
                .truncate()
                .selectable(true)
                .selection_color(theme.selection),
        );
    } else {
        footer = footer.child(row().grow(1.0).min_w(0.0));
    }
    let raw_label = if view.raw_open { "Hide raw" } else { "Raw" };
    footer = footer.child(
        focusable(row(), theme)
            .key(format!("{}-raw", data.key))
            .min_h(footer_h)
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

    if view.raw_open
        && let Some(raw_args) = data.raw_args.as_deref()
    {
        let args_box = col()
            .w_full()
            .min_w(0.0)
            .px(space::S)
            .py(space::S)
            .radius(radius::S)
            .fill(theme.canvas)
            .border(1.0, theme.border)
            .scroll_x()
            .child(
                text(raw_args.to_owned())
                    .font(theme.mono(size::SMALL))
                    .color(theme.muted)
                    .nowrap()
                    .selectable(true)
                    .selection_color(theme.selection),
            );
        let label = text("Arguments")
            .font(theme.text(size::TINY, 600.0))
            .color(theme.faint);
        let head = match args_action {
            Some(action) => row()
                .w_full()
                .min_w(0.0)
                .center_y()
                .child(label.grow(1.0))
                .child(action),
            None => label,
        };
        body = body.child(
            col()
                .w_full()
                .min_w(0.0)
                .gap(space::XS)
                .hover_group()
                .child(head)
                .child(args_box),
        );
    }

    if !view.open {
        body = body.inert();
    }

    let body_wrap = col().key(format!("{}-body", data.key)).w_full().min_w(0.0);
    let body_wrap = if view.reduced_motion {
        body_wrap
    } else {
        body_wrap.animated_height_auto(view.open, Spring::SMOOTH)
    };
    frame.child(body_wrap.child(body))
}
