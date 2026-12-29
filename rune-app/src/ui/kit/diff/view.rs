//! Unified git-style diff view for one file: fixed line-number & marker gutter,
//! horizontally scrollable code column, full-width row tints, sticky separator labels,
//! syntax colours, word marks, and compact 12-row preview.

use std::borrow::Cow;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::{Arc, Weak};

use rune::{Color, El, IntoPressHandler, Span, Spring, TextStyle, col, el, rich_shared, row, text};

use crate::model::diff::DiffKind;

use super::super::theme::{size, space};
use super::super::{Theme, focusable};
use super::palette::DiffPalette;
use super::prepare::{PreparedFileDiff, PreparedRow};

/// Rows shown before the "Show N more lines" button.
pub const DIFF_PREVIEW_ROWS: usize = 12;
/// Files with up to this many rows are shown whole so a button never hides 1-3 lines.
pub const DIFF_WHOLE_MAX_ROWS: usize = 15;
/// When the first changed row is strictly after this index, start the preview near it.
pub const DIFF_PREVIEW_SKIP_THRESHOLD: usize = 8;
/// Context rows kept immediately above the first changed row when skipping leading context.
pub const DIFF_PREVIEW_LEAD_CONTEXT: usize = 3;
/// Exact height of the "Show N more lines" / "Show less" button.
pub const SHOW_MORE_HEIGHT: f32 = 36.0;
/// Exact row height: 12px mono * 1.6 line height = 19.2px.
pub const ROW_HEIGHT: f32 = 19.2;
/// Advance width estimate for JetBrains Mono 12px used only for gutter column widths.
const CHAR_W: f32 = 7.22;
const VIEW_RADIUS: f32 = 8.0;

/// Slice of `file.rows` currently visible in the diff view.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PreviewWindow {
    /// First row index (inclusive) into `file.rows`.
    pub start: usize,
    /// Last row index (exclusive) into `file.rows`.
    pub end: usize,
    /// When `> 0`, a `"⋯ N lines above"` separator is shown as the first row.
    pub skipped_above: usize,
    /// Total rows hidden (above + below).
    pub hidden: usize,
    /// Whether the file has more than `DIFF_WHOLE_MAX_ROWS` rows and can fold/unfold.
    pub can_collapse: bool,
}

impl PreviewWindow {
    /// Number of rendered rows including the optional `"⋯ N lines above"` separator.
    pub fn visual_rows(self) -> usize {
        usize::from(self.skipped_above > 0) + (self.end - self.start)
    }

    /// Index of the last visible row in `file.rows`, if any.
    pub fn last_row_idx(self) -> Option<usize> {
        (self.end > self.start).then(|| self.end - 1)
    }
}

/// Computes the preview or full window for `rows`.
pub fn preview_window(rows: &[PreparedRow], show_all: bool) -> PreviewWindow {
    let total = rows.len();
    let can_collapse = total > DIFF_WHOLE_MAX_ROWS;
    if show_all || !can_collapse {
        return PreviewWindow {
            start: 0,
            end: total,
            skipped_above: 0,
            hidden: 0,
            can_collapse,
        };
    }
    let first_change = rows.iter().position(|r| {
        matches!(
            r,
            PreparedRow::Line {
                kind: DiffKind::Add | DiffKind::Del,
                ..
            }
        )
    });
    if let Some(fc) = first_change
        && fc > DIFF_PREVIEW_SKIP_THRESHOLD
    {
        let start = fc.saturating_sub(DIFF_PREVIEW_LEAD_CONTEXT);
        // Reserve one row for the `"⋯ N lines above"` separator so the preview stays 12 rows.
        let content_budget = DIFF_PREVIEW_ROWS.saturating_sub(1);
        let end = (start + content_budget).min(total);
        let hidden = start + (total - end);
        return PreviewWindow {
            start,
            end,
            skipped_above: start,
            hidden,
            can_collapse,
        };
    }
    let end = total.min(DIFF_PREVIEW_ROWS);
    PreviewWindow {
        start: 0,
        end,
        skipped_above: 0,
        hidden: total - end,
        can_collapse,
    }
}

fn sep_above_label(n: usize) -> String {
    let word = if n == 1 { "line" } else { "lines" };
    format!("⋯ {} {word} above", format_thousands(n))
}

fn code_style() -> TextStyle {
    TextStyle::new(size::SMALL, 400.0)
        .family(rune::Family::Named("JetBrains Mono"))
        .mono()
        .lh(ROW_HEIGHT)
}

fn sep_style() -> TextStyle {
    TextStyle::new(size::TINY, 400.0)
        .family(rune::Family::Named("JetBrains Mono"))
        .mono()
        .lh(ROW_HEIGHT)
}

/// Formats an integer with ASCII thousands separators (`1234` -> `"1,234"`).
pub fn format_thousands(n: usize) -> String {
    let s = n.to_string();
    let bytes = s.as_bytes();
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    for (i, &b) in bytes.iter().enumerate() {
        if i > 0 && (bytes.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(b as char);
    }
    out
}

pub struct DiffViewProps<'a> {
    pub key: &'a str,
    pub file: &'a Arc<PreparedFileDiff>,
    pub show_all: bool,
    pub dimmed: bool,
    pub reduced_motion: bool,
    /// When `false`, the code column joins an enclosing selection group (such as the transcript).
    pub own_selection_group: bool,
}

#[derive(Clone, Copy)]
struct RowMetrics {
    gutter_w: f32,
    panel: Color,
    canvas: Color,
    fg: Color,
    faint: Color,
    muted: Color,
    selection: Color,
    palette: DiffPalette,
}

fn build_bg_row(idx: usize, row_data: &PreparedRow, m: &RowMetrics) -> El {
    let fill = match row_data {
        PreparedRow::Sep { .. } => m.panel,
        PreparedRow::Line { kind, .. } => match kind {
            DiffKind::Add => m.palette.add_bg,
            DiffKind::Del => m.palette.del_bg,
            DiffKind::Context => Color::TRANSPARENT,
        },
    };
    el().key(format!("b-{idx}"))
        .w_full()
        .h(ROW_HEIGHT)
        .fill(fill)
}

fn format_gutter_line(
    row_data: &PreparedRow,
    old_digits: usize,
    new_digits: usize,
    out: &mut String,
) {
    use std::fmt::Write;
    match row_data {
        PreparedRow::Sep { .. } => {}
        PreparedRow::Line {
            kind,
            old_no,
            new_no,
            ..
        } => {
            if old_digits > 0 {
                if let Some(n) = old_no {
                    let _ = write!(out, " {n:>old_digits$}");
                } else {
                    let _ = write!(out, " {:>old_digits$}", "");
                }
            }
            if new_digits > 0 {
                if let Some(n) = new_no {
                    let _ = write!(out, " {n:>new_digits$}");
                } else {
                    let _ = write!(out, " {:>new_digits$}", "");
                }
            }
            out.push_str(match kind {
                DiffKind::Add => " + ",
                DiffKind::Del => " − ",
                DiffKind::Context => "   ",
            });
        }
    }
}

fn gutter_band_kind(row_data: &PreparedRow) -> u8 {
    match row_data {
        PreparedRow::Sep { .. } => 0,
        PreparedRow::Line { kind, .. } => match kind {
            DiffKind::Context => 1,
            DiffKind::Add => 2,
            DiffKind::Del => 3,
        },
    }
}

fn build_gutter_row(
    idx: usize,
    row_data: &PreparedRow,
    m: &RowMetrics,
    mono: &TextStyle,
    old_digits: usize,
    new_digits: usize,
) -> El {
    let key = format!("g-{idx}");
    match row_data {
        PreparedRow::Sep { .. } => el().key(key).w(m.gutter_w).h(ROW_HEIGHT).fill(m.panel),
        PreparedRow::Line { kind, .. } => {
            let (gutter_bg, gutter_fg) = match kind {
                DiffKind::Add => (m.palette.add_gutter, m.palette.add_fg),
                DiffKind::Del => (m.palette.del_gutter, m.palette.del_fg),
                DiffKind::Context => (m.canvas, m.faint),
            };
            let mut line = String::with_capacity(old_digits + new_digits + 8);
            format_gutter_line(row_data, old_digits, new_digits, &mut line);
            text(line)
                .key(key)
                .w(m.gutter_w)
                .h(ROW_HEIGHT)
                .fill(gutter_bg)
                .font(*mono)
                .color(gutter_fg)
                .nowrap()
        }
    }
}

type SharedRowSpans = Rc<Vec<Option<(Rc<str>, Rc<[Span]>)>>>;
type SharedCacheEntry = (Weak<PreparedFileDiff>, SharedRowSpans);

thread_local! {
    /// Converts `Arc<[Span]>` / `String` rows to window-thread `Rc<[Span]>` / `Rc<str>` once per
    /// prepared file and theme polarity so `build_code_row` never copies spans on redraw.
    static SHARED_ROWS: RefCell<HashMap<(usize, bool), SharedCacheEntry>> =
        RefCell::new(HashMap::new());
}

fn shared_rows_for(file: &Arc<PreparedFileDiff>, dark: bool) -> SharedRowSpans {
    let key = (Arc::as_ptr(file) as usize, dark);
    SHARED_ROWS.with(|cache| {
        let mut map = cache.borrow_mut();
        if let Some((weak, rows)) = map.get(&key)
            && weak.strong_count() > 0
            && weak.as_ptr() == Arc::as_ptr(file)
        {
            return Rc::clone(rows);
        }
        if map.len() > 128 {
            map.retain(|_, (weak, _)| weak.strong_count() > 0);
        }
        let built: SharedRowSpans = Rc::new(
            file.rows
                .iter()
                .map(|r| match r {
                    PreparedRow::Sep { .. } => None,
                    PreparedRow::Line {
                        display_text,
                        spans_dark,
                        spans_light,
                        ..
                    } => {
                        let spans = if dark { spans_dark } else { spans_light };
                        let rc_text: Rc<str> = Rc::from(display_text.as_str());
                        let rc_spans: Rc<[Span]> = spans.iter().cloned().collect();
                        Some((rc_text, rc_spans))
                    }
                })
                .collect(),
        );
        map.insert(key, (Arc::downgrade(file), Rc::clone(&built)));
        built
    })
}

fn build_code_row(
    key: String,
    row_data: &PreparedRow,
    shared_row: Option<&(Rc<str>, Rc<[Span]>)>,
    m: &RowMetrics,
    mono: &TextStyle,
    sep_font: &TextStyle,
    inline_sep: bool,
) -> El {
    match row_data {
        PreparedRow::Sep { label } => {
            let mut r = row().key(key).h(ROW_HEIGHT).fill(m.panel).center_y();
            if inline_sep {
                r = r
                    .px(space::M)
                    .child(text(label.clone()).font(*sep_font).color(m.muted).nowrap());
            }
            r
        }
        PreparedRow::Line { display_text, .. } => {
            let code_el = if display_text.is_empty() {
                text("\u{200b}").font(*mono).color(m.fg)
            } else if let Some((rc_text, rc_spans)) = shared_row {
                rich_shared(Rc::clone(rc_text), Rc::clone(rc_spans))
                    .font(*mono)
                    .color(m.fg)
                    .nowrap()
                    .selectable(true)
                    .selection_color(m.selection)
            } else {
                text("\u{200b}").font(*mono).color(m.fg)
            };
            // Row tint is drawn once by the full-width `bg_col` layer underneath to avoid
            // double-alpha seams where text ends before the right edge.
            row()
                .key(key)
                .h(ROW_HEIGHT)
                .pr(space::L)
                .center_y()
                .child(code_el)
        }
    }
}

/// Renders one file's unified diff view using precomputed rows from [`PreparedFileDiff`].
pub fn diff_view<S, M>(
    theme: &Theme,
    props: DiffViewProps<'_>,
    on_show_more: impl IntoPressHandler<M>,
) -> El
where
    S: 'static,
{
    let file = props.file;
    if file.rows.is_empty() {
        return row()
            .key(format!("{}-empty", props.key))
            .w_full()
            .px(space::M)
            .py(space::S)
            .radius(VIEW_RADIUS)
            .fill(theme.canvas)
            .border(1.0, theme.border.alpha(0.65))
            .child(
                text("No line changes")
                    .font(theme.text(size::SMALL, 400.0))
                    .color(theme.muted),
            );
    }

    let win = preview_window(&file.rows, props.show_all);
    let visual_len = win.visual_rows();

    let old_chars = if file.old_digits > 0 {
        file.old_digits + 1
    } else {
        0
    };
    let new_chars = if file.new_digits > 0 {
        file.new_digits + 1
    } else {
        0
    };
    let gutter_w = (old_chars + new_chars + 3) as f32 * CHAR_W;

    let dim = if props.dimmed { 0.55 } else { 1.0 };
    let metrics = RowMetrics {
        gutter_w,
        panel: theme.panel.alpha(dim),
        canvas: theme.canvas,
        fg: theme.fg.alpha(dim),
        faint: theme.faint.alpha(dim),
        muted: theme.muted.alpha(dim),
        palette: if props.dimmed {
            let p = DiffPalette::for_theme(theme);
            DiffPalette {
                add_bg: p.add_bg.alpha(0.55),
                add_gutter: p.add_gutter.alpha(0.55),
                add_word: p.add_word.alpha(0.55),
                add_fg: p.add_fg.alpha(0.55),
                del_bg: p.del_bg.alpha(0.55),
                del_gutter: p.del_gutter.alpha(0.55),
                del_word: p.del_word.alpha(0.55),
                del_fg: p.del_fg.alpha(0.55),
                hljs_keyword: p.hljs_keyword.alpha(0.55),
                hljs_string: p.hljs_string.alpha(0.55),
                hljs_number: p.hljs_number.alpha(0.55),
                hljs_title: p.hljs_title.alpha(0.55),
                hljs_attr: p.hljs_attr.alpha(0.55),
                hljs_meta: p.hljs_meta.alpha(0.55),
                hljs_comment: p.hljs_comment.alpha(0.55),
            }
        } else {
            DiffPalette::for_theme(theme)
        },
        selection: theme.selection,
    };
    let mono = code_style();
    let sep_font = sep_style();
    let virtualize = win.start == 0 && win.skipped_above == 0 && visual_len > 120;
    let shared_rows = shared_rows_for(file, theme.dark);

    // Background layer fills the full width at any viewport size without inflating scroll width.
    let mut bg_col = col().w_full().py(2.0);
    let mut gutter_col = col().w(gutter_w).shrink_by(0.0).py(2.0);
    let mut code_col = col()
        .py(2.0)
        .items_start()
        .selection_group(props.own_selection_group);
    let mut sticky_seps: Vec<(usize, String)> = Vec::new();

    if virtualize {
        let fb_file = Arc::clone(file);
        bg_col = bg_col.virtual_rows::<S>(
            visual_len,
            ROW_HEIGHT,
            |_, i| Cow::Owned(format!("b-{i}")),
            move |_, i| build_bg_row(i, &fb_file.rows[i], &metrics),
        );
        let fg_file = Arc::clone(file);
        let (od, nd) = (file.old_digits, file.new_digits);
        gutter_col = gutter_col.virtual_rows::<S>(
            visual_len,
            ROW_HEIGHT,
            |_, i| Cow::Owned(format!("g-{i}")),
            move |_, i| build_gutter_row(i, &fg_file.rows[i], &metrics, &mono, od, nd),
        );
        let fc_file = Arc::clone(file);
        let fc_shared = Rc::clone(&shared_rows);
        let fc_prefix = props.key.to_owned();
        let fc_key_prefix = props.key.to_owned();
        code_col = code_col.virtual_rows::<S>(
            visual_len,
            ROW_HEIGHT,
            move |_, i| Cow::Owned(format!("{fc_key_prefix}-c-{i}")),
            move |_, i| {
                build_code_row(
                    format!("{fc_prefix}-c-{i}"),
                    &fc_file.rows[i],
                    fc_shared[i].as_ref(),
                    &metrics,
                    &mono,
                    &sep_font,
                    true,
                )
            },
        );
    } else {
        let mut visual_row = 0usize;
        if win.skipped_above > 0 {
            let label = sep_above_label(win.skipped_above);
            bg_col = bg_col.child(
                el().key("br-above")
                    .w_full()
                    .h(ROW_HEIGHT)
                    .fill(metrics.panel),
            );
            gutter_col = gutter_col.child(
                el().key("gr-above")
                    .w(gutter_w)
                    .h(ROW_HEIGHT)
                    .fill(metrics.panel),
            );
            code_col = code_col.child(
                row()
                    .key(format!("{}-sep-above", props.key))
                    .h(ROW_HEIGHT)
                    .fill(metrics.panel)
                    .center_y(),
            );
            sticky_seps.push((0, label));
            visual_row = 1;
        }
        // Merge contiguous rows of the same kind into single bg & gutter elements for speed.
        let slice = &file.rows[win.start..win.end];
        let mut run_start = 0usize;
        while run_start < slice.len() {
            let kind = gutter_band_kind(&slice[run_start]);
            let mut run_end = run_start + 1;
            while run_end < slice.len() && gutter_band_kind(&slice[run_end]) == kind {
                run_end += 1;
            }
            let run_h = (run_end - run_start) as f32 * ROW_HEIGHT;
            let (bg_fill, g_fill, g_fg) = match kind {
                0 => (metrics.panel, metrics.panel, metrics.faint),
                2 => (
                    metrics.palette.add_bg,
                    metrics.palette.add_gutter,
                    metrics.palette.add_fg,
                ),
                3 => (
                    metrics.palette.del_bg,
                    metrics.palette.del_gutter,
                    metrics.palette.del_fg,
                ),
                _ => (Color::TRANSPARENT, metrics.canvas, metrics.faint),
            };
            bg_col = bg_col.child(
                el().key(format!("br-{}", win.start + run_start))
                    .w_full()
                    .h(run_h)
                    .fill(bg_fill),
            );
            if kind == 0 {
                gutter_col = gutter_col.child(
                    el().key(format!("gr-{}", win.start + run_start))
                        .w(gutter_w)
                        .h(run_h)
                        .fill(g_fill),
                );
            } else {
                let mut block = String::with_capacity(
                    (run_end - run_start) * (file.old_digits + file.new_digits + 8),
                );
                for (offset, row_data) in slice[run_start..run_end].iter().enumerate() {
                    if offset > 0 {
                        block.push('\n');
                    }
                    format_gutter_line(row_data, file.old_digits, file.new_digits, &mut block);
                }
                gutter_col = gutter_col.child(
                    text(block)
                        .key(format!("gr-{}", win.start + run_start))
                        .w(gutter_w)
                        .h(run_h)
                        .fill(g_fill)
                        .font(mono)
                        .color(g_fg)
                        .nowrap(),
                );
            }
            run_start = run_end;
        }
        for (offset, row_data) in slice.iter().enumerate() {
            let idx = win.start + offset;
            if let PreparedRow::Sep { label } = row_data {
                sticky_seps.push((visual_row + offset, label.clone()));
            }
            code_col = code_col.child(build_code_row(
                format!("{}-c-{idx}", props.key),
                row_data,
                shared_rows[idx].as_ref(),
                &metrics,
                &mono,
                &sep_font,
                false,
            ));
        }
    }

    let body_h = visual_len as f32 * ROW_HEIGHT + 4.0;
    let mut body = row()
        .key(format!("{}-scroll-area", props.key))
        .w_full()
        .min_w(0.0)
        .items_start()
        .child(bg_col.pin(Some(0.0), Some(0.0), Some(0.0), None).inert())
        .child(gutter_col)
        .child(
            col()
                .key(format!("{}-xscroll", props.key))
                .grow(1.0)
                .min_w(0.0)
                .scroll_x()
                .child(code_col),
        );

    // Sticky separator labels sit outside the sideways scroller (pin: left, top, right, bottom).
    for (idx, label) in sticky_seps {
        let top = 2.0 + idx as f32 * ROW_HEIGHT;
        body = body.child(
            row()
                .pin(Some(0.0), Some(top), Some(0.0), None)
                .h(ROW_HEIGHT)
                .px(space::M)
                .fill(theme.panel)
                .center_y()
                .inert()
                .child(text(label).font(sep_font).color(theme.muted).truncate()),
        );
    }

    if win.can_collapse && !props.reduced_motion {
        body = body
            .clip_rounded(0.0)
            .animated_height(body_h, Spring::SMOOTH);
    } else {
        body = body.h(body_h);
    }

    let mut frame = col()
        .key(props.key.to_owned())
        .w_full()
        .min_w(0.0)
        .radius(VIEW_RADIUS)
        .clip_rounded(VIEW_RADIUS)
        .fill(theme.canvas)
        .border(1.0, theme.border.alpha(0.65))
        .child(body);

    let button_label = if win.hidden > 0 {
        let word = if win.hidden == 1 { "line" } else { "lines" };
        Some(format!("Show {} more {word}", format_thousands(win.hidden)))
    } else if props.show_all && win.can_collapse {
        Some("Show less".to_owned())
    } else {
        None
    };
    if let Some(label) = button_label {
        frame = frame.child(
            focusable(row(), theme)
                .key(format!("{}-more", props.key))
                .w_full()
                .h(SHOW_MORE_HEIGHT)
                .center()
                .border_sides([1.0, 0.0, 0.0, 0.0], theme.border)
                .hover_fill(theme.raised)
                .role("button")
                .label(label.clone())
                .on_press(on_show_more)
                .child(
                    text(label)
                        .font(theme.text(size::SMALL, 500.0))
                        .color(theme.accent),
                ),
        );
    }

    frame
}
