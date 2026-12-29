//! Pure position-rail model: turns, turn-space ratios, ticks, and day marks.
//! No UI types belong here.

use std::collections::HashSet;

use super::attachments::split_attachments;
use super::rows::{Row, RowKind};

pub const MAX_PREVIEW_CHARS: usize = 44;
pub const MAX_VISIBLE_TICKS: usize = 40;
pub const DAY_LABEL_MIN_GAP: f32 = 22.0;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RailTurn {
    pub row: usize,
    pub key: String,
    pub at: String,
    pub preview: String,
}

fn clamp01(value: f32) -> f32 {
    if !value.is_finite() {
        return 0.0;
    }
    value.clamp(0.0, 1.0)
}

/// Removes sent attachments, collapses whitespace, and cuts on char boundaries with `…`.
pub fn format_preview(raw: &str, max_chars: usize) -> String {
    if raw.is_empty() || max_chars == 0 {
        return String::new();
    }
    let clean = split_attachments(raw).text;
    let collapsed = clean.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.is_empty() {
        return String::new();
    }
    if collapsed.chars().count() <= max_chars {
        return collapsed;
    }
    let keep = max_chars.saturating_sub(1).max(1);
    let mut out: String = collapsed.chars().take(keep).collect();
    while out.ends_with(char::is_whitespace) {
        out.pop();
    }
    out.push('…');
    out
}

/// Extracts turn-starting rows in transcript order.
pub fn turns(rows: &[Row]) -> Vec<RailTurn> {
    let mut out = Vec::new();
    for (row, entry) in rows.iter().enumerate() {
        let (at, raw) = match &entry.kind {
            RowKind::User { text, at, .. } => (at.as_str(), text.as_str()),
            RowKind::Worker(report, at) => (at.as_str(), report.body.as_str()),
            RowKind::Ping { body, at, .. } => (at.as_str(), body.as_str()),
            RowKind::Mailbox(mail, at) => (at.as_str(), mail.body.as_str()),
            RowKind::Mail {
                body,
                at,
                sent: None,
                ..
            } => (at.as_str(), body.as_str()),
            RowKind::Origin { body, at, .. } => (at.as_str(), body.as_str()),
            _ => continue,
        };
        out.push(RailTurn {
            row,
            key: entry.key.clone(),
            at: at.to_owned(),
            preview: format_preview(raw, MAX_PREVIEW_CHARS),
        });
    }
    out
}

/// Normalized position `0.0..=1.0` of turn `i` among `n` turns.
pub fn ratio_of_turn(i: usize, n: usize) -> f32 {
    if n <= 1 {
        return 0.0;
    }
    let last = n - 1;
    clamp01(i.min(last) as f32 / last as f32)
}

/// Nearest turn index for normalized position `ratio` among `n` turns.
pub fn turn_at_ratio(ratio: f32, n: usize) -> usize {
    if n <= 1 {
        return 0;
    }
    let last = n - 1;
    (clamp01(ratio) * last as f32)
        .round()
        .clamp(0.0, last as f32) as usize
}

/// Maps the visible row window to turn space `0.0..=1.0`, matching the rail's ticks and clicks.
pub fn ratio_of_view(
    turns: &[RailTurn],
    rows_len: usize,
    first_visible: usize,
    visible_len: usize,
) -> f32 {
    let n = turns.len();
    if n <= 1 || rows_len == 0 {
        return 0.0;
    }
    let denom = rows_len.saturating_sub(visible_len).max(1) as f32;
    let first = first_visible as f32;
    let p = first + visible_len.saturating_sub(1) as f32 * first / denom;
    if !p.is_finite() {
        return 0.0;
    }
    let first_row = turns[0].row as f32;
    if p <= first_row {
        return 0.0;
    }
    let last = n - 1;
    let last_row = turns[last].row as f32;
    if p >= last_row {
        return 1.0;
    }
    let idx = turns
        .partition_point(|t| (t.row as f32) <= p)
        .saturating_sub(1)
        .min(last.saturating_sub(1));
    let r0 = turns[idx].row as f32;
    let r1 = turns[idx + 1].row as f32;
    let span = r1 - r0;
    let frac = if span > f32::EPSILON {
        ((p - r0) / span).clamp(0.0, 1.0)
    } else {
        0.0
    };
    clamp01((idx as f32 + frac) / last as f32)
}

/// Tick `(turn_index, ratio)` pairs, evenly sampled when `n > max`.
pub fn ticks(n: usize, max: usize) -> Vec<(usize, f32)> {
    if n <= 1 || max == 0 {
        return Vec::new();
    }
    let last = n - 1;
    if n <= max {
        return (0..n).map(|i| (i, i as f32 / last as f32)).collect();
    }
    if max == 1 {
        return vec![(0, 0.0)];
    }
    let mut seen = HashSet::with_capacity(max);
    let mut out = Vec::with_capacity(max);
    for i in 0..max {
        let turn = ((i as f32 / (max - 1) as f32) * last as f32).round() as usize;
        let turn = turn.min(last);
        if seen.insert(turn) {
            out.push((turn, turn as f32 / last as f32));
        }
    }
    out
}

/// First turn of each calendar day, pruned from newest to oldest so labels stay `min_gap` apart.
pub fn day_marks(
    turns: &[RailTurn],
    day_key: impl Fn(&str) -> String,
    track_h: f32,
    min_gap: f32,
) -> Vec<(usize, f32)> {
    let n = turns.len();
    if n == 0 {
        return Vec::new();
    }
    let mut seen_days = HashSet::new();
    let mut candidates = Vec::new();
    for (i, turn) in turns.iter().enumerate() {
        let key = day_key(&turn.at);
        if key.is_empty() || !seen_days.insert(key) {
            continue;
        }
        candidates.push((i, ratio_of_turn(i, n)));
    }
    let mut kept: Vec<(usize, f32)> = Vec::new();
    let h = if track_h.is_finite() {
        track_h.max(0.0)
    } else {
        0.0
    };
    let gap = if min_gap.is_finite() {
        min_gap.max(0.0)
    } else {
        0.0
    };
    for (i, ratio) in candidates.into_iter().rev() {
        let y = ratio * h;
        let too_close = kept.iter().any(|&(_, kr)| (kr * h - y).abs() < gap);
        if !too_close {
            kept.push((i, ratio));
        }
    }
    kept.reverse();
    kept
}
