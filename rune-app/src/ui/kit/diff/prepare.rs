//! Precomputes display rows, tab-expanded code text, word-diff byte ranges, and per-side
//! syntax highlights once per file change so redraws never repeat diffing or lexing.

use std::ops::Range;
use std::sync::Arc;

use rune::Span;
use rune_kit::syntax::{Highlighter, Paint, Syntax, lang_for_path};

use crate::model::diff::{
    DiffKind, DiffLine, DiffStats, FileDiffModel, FileStatus, pair_changed_lines, separator_label,
    word_diff,
};

use super::palette::DiffPalette;

/// Above this character count on one side, syntax highlighting is skipped.
pub const MAX_HIGHLIGHT_CHARS: usize = 200_000;
/// Tab stop width matching CSS `tab-size: 4`.
pub const TAB_WIDTH: usize = 4;

#[derive(Clone, Debug)]
pub struct TokenRun {
    pub range: Range<usize>,
    pub syntax: Syntax,
}

#[derive(Clone, Debug)]
pub enum PreparedRow {
    Sep {
        label: String,
    },
    Line {
        kind: DiffKind,
        old_no: Option<usize>,
        new_no: Option<usize>,
        /// Text with tabs expanded to spaces at tab stop 4.
        display_text: String,
        /// Byte ranges in `display_text` that changed inside a paired line.
        word_ranges: Vec<(usize, usize)>,
        /// Byte ranges in `display_text` with syntax token kinds.
        tokens: Vec<TokenRun>,
        /// Pre-resolved Rune spans for dark and light themes (Send + Sync, zero per-frame alloc).
        spans_dark: Arc<[Span]>,
        spans_light: Arc<[Span]>,
    },
}

/// Immutable, precomputed representation of one file's diff rows.
/// Wrap in `Arc<PreparedFileDiff>` so background threads can build it and every frame reuses it.
#[derive(Clone, Debug)]
pub struct PreparedFileDiff {
    pub path: String,
    pub status: FileStatus,
    pub line_numbers: bool,
    pub stats: DiffStats,
    pub rows: Vec<PreparedRow>,
    pub old_digits: usize,
    pub new_digits: usize,
    /// Longest display line length (in approximate mono column cells) across all rows.
    pub max_cols: usize,
}

impl PreparedFileDiff {
    /// Builds and caches rows, word marks, and per-side syntax highlights for `file`.
    pub fn from_model(file: &FileDiffModel) -> Arc<PreparedFileDiff> {
        let lang = lang_for_path(&file.path);
        let all_lines: Vec<DiffLine> = file
            .hunks
            .iter()
            .flat_map(|h| h.lines.iter().cloned())
            .collect();
        let pairs = pair_changed_lines(&all_lines);

        // Highlight old and new sides as single joined texts so multi-line block comments work.
        let mut old_indices = Vec::new();
        let mut new_indices = Vec::new();
        let mut old_texts = Vec::new();
        let mut new_texts = Vec::new();
        for (i, line) in all_lines.iter().enumerate() {
            if line.kind != DiffKind::Add {
                old_indices.push(i);
                old_texts.push(line.text.as_str());
            }
            if line.kind != DiffKind::Del {
                new_indices.push(i);
                new_texts.push(line.text.as_str());
            }
        }
        let mut per_line_tokens: Vec<Vec<TokenRun>> = vec![Vec::new(); all_lines.len()];
        if let Some(lang) = lang {
            apply_side_highlights(lang, &old_texts, &old_indices, &mut per_line_tokens);
            apply_side_highlights(lang, &new_texts, &new_indices, &mut per_line_tokens);
        }

        let mut word_ranges_per_line: Vec<Vec<(usize, usize)>> = vec![Vec::new(); all_lines.len()];
        for (i, line) in all_lines.iter().enumerate() {
            if line.kind == DiffKind::Del
                && let Some(partner_idx) = pairs[i]
                && let Some(wd) = word_diff(&line.text, &all_lines[partner_idx].text)
            {
                word_ranges_per_line[i] = wd.old;
                word_ranges_per_line[partner_idx] = wd.new;
            }
        }

        let dark_palette = DiffPalette::for_dark(true);
        let light_palette = DiffPalette::for_dark(false);
        let mut rows = Vec::new();
        let mut flat_idx = 0usize;
        let mut max_old = 0usize;
        let mut max_new = 0usize;
        let mut max_cols = 0usize;

        for (index, hunk) in file.hunks.iter().enumerate() {
            if let Some(label) = separator_label(hunk, index, file.line_numbers) {
                rows.push(PreparedRow::Sep { label });
            }
            for line in &hunk.lines {
                if let Some(n) = line.old_no {
                    max_old = max_old.max(n);
                }
                if let Some(n) = line.new_no {
                    max_new = max_new.max(n);
                }
                let raw_word_ranges = std::mem::take(&mut word_ranges_per_line[flat_idx]);
                let (display_text, map) = expand_tabs_with_map(&line.text);
                max_cols = max_cols.max(display_cols(&display_text));
                let word_ranges: Vec<(usize, usize)> = raw_word_ranges
                    .into_iter()
                    .filter_map(|(a, b)| map_range(&map, a, b))
                    .collect();
                let tokens: Vec<TokenRun> = std::mem::take(&mut per_line_tokens[flat_idx])
                    .into_iter()
                    .filter_map(|tr| {
                        map_range(&map, tr.range.start, tr.range.end).map(|(s, e)| TokenRun {
                            range: s..e,
                            syntax: tr.syntax,
                        })
                    })
                    .collect();

                let (dark_word_bg, light_word_bg) = match line.kind {
                    DiffKind::Add => (Some(dark_palette.add_word), Some(light_palette.add_word)),
                    DiffKind::Del => (Some(dark_palette.del_word), Some(light_palette.del_word)),
                    DiffKind::Context => (None, None),
                };
                let spans_dark: Arc<[Span]> = build_line_spans(
                    &display_text,
                    &tokens,
                    &word_ranges,
                    dark_word_bg,
                    dark_palette,
                )
                .into();
                let spans_light: Arc<[Span]> = build_line_spans(
                    &display_text,
                    &tokens,
                    &word_ranges,
                    light_word_bg,
                    light_palette,
                )
                .into();
                rows.push(PreparedRow::Line {
                    kind: line.kind,
                    old_no: line.old_no,
                    new_no: line.new_no,
                    display_text,
                    word_ranges,
                    tokens,
                    spans_dark,
                    spans_light,
                });
                flat_idx += 1;
            }
        }
        if file.skipped_after > 0 {
            let n = file.skipped_after;
            rows.push(PreparedRow::Sep {
                label: format!("⋯ {n} unchanged line{}", if n == 1 { "" } else { "s" }),
            });
        }

        let old_digits = if file.line_numbers {
            digit_count(max_old)
        } else {
            0
        };
        let new_digits = if file.line_numbers {
            digit_count(max_new)
        } else {
            0
        };

        Arc::new(PreparedFileDiff {
            path: file.path.clone(),
            status: file.status,
            line_numbers: file.line_numbers,
            stats: file.stats,
            rows,
            old_digits,
            new_digits,
            max_cols,
        })
    }

    /// Approximate heap bytes held by row text, ranges, tokens, and precomputed spans.
    pub fn byte_size(&self) -> usize {
        let mut total = self.path.len();
        for row in &self.rows {
            total += match row {
                PreparedRow::Sep { label } => label.len(),
                PreparedRow::Line {
                    display_text,
                    word_ranges,
                    tokens,
                    spans_dark,
                    spans_light,
                    ..
                } => {
                    display_text.len()
                        + word_ranges.len() * std::mem::size_of::<(usize, usize)>()
                        + tokens.len() * std::mem::size_of::<TokenRun>()
                        + (spans_dark.len() + spans_light.len()) * std::mem::size_of::<Span>()
                }
            };
        }
        total
    }
}

fn digit_count(max_no: usize) -> usize {
    if max_no == 0 {
        0
    } else {
        max_no.to_string().len()
    }
}

fn display_cols(text: &str) -> usize {
    text.chars().map(|c| if c.is_ascii() { 1 } else { 2 }).sum()
}

/// Highlights one side as a single joined text and splits token byte ranges back per line.
/// Skips highlighting when total UTF-16 length exceeds `MAX_HIGHLIGHT_CHARS`.
/// Note: `rune_kit::syntax::Highlighter::builtin()` also applies its own 128 KiB internal cap.
fn apply_side_highlights(lang: &str, lines: &[&str], indices: &[usize], out: &mut [Vec<TokenRun>]) {
    if lines.is_empty() {
        return;
    }
    let joined = lines.join("\n");
    if joined.encode_utf16().count() > MAX_HIGHLIGHT_CHARS {
        return;
    }
    let highlights = Highlighter::builtin().highlight(Some(lang), &joined);
    if highlights.is_empty() {
        return;
    }
    // Line byte spans inside `joined`.
    let mut line_starts = Vec::with_capacity(lines.len());
    let mut pos = 0usize;
    for line in lines {
        line_starts.push((pos, pos + line.len()));
        pos += line.len() + 1; // '\n'
    }
    let mut cur_line = 0usize;
    for (range, paint) in highlights.iter() {
        let Paint::Kind(syntax) = *paint else {
            continue;
        };
        if range.start >= range.end {
            continue;
        }
        while cur_line < line_starts.len() && line_starts[cur_line].1 <= range.start {
            cur_line += 1;
        }
        let mut li = cur_line;
        while li < line_starts.len() {
            let (ls, le) = line_starts[li];
            if ls >= range.end {
                break;
            }
            let s = range.start.max(ls) - ls;
            let e = range.end.min(le) - ls;
            if s < e {
                out[indices[li]].push(TokenRun {
                    range: s..e,
                    syntax,
                });
            }
            if le >= range.end {
                break;
            }
            li += 1;
        }
    }
}

/// Expands `\t` to spaces at tab stop `TAB_WIDTH` and returns a byte-offset map
/// of length `src.len() + 1` mapping each original byte boundary to its expanded byte offset.
fn expand_tabs_with_map(src: &str) -> (String, Vec<usize>) {
    if !src.contains('\t') {
        let map = (0..=src.len()).collect();
        return (src.to_owned(), map);
    }
    let mut out = String::with_capacity(src.len() + 8);
    let mut map = vec![0usize; src.len() + 1];
    let mut col = 0usize;
    for (i, ch) in src.char_indices() {
        map[i] = out.len();
        if ch == '\t' {
            let spaces = TAB_WIDTH - (col % TAB_WIDTH);
            for _ in 0..spaces {
                out.push(' ');
            }
            col += spaces;
        } else {
            out.push(ch);
            col += 1;
        }
    }
    map[src.len()] = out.len();
    (out, map)
}

fn map_range(map: &[usize], start: usize, end: usize) -> Option<(usize, usize)> {
    if start >= end || end >= map.len() {
        return None;
    }
    let s = map[start];
    let e = map[end];
    (s < e).then_some((s, e))
}

/// Builds Rune `Span`s combining syntax colours/italic and word-diff rounded background marks.
pub fn build_line_spans(
    display_text: &str,
    tokens: &[TokenRun],
    word_ranges: &[(usize, usize)],
    word_bg: Option<rune::Color>,
    palette: &DiffPalette,
) -> Vec<Span> {
    let mut spans = Vec::with_capacity(tokens.len() + word_ranges.len());
    let len = display_text.len();
    for tok in tokens {
        let (color, italic) = palette.syntax_style(tok.syntax);
        if (color.is_some() || italic)
            && tok.range.start < tok.range.end
            && tok.range.end <= len
            && display_text.is_char_boundary(tok.range.start)
            && display_text.is_char_boundary(tok.range.end)
        {
            let mut sp = Span::new(tok.range.start, tok.range.end);
            if let Some(c) = color {
                sp = sp.color(c);
            }
            if italic {
                sp = sp.italic();
            }
            spans.push(sp);
        }
    }
    if let Some(bg) = word_bg {
        for &(a, b) in word_ranges {
            if a < b
                && b <= len
                && display_text.is_char_boundary(a)
                && display_text.is_char_boundary(b)
            {
                spans.push(Span::new(a, b).bg(bg, 0.0));
            }
        }
    }
    spans
}
