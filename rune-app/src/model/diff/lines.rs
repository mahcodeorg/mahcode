//! Line and word diffing for tool-card diff views (Myers O(ND), git-like hunks).

/// Above this edit distance the middle of the diff degrades to delete-all/insert-all.
pub const MAX_EDIT_DISTANCE: usize = 2000;

pub use super::words::{WordDiff, pair_changed_lines, word_diff};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiffKind {
    Context,
    Add,
    Del,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiffLine {
    pub kind: DiffKind,
    pub text: String,
    /// 1-based line number on the old side (`None` for additions or unknown numbers).
    pub old_no: Option<usize>,
    /// 1-based line number on the new side (`None` for deletions or unknown numbers).
    pub new_no: Option<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hunk {
    pub old_start: usize,
    pub old_lines: usize,
    pub new_start: usize,
    pub new_lines: usize,
    pub lines: Vec<DiffLine>,
    /// Unchanged lines hidden between the previous hunk (or start) and this one; `None` when unknown.
    pub skipped_before: Option<usize>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct DiffStats {
    pub added: usize,
    pub removed: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpKind {
    Eq,
    Del,
    Add,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DiffOp {
    pub op: OpKind,
    pub a: usize,
    pub b: usize,
}

/// Splits text into lines; `\r\n` and `\r` count as `\n`, empty text has no lines,
/// and one trailing newline is ignored.
pub fn split_lines(text: &str) -> Vec<String> {
    if text.is_empty() {
        return Vec::new();
    }
    let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
    let mut lines: Vec<String> = normalized.split('\n').map(str::to_owned).collect();
    if lines.len() > 1 && lines.last().is_some_and(String::is_empty) {
        lines.pop();
    }
    lines
}

/// Myers shortest edit script between two sequences.
/// Changes in each run are ordered deletions first.
pub fn diff_sequence<T: PartialEq>(a: &[T], b: &[T]) -> Vec<DiffOp> {
    let mut start = 0;
    while start < a.len() && start < b.len() && a[start] == b[start] {
        start += 1;
    }
    let mut end_a = a.len();
    let mut end_b = b.len();
    while end_a > start && end_b > start && a[end_a - 1] == b[end_b - 1] {
        end_a -= 1;
        end_b -= 1;
    }
    let mut ops = Vec::with_capacity(start + (a.len() - end_a));
    for i in 0..start {
        ops.push(DiffOp {
            op: OpKind::Eq,
            a: i,
            b: i,
        });
    }
    for m in myers(&a[start..end_a], &b[start..end_b]) {
        ops.push(DiffOp {
            op: m.op,
            a: m.a + start,
            b: m.b + start,
        });
    }
    for i in 0..(a.len() - end_a) {
        ops.push(DiffOp {
            op: OpKind::Eq,
            a: end_a + i,
            b: end_b + i,
        });
    }
    group_changes(ops)
}

fn myers<T: PartialEq>(a: &[T], b: &[T]) -> Vec<DiffOp> {
    let n = a.len();
    let m = b.len();
    if n == 0 || m == 0 {
        return replace_all(n, m);
    }
    let max = n + m;
    let limit = max.min(MAX_EDIT_DISTANCE);
    let offset = (limit + 1) as isize;
    // Only diagonals with parity matching `d` are updated at step `d`, and they only
    // read diagonals of the opposite parity (from step `d - 1`). A single working array
    // of length `2 * limit + 3` therefore suffices without cloning on every step.
    let mut v = vec![0usize; 2 * limit + 3];
    // For each step `d >= 1`, store only the `d` active diagonals from step `d - 1`:
    // `k = -(d-1), -(d-1)+2, ..., d-1` (index `(k + d - 1) / 2`).
    // At MAX_EDIT_DISTANCE = 2000 this uses ~2M entries (~8 MB with `u32` or ~16 MB with `usize`)
    // instead of ~160 MB for full-width snapshots.
    let mut trace: Vec<Vec<u32>> = Vec::with_capacity(limit.min(64) + 1);
    let mut found = false;
    let mut final_d = 0usize;

    for d in 0..=max {
        if d > MAX_EDIT_DISTANCE {
            return replace_all(n, m);
        }
        if d == 0 {
            trace.push(Vec::new());
        } else {
            let prev_d = (d - 1) as isize;
            let mut snap = Vec::with_capacity(d);
            let mut k = -prev_d;
            while k <= prev_d {
                snap.push(v[(offset + k) as usize] as u32);
                k += 2;
            }
            trace.push(snap);
        }
        let di = d as isize;
        let mut k = -di;
        while k <= di {
            let idx = (offset + k) as usize;
            let mut x = if k == -di || (k != di && v[idx - 1] < v[idx + 1]) {
                v[idx + 1]
            } else {
                v[idx - 1] + 1
            };
            let mut y = (x as isize - k) as usize;
            while x < n && y < m && a[x] == b[y] {
                x += 1;
                y += 1;
            }
            v[idx] = x;
            if x >= n && y >= m {
                found = true;
                final_d = d;
                break;
            }
            k += 2;
        }
        if found {
            break;
        }
    }

    let mut ops = Vec::new();
    let mut x = n;
    let mut y = m;
    for d in (0..=final_d).rev() {
        if d == 0 {
            while x > 0 && y > 0 {
                x -= 1;
                y -= 1;
                ops.push(DiffOp {
                    op: OpKind::Eq,
                    a: x,
                    b: y,
                });
            }
            break;
        }
        let tv = &trace[d];
        let di = d as isize;
        let prev_d = di - 1;
        let get_prev = |pk: isize| -> usize { tv[((pk + prev_d) / 2) as usize] as usize };
        let k = x as isize - y as isize;
        let prev_k = if k == -di || (k != di && get_prev(k - 1) < get_prev(k + 1)) {
            k + 1
        } else {
            k - 1
        };
        let prev_x = get_prev(prev_k);
        let prev_y = (prev_x as isize - prev_k) as usize;
        while x > prev_x && y > prev_y {
            x -= 1;
            y -= 1;
            ops.push(DiffOp {
                op: OpKind::Eq,
                a: x,
                b: y,
            });
        }
        if x == prev_x {
            ops.push(DiffOp {
                op: OpKind::Add,
                a: x,
                b: prev_y,
            });
        } else {
            ops.push(DiffOp {
                op: OpKind::Del,
                a: prev_x,
                b: y,
            });
        }
        x = prev_x;
        y = prev_y;
    }
    ops.reverse();
    ops
}

fn replace_all(n: usize, m: usize) -> Vec<DiffOp> {
    let mut ops = Vec::with_capacity(n + m);
    for i in 0..n {
        ops.push(DiffOp {
            op: OpKind::Del,
            a: i,
            b: 0,
        });
    }
    for j in 0..m {
        ops.push(DiffOp {
            op: OpKind::Add,
            a: n,
            b: j,
        });
    }
    ops
}

/// Reorders each contiguous change run so deletions precede insertions (git presentation).
fn group_changes(ops: Vec<DiffOp>) -> Vec<DiffOp> {
    let mut out = Vec::with_capacity(ops.len());
    let mut dels = Vec::new();
    let mut adds = Vec::new();
    for op in ops {
        match op.op {
            OpKind::Eq => {
                out.append(&mut dels);
                out.append(&mut adds);
                out.push(op);
            }
            OpKind::Del => dels.push(op),
            OpKind::Add => adds.push(op),
        }
    }
    out.append(&mut dels);
    out.append(&mut adds);
    out
}

/// Full line diff of two texts with 1-based line numbers starting at `1`.
pub fn diff_lines(old_text: &str, new_text: &str) -> Vec<DiffLine> {
    diff_lines_from(old_text, new_text, 1, 1)
}

/// Full line diff of two texts with 1-based line numbers starting at `old_start`/`new_start`.
pub fn diff_lines_from(
    old_text: &str,
    new_text: &str,
    old_start: usize,
    new_start: usize,
) -> Vec<DiffLine> {
    let a = split_lines(old_text);
    let b = split_lines(new_text);
    diff_sequence(&a, &b)
        .into_iter()
        .map(|op| match op.op {
            OpKind::Eq => DiffLine {
                kind: DiffKind::Context,
                text: a[op.a].clone(),
                old_no: Some(op.a + old_start),
                new_no: Some(op.b + new_start),
            },
            OpKind::Del => DiffLine {
                kind: DiffKind::Del,
                text: a[op.a].clone(),
                old_no: Some(op.a + old_start),
                new_no: None,
            },
            OpKind::Add => DiffLine {
                kind: DiffKind::Add,
                text: b[op.b].clone(),
                old_no: None,
                new_no: Some(op.b + new_start),
            },
        })
        .collect()
}

/// Groups a full diff into hunks with `context` unchanged lines around each change (git default 3).
pub fn to_hunks(lines: &[DiffLine], context: usize) -> Vec<Hunk> {
    let changed: Vec<usize> = lines
        .iter()
        .enumerate()
        .filter(|(_, line)| line.kind != DiffKind::Context)
        .map(|(i, _)| i)
        .collect();
    if changed.is_empty() {
        return Vec::new();
    }
    let mut ranges: Vec<(usize, usize)> = Vec::new();
    for i in changed {
        let from = i.saturating_sub(context);
        let to = (i + context).min(lines.len() - 1);
        if let Some(last) = ranges.last_mut()
            && from <= last.1 + 1
        {
            last.1 = last.1.max(to);
            continue;
        }
        ranges.push((from, to));
    }
    let mut prev_end: Option<usize> = None;
    ranges
        .into_iter()
        .map(|(from, to)| {
            let slice = &lines[from..=to];
            let mut hunk = make_hunk(slice, lines, from);
            hunk.skipped_before = Some(match prev_end {
                None => from,
                Some(pe) => from - (pe + 1),
            });
            prev_end = Some(to);
            hunk
        })
        .collect()
}

fn make_hunk(slice: &[DiffLine], all: &[DiffLine], from: usize) -> Hunk {
    let old_before = all[..from]
        .iter()
        .filter(|l| l.kind != DiffKind::Add)
        .count();
    let new_before = all[..from]
        .iter()
        .filter(|l| l.kind != DiffKind::Del)
        .count();
    let old_lines = slice.iter().filter(|l| l.kind != DiffKind::Add).count();
    let new_lines = slice.iter().filter(|l| l.kind != DiffKind::Del).count();
    let first_old = slice.iter().find_map(|l| l.old_no);
    let first_new = slice.iter().find_map(|l| l.new_no);
    Hunk {
        old_start: if old_lines > 0 {
            first_old.unwrap_or(old_before)
        } else {
            old_before
        },
        old_lines,
        new_start: if new_lines > 0 {
            first_new.unwrap_or(new_before)
        } else {
            new_before
        },
        new_lines,
        lines: slice.to_vec(),
        skipped_before: None,
    }
}

/// Number of hidden unchanged lines after the last hunk.
pub fn trailing_skipped(lines: &[DiffLine], hunks: &[Hunk]) -> usize {
    let Some(last_line) = hunks.last().and_then(|h| h.lines.last()) else {
        return 0;
    };
    let Some(idx) = lines.iter().rposition(|l| l == last_line) else {
        return 0;
    };
    lines.len() - 1 - idx
}

pub fn diff_stats<'a>(lines: impl IntoIterator<Item = &'a DiffLine>) -> DiffStats {
    let mut stats = DiffStats::default();
    for line in lines {
        match line.kind {
            DiffKind::Add => stats.added += 1,
            DiffKind::Del => stats.removed += 1,
            DiffKind::Context => {}
        }
    }
    stats
}
