//! Pure-logic workspace file indexing, caching, and fuzzy matching (§4.6).

use std::cmp::Reverse;
use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use ignore::WalkBuilder;
use serde::{Deserialize, Serialize};

pub const FILE_SEARCH_DEFAULT_LIMIT: usize = 50;
pub const FILE_SEARCH_MAX_LIMIT: usize = 200;
pub const MAX_INDEX_ENTRIES: usize = 200_000;
pub const DEFAULT_CACHE_TTL: Duration = Duration::from_secs(30);

const FULL_BASENAME_BONUS: i64 = 10_000;
const BASE_CHAR_SCORE: i64 = 10;
const CONTIGUOUS_BONUS: i64 = 40;
const WORD_BOUNDARY_BONUS: i64 = 30;
const BASENAME_CHAR_BONUS: i64 = 15;
const EXACT_CASE_BONUS: i64 = 2;
const MAX_DP_QUERY_LEN: usize = 64;
const MAX_DP_PATH_LEN: usize = 512;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FileMatchKind {
    File,
    Dir,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileMatch {
    pub path: String,
    pub kind: FileMatchKind,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WalkResult {
    pub entries: Vec<FileMatch>,
    pub truncated: bool,
}

struct CachedIndex {
    built_at: Instant,
    entries: Arc<Vec<FileMatch>>,
    truncated: bool,
}

type CacheKey = (String, PathBuf);
type ClockFn = Arc<dyn Fn() -> Instant + Send + Sync>;

/// Per-workspace file index cache with configurable TTL and clock.
pub struct FilesIndexCache {
    ttl: Duration,
    clock: ClockFn,
    entries: Mutex<HashMap<CacheKey, CachedIndex>>,
}

impl Default for FilesIndexCache {
    fn default() -> Self {
        Self::new()
    }
}

impl FilesIndexCache {
    pub fn new() -> Self {
        Self::with_ttl_and_clock(DEFAULT_CACHE_TTL, Arc::new(Instant::now))
    }

    pub fn with_ttl_and_clock(ttl: Duration, clock: ClockFn) -> Self {
        Self {
            ttl,
            clock,
            entries: Mutex::new(HashMap::new()),
        }
    }

    pub fn get_cached(&self, workspace_id: &str, root: &Path) -> Option<Arc<Vec<FileMatch>>> {
        let now = (self.clock)();
        let guard = self.entries.lock().unwrap_or_else(|e| e.into_inner());
        let key = (workspace_id.to_string(), root.to_path_buf());
        guard.get(&key).and_then(|cached| {
            if now.saturating_duration_since(cached.built_at) < self.ttl {
                Some(Arc::clone(&cached.entries))
            } else {
                None
            }
        })
    }

    pub fn get_or_build(&self, workspace_id: &str, root: &Path) -> Arc<Vec<FileMatch>> {
        if let Some(cached) = self.get_cached(workspace_id, root) {
            return cached;
        }
        let walked = walk_workspace(root, MAX_INDEX_ENTRIES);
        let arc = Arc::new(walked.entries);
        let built_at = (self.clock)();
        let mut guard = self.entries.lock().unwrap_or_else(|e| e.into_inner());
        guard.insert(
            (workspace_id.to_string(), root.to_path_buf()),
            CachedIndex {
                built_at,
                entries: Arc::clone(&arc),
                truncated: walked.truncated,
            },
        );
        arc
    }

    pub fn is_truncated(&self, workspace_id: &str, root: &Path) -> Option<bool> {
        let guard = self.entries.lock().unwrap_or_else(|e| e.into_inner());
        guard
            .get(&(workspace_id.to_string(), root.to_path_buf()))
            .map(|c| c.truncated)
    }
}

pub fn clamp_limit(limit: Option<usize>) -> usize {
    limit
        .unwrap_or(FILE_SEARCH_DEFAULT_LIMIT)
        .clamp(1, FILE_SEARCH_MAX_LIMIT)
}

/// Walk `root` respecting `.gitignore` (even outside a git repo) and skipping
/// hidden files and `.git/`, collecting both files and directories up to
/// `max_entries`.
pub fn walk_workspace(root: &Path, max_entries: usize) -> WalkResult {
    let mut entries = Vec::new();
    let mut truncated = false;

    if max_entries == 0 || !root.is_dir() {
        return WalkResult {
            entries,
            truncated: max_entries == 0,
        };
    }

    let mut builder = WalkBuilder::new(root);
    builder
        .require_git(false)
        .hidden(true)
        .git_ignore(true)
        .git_global(true)
        .git_exclude(true)
        .filter_entry(|entry| entry.file_name() != ".git");

    for result in builder.build() {
        let Ok(entry) = result else {
            continue;
        };
        if entry.depth() == 0 {
            continue;
        }
        let Some(ft) = entry.file_type() else {
            continue;
        };
        let kind = if ft.is_dir() {
            FileMatchKind::Dir
        } else if ft.is_file() {
            FileMatchKind::File
        } else {
            continue;
        };
        let Ok(rel) = entry.path().strip_prefix(root) else {
            continue;
        };
        let path = to_slash_path(rel);
        if path.is_empty() {
            continue;
        }
        if entries.len() >= max_entries {
            truncated = true;
            break;
        }
        entries.push(FileMatch { path, kind });
    }

    WalkResult { entries, truncated }
}

fn to_slash_path(rel: &Path) -> String {
    rel.components()
        .filter_map(|c| match c {
            Component::Normal(s) => Some(s.to_string_lossy()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("/")
}

/// Filter and rank `entries` for query `q`, returning at most `limit` matches.
pub fn search_entries(entries: &[FileMatch], q: Option<&str>, limit: usize) -> Vec<FileMatch> {
    let limit = limit.clamp(1, FILE_SEARCH_MAX_LIMIT);
    let query = q.map(str::trim).unwrap_or("");

    if query.is_empty() {
        let mut refs: Vec<(usize, &FileMatch)> = entries
            .iter()
            .map(|e| (path_depth(&e.path), e))
            .collect();
        refs.sort_by(|(da, a), (db, b)| da.cmp(db).then_with(|| a.path.cmp(&b.path)));
        return refs.into_iter().take(limit).map(|(_, e)| e.clone()).collect();
    }

    let q_orig: Vec<char> = query.chars().collect();
    let q_lower: Vec<char> = q_orig
        .iter()
        .map(|c| c.to_lowercase().next().unwrap_or(*c))
        .collect();

    let mut scored: Vec<(i64, &FileMatch)> = entries
        .iter()
        .filter_map(|entry| score_path(&q_orig, &q_lower, &entry.path).map(|s| (s, entry)))
        .collect();

    scored.sort_by(|(sa, a), (sb, b)| {
        Reverse(*sa)
            .cmp(&Reverse(*sb))
            .then_with(|| a.path.len().cmp(&b.path.len()))
            .then_with(|| a.path.cmp(&b.path))
    });

    scored
        .into_iter()
        .take(limit)
        .map(|(_, entry)| entry.clone())
        .collect()
}

fn path_depth(path: &str) -> usize {
    path.bytes().filter(|&b| b == b'/').count()
}

fn score_path(q_orig: &[char], q_lower: &[char], path: &str) -> Option<i64> {
    let p_orig: Vec<char> = path.chars().collect();
    let p_lower: Vec<char> = p_orig
        .iter()
        .map(|c| c.to_lowercase().next().unwrap_or(*c))
        .collect();

    if !is_subsequence(q_lower, &p_lower) {
        return None;
    }

    let basename_start = p_orig
        .iter()
        .rposition(|&c| c == '/')
        .map_or(0, |idx| idx + 1);

    let full_score = compute_alignment_score(q_orig, q_lower, &p_orig, &p_lower, 0, basename_start);

    let basename_score = if is_subsequence(q_lower, &p_lower[basename_start..]) {
        let s = compute_alignment_score(
            q_orig,
            q_lower,
            &p_orig,
            &p_lower,
            basename_start,
            basename_start,
        );
        Some(s + FULL_BASENAME_BONUS)
    } else {
        None
    };

    Some(match basename_score {
        Some(bs) => bs.max(full_score),
        None => full_score,
    })
}

fn is_subsequence(needle: &[char], haystack: &[char]) -> bool {
    if needle.is_empty() {
        return true;
    }
    let mut ni = 0;
    for &hc in haystack {
        if hc == needle[ni] {
            ni += 1;
            if ni == needle.len() {
                return true;
            }
        }
    }
    false
}

fn is_word_boundary(p_orig: &[char], idx: usize) -> bool {
    if idx == 0 {
        return true;
    }
    let prev = p_orig[idx - 1];
    matches!(prev, '/' | '_' | '-' | '.' | ' ')
        || (p_orig[idx].is_uppercase() && prev.is_lowercase())
}

fn compute_alignment_score(
    q_orig: &[char],
    q_lower: &[char],
    p_orig: &[char],
    p_lower: &[char],
    start_pi: usize,
    basename_start: usize,
) -> i64 {
    let m = q_lower.len();
    let n = p_lower.len();
    if m == 0 || start_pi >= n {
        return 0;
    }
    if m > MAX_DP_QUERY_LEN || (n - start_pi) > MAX_DP_PATH_LEN {
        return greedy_score(q_orig, q_lower, p_orig, p_lower, start_pi, basename_start);
    }

    let neg_inf = i64::MIN / 4;
    let width = n - start_pi;
    let mut prev_row = vec![neg_inf; width];
    let mut curr_row = vec![neg_inf; width];

    // Base case: qi == 0
    for (offset, slot) in prev_row.iter_mut().enumerate().take(width) {
        let pi = start_pi + offset;
        if p_lower[pi] == q_lower[0] {
            *slot = char_score(q_orig[0], p_orig, pi, basename_start, false);
        }
    }

    for qi in 1..m {
        curr_row.fill(neg_inf);
        let mut best_prev = neg_inf;
        for offset in 0..width {
            let pi = start_pi + offset;
            if p_lower[pi] == q_lower[qi] {
                let non_contig = if best_prev > neg_inf {
                    best_prev + char_score(q_orig[qi], p_orig, pi, basename_start, false)
                } else {
                    neg_inf
                };
                let contig = if offset > 0 && prev_row[offset - 1] > neg_inf {
                    prev_row[offset - 1] + char_score(q_orig[qi], p_orig, pi, basename_start, true)
                } else {
                    neg_inf
                };
                curr_row[offset] = non_contig.max(contig);
            }
            if prev_row[offset] > best_prev {
                best_prev = prev_row[offset];
            }
        }
        std::mem::swap(&mut prev_row, &mut curr_row);
    }

    prev_row.into_iter().max().unwrap_or(0)
}

fn greedy_score(
    q_orig: &[char],
    q_lower: &[char],
    p_orig: &[char],
    p_lower: &[char],
    start_pi: usize,
    basename_start: usize,
) -> i64 {
    let mut score = 0;
    let mut qi = 0;
    let mut last_match: Option<usize> = None;
    for (pi, &p_ch) in p_lower.iter().enumerate().skip(start_pi) {
        if qi < q_lower.len() && p_ch == q_lower[qi] {
            let contiguous = last_match.is_some_and(|prev| prev + 1 == pi);
            score += char_score(q_orig[qi], p_orig, pi, basename_start, contiguous);
            last_match = Some(pi);
            qi += 1;
        }
    }
    score
}

fn char_score(
    q_ch: char,
    p_orig: &[char],
    pi: usize,
    basename_start: usize,
    contiguous: bool,
) -> i64 {
    let mut s = BASE_CHAR_SCORE;
    if contiguous {
        s += CONTIGUOUS_BONUS;
    }
    if is_word_boundary(p_orig, pi) {
        s += WORD_BOUNDARY_BONUS;
    }
    if pi >= basename_start {
        s += BASENAME_CHAR_BONUS;
    }
    if q_ch == p_orig[pi] {
        s += EXACT_CASE_BONUS;
    }
    s
}
