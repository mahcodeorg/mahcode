//! Flattens a file diff into display rows: hunk separators plus lines with
//! intra-line word marks on paired removed/added lines (without syntax colours).

use super::changes::FileDiffModel;
use super::lines::{DiffKind, DiffLine, Hunk, pair_changed_lines, word_diff};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MarkedSegment {
    pub text: String,
    pub marked: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DiffRow {
    Sep {
        label: String,
    },
    Line {
        kind: DiffKind,
        old_no: Option<usize>,
        new_no: Option<usize>,
        segments: Vec<MarkedSegment>,
    },
}

fn plural(n: usize) -> String {
    format!("{n} unchanged line{}", if n == 1 { "" } else { "s" })
}

fn hunk_header(h: &Hunk) -> String {
    format!(
        "@@ -{},{} +{},{} @@",
        h.old_start, h.old_lines, h.new_start, h.new_lines
    )
}

/// Separator shown before a hunk, or `None` when nothing is hidden there.
pub fn separator_label(hunk: &Hunk, index: usize, numbered: bool) -> Option<String> {
    let skipped = hunk.skipped_before;
    if numbered {
        if index == 0 && skipped.unwrap_or(0) == 0 {
            return None;
        }
        return Some(match skipped {
            Some(n) if n > 0 => format!("{}  ⋯ {}", hunk_header(hunk), plural(n)),
            _ => hunk_header(hunk),
        });
    }
    match skipped {
        None => (index != 0).then(|| "⋯".to_owned()),
        Some(n) if n > 0 => Some(format!("⋯ {}", plural(n))),
        Some(_) => None,
    }
}

/// Splits plain line text at byte ranges, flagging segments inside a range as `marked`.
/// Cut points outside the text or off UTF-8 char boundaries are ignored.
pub fn mark_line_ranges(text: &str, ranges: &[(usize, usize)]) -> Vec<MarkedSegment> {
    if text.is_empty() {
        return Vec::new();
    }
    if ranges.is_empty() {
        return vec![MarkedSegment {
            text: text.to_owned(),
            marked: false,
        }];
    }
    let len = text.len();
    let mut cuts = vec![0usize, len];
    let valid_ranges: Vec<(usize, usize)> = ranges
        .iter()
        .copied()
        .filter(|&(a, b)| {
            a <= len && b <= len && text.is_char_boundary(a) && text.is_char_boundary(b)
        })
        .collect();
    for &(a, b) in &valid_ranges {
        if a > 0 && a < len {
            cuts.push(a);
        }
        if b > 0 && b < len {
            cuts.push(b);
        }
    }
    cuts.sort_unstable();
    cuts.dedup();
    let mut out = Vec::with_capacity(cuts.len().saturating_sub(1));
    for win in cuts.windows(2) {
        let from = win[0];
        let to = win[1];
        if from >= to {
            continue;
        }
        let marked = valid_ranges.iter().any(|&(a, b)| from >= a && to <= b);
        out.push(MarkedSegment {
            text: text[from..to].to_owned(),
            marked,
        });
    }
    out
}

pub fn build_rows(file: &FileDiffModel) -> Vec<DiffRow> {
    let all_lines: Vec<&DiffLine> = file.hunks.iter().flat_map(|h| h.lines.iter()).collect();
    let owned_lines: Vec<DiffLine> = all_lines.iter().map(|l| (*l).clone()).collect();
    let pairs = pair_changed_lines(&owned_lines);

    let mut rows = Vec::new();
    let mut flat_idx = 0usize;
    for (index, hunk) in file.hunks.iter().enumerate() {
        if let Some(label) = separator_label(hunk, index, file.line_numbers) {
            rows.push(DiffRow::Sep { label });
        }
        for line in &hunk.lines {
            let mut ranges = Vec::new();
            if line.kind != DiffKind::Context
                && let Some(partner_idx) = pairs[flat_idx]
            {
                let partner = &owned_lines[partner_idx];
                if line.kind == DiffKind::Del {
                    if let Some(wd) = word_diff(&line.text, &partner.text) {
                        ranges = wd.old;
                    }
                } else if let Some(wd) = word_diff(&partner.text, &line.text) {
                    ranges = wd.new;
                }
            }
            rows.push(DiffRow::Line {
                kind: line.kind,
                old_no: line.old_no,
                new_no: line.new_no,
                segments: mark_line_ranges(&line.text, &ranges),
            });
            flat_idx += 1;
        }
    }
    if file.skipped_after > 0 {
        rows.push(DiffRow::Sep {
            label: format!("⋯ {}", plural(file.skipped_after)),
        });
    }
    rows
}
