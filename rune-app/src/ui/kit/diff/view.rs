//! Unified git-style diff view for one file: fixed line-number & marker gutter,
//! horizontally scrollable code column, syntax colours, word marks, and 60-row preview.

use std::borrow::Cow;
use std::rc::Rc;

use rune::{Color, El, IntoPressHandler, TextStyle, col, el, rich, row, text};

use crate::model::diff::DiffKind;

use super::super::theme::{size, space};
use super::super::{Theme, focusable};
use super::palette::DiffPalette;
use super::prepare::{PreparedFileDiff, PreparedRow, build_line_spans};

/// Rows shown before the "Show N more lines" button.
pub const DIFF_PREVIEW_ROWS: usize = 60;
/// Exact row height: 12px mono * 1.6 line height = 19.2px.
pub const ROW_HEIGHT: f32 = 19.2;
/// Approximate advance width of one JetBrains Mono 12px character in points.
const CHAR_W: f32 = 7.22;
const VIEW_RADIUS: f32 = 8.0;
const MARKER_W: f32 = 2.5 * CHAR_W;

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
    pub file: &'a Rc<PreparedFileDiff>,
    pub show_all: bool,
    pub dimmed: bool,
    /// Minimum pixel width allocated for the code column scroll content (for full-width row fills).
    pub min_code_width: f32,
}

#[derive(Clone, Copy)]
struct RowMetrics {
    gutter_w: f32,
    old_w: f32,
    new_w: f32,
    code_w: f32,
    panel: Color,
    canvas: Color,
    fg: Color,
    faint: Color,
    muted: Color,
    palette: DiffPalette,
}

fn build_gutter_row(idx: usize, row_data: &PreparedRow, m: &RowMetrics, mono: &TextStyle) -> El {
    let key = format!("g-{idx}");
    match row_data {
        PreparedRow::Sep { .. } => el().key(key).w(m.gutter_w).h(ROW_HEIGHT).fill(m.panel),
        PreparedRow::Line {
            kind,
            old_no,
            new_no,
            ..
        } => {
            let (gutter_bg, gutter_fg, marker) = match kind {
                DiffKind::Add => (m.palette.add_gutter, m.palette.add_fg, "+"),
                DiffKind::Del => (m.palette.del_gutter, m.palette.del_fg, "−"),
                DiffKind::Context => (m.canvas, m.faint, " "),
            };
            let mut g = row()
                .key(key)
                .w(m.gutter_w)
                .h(ROW_HEIGHT)
                .fill(gutter_bg)
                .center_y();
            if m.old_w > 0.0 {
                let s = old_no.map_or_else(|| " ".to_owned(), |n| n.to_string());
                g = g.child(
                    row()
                        .w(m.old_w)
                        .shrink_by(0.0)
                        .h(ROW_HEIGHT)
                        .pr(CHAR_W * 0.5)
                        .justify_end()
                        .center_y()
                        .child(text(s).font(*mono).color(gutter_fg)),
                );
            }
            if m.new_w > 0.0 {
                let s = new_no.map_or_else(|| " ".to_owned(), |n| n.to_string());
                g = g.child(
                    row()
                        .w(m.new_w)
                        .shrink_by(0.0)
                        .h(ROW_HEIGHT)
                        .pr(CHAR_W * 0.5)
                        .justify_end()
                        .center_y()
                        .child(text(s).font(*mono).color(gutter_fg)),
                );
            }
            g.child(
                row()
                    .w(MARKER_W)
                    .shrink_by(0.0)
                    .h(ROW_HEIGHT)
                    .center()
                    .child(text(marker).font(*mono).color(gutter_fg)),
            )
        }
    }
}

fn build_code_row(
    idx: usize,
    row_data: &PreparedRow,
    m: &RowMetrics,
    mono: &TextStyle,
    sep_font: &TextStyle,
    include_sep_label: bool,
) -> El {
    let key = format!("c-{idx}");
    match row_data {
        PreparedRow::Sep { label } => {
            let mut r = row()
                .key(key)
                .w(m.code_w)
                .h(ROW_HEIGHT)
                .fill(m.panel)
                .center_y();
            if include_sep_label {
                r = r.px(space::M).child(
                    text(label.clone())
                        .font(*sep_font)
                        .color(m.muted)
                        .truncate(),
                );
            }
            r
        }
        PreparedRow::Line {
            kind,
            display_text,
            word_ranges,
            tokens,
            ..
        } => {
            let (line_bg, word_bg) = match kind {
                DiffKind::Add => (m.palette.add_bg, Some(m.palette.add_word)),
                DiffKind::Del => (m.palette.del_bg, Some(m.palette.del_word)),
                DiffKind::Context => (Color::TRANSPARENT, None),
            };
            let spans = build_line_spans(display_text, tokens, word_ranges, word_bg, &m.palette);
            let code_el = if display_text.is_empty() {
                text("\u{200b}").font(*mono).color(m.fg)
            } else {
                rich(display_text.clone(), spans)
                    .font(*mono)
                    .color(m.fg)
                    .nowrap()
            };
            row()
                .key(key)
                .w(m.code_w)
                .h(ROW_HEIGHT)
                .pr(space::L)
                .fill(line_bg)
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

    let visible_len = if props.show_all {
        file.rows.len()
    } else {
        file.rows.len().min(DIFF_PREVIEW_ROWS)
    };
    let hidden = file.rows.len().saturating_sub(visible_len);

    let old_w = if file.old_digits > 0 {
        (file.old_digits + 1) as f32 * CHAR_W + CHAR_W * 0.5
    } else {
        0.0
    };
    let new_w = if file.new_digits > 0 {
        (file.new_digits + 1) as f32 * CHAR_W + CHAR_W * 0.5
    } else {
        0.0
    };
    let gutter_w = old_w + new_w + MARKER_W;
    let code_w = ((file.max_cols as f32 * CHAR_W) + space::L).max(props.min_code_width);

    let metrics = RowMetrics {
        gutter_w,
        old_w,
        new_w,
        code_w,
        panel: theme.panel,
        canvas: theme.canvas,
        fg: theme.fg,
        faint: theme.faint,
        muted: theme.muted,
        palette: DiffPalette::for_theme(theme),
    };
    let mono = code_style();
    let sep_font = sep_style();
    let virtualize = visible_len > 120;

    let mut gutter_col = col().w(gutter_w).shrink_by(0.0).py(2.0);
    let mut code_col = col().w(code_w).py(2.0);

    if virtualize {
        let fg_file = Rc::clone(file);
        gutter_col = gutter_col.virtual_rows::<S>(
            visible_len,
            ROW_HEIGHT,
            |_, i| Cow::Owned(format!("g-{i}")),
            move |_, i| build_gutter_row(i, &fg_file.rows[i], &metrics, &mono),
        );
        let fc_file = Rc::clone(file);
        code_col = code_col.virtual_rows::<S>(
            visible_len,
            ROW_HEIGHT,
            |_, i| Cow::Owned(format!("c-{i}")),
            move |_, i| build_code_row(i, &fc_file.rows[i], &metrics, &mono, &sep_font, true),
        );
    } else {
        for (idx, row_data) in file.rows[..visible_len].iter().enumerate() {
            gutter_col = gutter_col.child(build_gutter_row(idx, row_data, &metrics, &mono));
            code_col = code_col.child(build_code_row(
                idx, row_data, &metrics, &mono, &sep_font, true,
            ));
        }
    }

    let mut body = row()
        .key(format!("{}-scroll-area", props.key))
        .w_full()
        .min_w(0.0)
        .items_start()
        .child(gutter_col)
        .child(
            col()
                .key(format!("{}-xscroll", props.key))
                .grow(1.0)
                .min_w(0.0)
                .scroll_x()
                .child(code_col),
        );

    if props.dimmed {
        body = body.opacity(0.55);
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

    if hidden > 0 {
        let word = if hidden == 1 { "line" } else { "lines" };
        let label = format!("Show {} more {word}", format_thousands(hidden));
        frame = frame.child(
            focusable(row(), theme)
                .key(format!("{}-more", props.key))
                .w_full()
                .min_h(36.0)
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
