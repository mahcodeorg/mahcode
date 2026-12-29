//! Intra-line word diffing and pairing of changed lines inside a change run.

use super::lines::{DiffKind, DiffLine, OpKind, diff_sequence};

/// Above this UTF-16 code-unit length `word_diff` returns `None`.
const MAX_WORD_DIFF_CHARS: usize = 1000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WordDiff {
    /// Byte ranges `(start, end)` on valid UTF-8 boundaries in the old line.
    pub old: Vec<(usize, usize)>,
    /// Byte ranges `(start, end)` on valid UTF-8 boundaries in the new line.
    pub new: Vec<(usize, usize)>,
}

/// Splits a string into `(byte_offset, token)` matching JS `/\w+|\s+|[^\w\s]/g`
/// where `\w` is ASCII `[A-Za-z0-9_]`.
///
/// Differences from JavaScript:
/// - Returned ranges are UTF-8 byte offsets rather than UTF-16 code-unit offsets.
/// - `\s` uses Rust's `char::is_whitespace`, which matches Unicode whitespace (close to JS `\s`,
///   differing only for rare characters such as `\u{FEFF}`).
fn tokenize_words(text: &str) -> Vec<(usize, &str)> {
    let mut tokens = Vec::new();
    let mut iter = text.char_indices().peekable();
    while let Some((start, ch)) = iter.next() {
        if is_ascii_word(ch) {
            let mut end = start + ch.len_utf8();
            while let Some(&(pos, next)) = iter.peek() {
                if is_ascii_word(next) {
                    end = pos + next.len_utf8();
                    iter.next();
                } else {
                    break;
                }
            }
            tokens.push((start, &text[start..end]));
        } else if ch.is_whitespace() {
            let mut end = start + ch.len_utf8();
            while let Some(&(pos, next)) = iter.peek() {
                if next.is_whitespace() {
                    end = pos + next.len_utf8();
                    iter.next();
                } else {
                    break;
                }
            }
            tokens.push((start, &text[start..end]));
        } else {
            tokens.push((start, &text[start..start + ch.len_utf8()]));
        }
    }
    tokens
}

#[inline]
fn is_ascii_word(ch: char) -> bool {
    ch.is_ascii_alphanumeric() || ch == '_'
}

/// Byte ranges that differ between two paired lines, by word tokens.
/// Returns `None` when the lines are too different (< 40% common non-whitespace) or too long
/// (> 1000 UTF-16 code units, matching JavaScript's `string.length`).
pub fn word_diff(old_line: &str, new_line: &str) -> Option<WordDiff> {
    if old_line.encode_utf16().count() > MAX_WORD_DIFF_CHARS
        || new_line.encode_utf16().count() > MAX_WORD_DIFF_CHARS
    {
        return None;
    }
    let tok_a = tokenize_words(old_line);
    let tok_b = tokenize_words(new_line);
    let a: Vec<&str> = tok_a.iter().map(|(_, t)| *t).collect();
    let b: Vec<&str> = tok_b.iter().map(|(_, t)| *t).collect();

    let mut old_ranges = Vec::new();
    let mut new_ranges = Vec::new();
    let mut common = 0usize;
    for op in diff_sequence(&a, &b) {
        match op.op {
            OpKind::Eq => {
                if !a[op.a].trim().is_empty() {
                    common += a[op.a].encode_utf16().count();
                }
            }
            OpKind::Del => {
                let (start, tok) = tok_a[op.a];
                push_range(&mut old_ranges, start, start + tok.len());
            }
            OpKind::Add => {
                let (start, tok) = tok_b[op.b];
                push_range(&mut new_ranges, start, start + tok.len());
            }
        }
    }
    let meaningful = old_line
        .trim()
        .encode_utf16()
        .count()
        .max(new_line.trim().encode_utf16().count());
    if meaningful == 0 || (common as f64) / (meaningful as f64) < 0.4 {
        return None;
    }
    Some(WordDiff {
        old: old_ranges,
        new: new_ranges,
    })
}

fn push_range(ranges: &mut Vec<(usize, usize)>, start: usize, end: usize) {
    if let Some(last) = ranges.last_mut()
        && last.1 == start
    {
        last.1 = end;
        return;
    }
    ranges.push((start, end));
}

/// Pairs deletions with additions inside each change run (i-th removed with i-th added).
/// Returns a vector parallel to `lines` mapping each paired line index to its partner index.
pub fn pair_changed_lines(lines: &[DiffLine]) -> Vec<Option<usize>> {
    let mut pairs = vec![None; lines.len()];
    let mut i = 0;
    while i < lines.len() {
        if lines[i].kind == DiffKind::Context {
            i += 1;
            continue;
        }
        let mut dels = Vec::new();
        let mut adds = Vec::new();
        while i < lines.len() && lines[i].kind == DiffKind::Del {
            dels.push(i);
            i += 1;
        }
        while i < lines.len() && lines[i].kind == DiffKind::Add {
            adds.push(i);
            i += 1;
        }
        for k in 0..dels.len().min(adds.len()) {
            pairs[dels[k]] = Some(adds[k]);
            pairs[adds[k]] = Some(dels[k]);
        }
    }
    pairs
}
