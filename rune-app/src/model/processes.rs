//! Background processes of one session: pure state transitions and display helpers.
//! Ported from `frontend/src/session/processModel.ts`.

use std::collections::{HashMap, HashSet};

use super::wire::BackgroundProcessWire;

/// Rows shown in the overview before "See all".
pub const PROCESS_ROW_LIMIT: usize = 5;

/// Default maximum character count for the muted last-log line in a row.
pub const LAST_LOG_LINE_MAX: usize = 160;

/// Per-session background processes and their latest live output tails.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Processes {
    /// Running first, then newest first.
    pub list: Vec<BackgroundProcessWire>,
    /// Latest output tail per process id (replaced on every `process_output` event).
    pub tails: HashMap<String, String>,
}

/// Visual tone for a background process row or badge.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProcessTone {
    Running,
    Success,
    Failed,
    Lost,
}

/// Slice of processes visible in the overview section.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProcessListView<'a> {
    pub rows: Vec<&'a BackgroundProcessWire>,
    pub total: usize,
    pub running: usize,
    pub failed: usize,
    pub has_more: bool,
}

/// Format a millisecond duration (`0s`, `1m 05s`, `1h 02m`).
pub fn format_duration(ms: i64) -> String {
    let total = ms.max(0) / 1000;
    if total < 60 {
        return format!("{total}s");
    }
    let m = total / 60;
    let s = total % 60;
    if m < 60 {
        return format!("{m}m {s:02}s");
    }
    let h = m / 60;
    format!("{h}h {:02}m", m % 60)
}

fn time_ms(iso: Option<&str>) -> Option<i64> {
    let s = iso?.trim();
    if s.is_empty() {
        return None;
    }
    chrono::DateTime::parse_from_rfc3339(s)
        .ok()
        .map(|dt| dt.timestamp_millis())
}

pub fn is_running(p: &BackgroundProcessWire) -> bool {
    p.status == "running"
}

/// Running processes first, newest first within each group.
pub fn sort(list: &[BackgroundProcessWire]) -> Vec<BackgroundProcessWire> {
    let mut out = list.to_vec();
    sort_in_place(&mut out);
    out
}

pub fn sort_in_place(list: &mut [BackgroundProcessWire]) {
    list.sort_by(|a, b| {
        is_running(b)
            .cmp(&is_running(a))
            .then_with(|| time_ms(Some(&b.started_at)).cmp(&time_ms(Some(&a.started_at))))
    });
}

/// A finished record never goes back to running (an older snapshot racing a finish event).
fn keep_newer(
    prev: Option<&BackgroundProcessWire>,
    next: BackgroundProcessWire,
) -> BackgroundProcessWire {
    if let Some(prev) = prev
        && !is_running(prev)
        && is_running(&next)
    {
        return prev.clone();
    }
    next
}

/// Inserts or replaces one record. Returns `true` when the list changed.
pub fn upsert(state: &mut Processes, process: BackgroundProcessWire) -> bool {
    let pos = state.list.iter().position(|p| p.id == process.id);
    if let Some(i) = pos {
        let prev = &state.list[i];
        if !is_running(prev) && is_running(&process) {
            return false;
        }
        if prev == &process {
            return false;
        }
        state.list[i] = process;
    } else {
        state.list.push(process);
    }
    sort_in_place(&mut state.list);
    true
}

/// Merges a fresh `GET /processes` snapshot: server records win unless the
/// client already saw the process finish; records only known from live events
/// (started after `requested_at_ms`) are kept.
pub fn merge_snapshot(
    state: &mut Processes,
    snapshot: Vec<BackgroundProcessWire>,
    requested_at_ms: Option<i64>,
) {
    let listed: HashSet<&str> = snapshot.iter().map(|p| p.id.as_str()).collect();
    let mut by_id: HashMap<String, BackgroundProcessWire> = state
        .list
        .drain(..)
        .filter(|p| {
            listed.contains(p.id.as_str())
                || requested_at_ms.is_none()
                || !is_running(p)
                || time_ms(Some(&p.started_at)).unwrap_or(0) >= requested_at_ms.unwrap_or(0)
        })
        .map(|p| (p.id.clone(), p))
        .collect();
    for record in snapshot {
        let id = record.id.clone();
        let merged = keep_newer(by_id.get(&id), record);
        by_id.insert(id, merged);
    }
    let mut list: Vec<BackgroundProcessWire> = by_id.into_values().collect();
    sort_in_place(&mut list);
    state.list = list;
}

/// Rows visible in the overview: running first then newest, capped at 5 unless expanded.
pub fn list_view(list: &[BackgroundProcessWire], expanded: bool) -> ProcessListView<'_> {
    list_view_with_limit(list, expanded, PROCESS_ROW_LIMIT)
}

pub fn list_view_with_limit(
    list: &[BackgroundProcessWire],
    expanded: bool,
    limit: usize,
) -> ProcessListView<'_> {
    let mut ordered: Vec<&BackgroundProcessWire> = list.iter().collect();
    ordered.sort_by(|a, b| {
        is_running(b)
            .cmp(&is_running(a))
            .then_with(|| time_ms(Some(&b.started_at)).cmp(&time_ms(Some(&a.started_at))))
    });
    let total = ordered.len();
    let running = ordered.iter().filter(|p| is_running(p)).count();
    let failed = ordered
        .iter()
        .filter(|p| tone(p) == ProcessTone::Failed)
        .count();
    let has_more = total > limit;
    let rows = if expanded {
        ordered
    } else {
        ordered.into_iter().take(limit).collect()
    };
    ProcessListView {
        rows,
        total,
        running,
        failed,
        has_more,
    }
}

/// Wall time so far (running) or total run time (finished); `None` without a start time.
pub fn elapsed_ms(p: &BackgroundProcessWire, now_ms: i64) -> Option<i64> {
    let start = time_ms(Some(&p.started_at))?;
    let end = if is_running(p) {
        now_ms
    } else {
        time_ms(p.ended_at.as_deref())?
    };
    Some((end - start).max(0))
}

/// Short right-hand meta: `6m 12s` while running, `exit 1 · 41s`, `killed · 41s`, `lost`.
pub fn meta(p: &BackgroundProcessWire, now_ms: i64) -> String {
    let elapsed = elapsed_ms(p, now_ms).map(format_duration);
    if is_running(p) {
        return elapsed.unwrap_or_else(|| "running".to_owned());
    }
    let head = if p.status == "exited" {
        match p.exit_code {
            Some(code) => format!("exit {code}"),
            None => "exit ?".to_owned(),
        }
    } else if p.status.is_empty() {
        "unknown".to_owned()
    } else {
        p.status.clone()
    };
    match elapsed {
        Some(el) if p.status != "lost" => format!("{head} · {el}"),
        _ => head,
    }
}

pub fn tone(p: &BackgroundProcessWire) -> ProcessTone {
    if p.status == "running" {
        ProcessTone::Running
    } else if p.status == "lost" {
        ProcessTone::Lost
    } else if p.status == "exited" && p.exit_code == Some(0) {
        ProcessTone::Success
    } else {
        ProcessTone::Failed
    }
}

/// Human status line: `Running`, `Exited 0`, `Exited 1`, `Killed`, `Lost`.
pub fn status_text(p: &BackgroundProcessWire) -> String {
    if p.status == "exited" {
        return match p.exit_code {
            Some(code) => format!("Exited {code}"),
            None => "Exited ?".to_owned(),
        };
    }
    let mut chars = p.status.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => "Unknown".to_owned(),
    }
}

/// Display name of a non-native engine, or `None` for native/empty.
pub fn engine_label(engine: &str) -> Option<&'static str> {
    match engine {
        "antigravity" => Some("Antigravity"),
        "claude_code" => Some("Claude Code"),
        _ => None,
    }
}

/// Strips ANSI escapes and resolves `\r` overwrites (progress bars) to what a terminal would show.
/// Survives cut-off escapes at the start or end, `\r\n`, and invalid pieces without panicking.
pub fn clean_log(text: &str) -> String {
    let mut stripped = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch != '\x1b' {
            stripped.push(ch);
            continue;
        }
        let Some(&next) = chars.peek() else {
            break;
        };
        match next {
            // CSI: ESC [ param* inter* final
            '[' => {
                chars.next();
                while let Some(&c) = chars.peek() {
                    if ('\x30'..='\x3f').contains(&c) {
                        chars.next();
                    } else {
                        break;
                    }
                }
                while let Some(&c) = chars.peek() {
                    if ('\x20'..='\x2f').contains(&c) {
                        chars.next();
                    } else {
                        break;
                    }
                }
                if let Some(&c) = chars.peek()
                    && ('\x40'..='\x7e').contains(&c)
                {
                    chars.next();
                }
            }
            // OSC: ESC ] ... (BEL | ST)
            ']' => {
                chars.next();
                while let Some(c) = chars.next() {
                    if c == '\x07' {
                        break;
                    }
                    if c == '\x1b' {
                        if let Some(&'\\') = chars.peek() {
                            chars.next();
                        }
                        break;
                    }
                }
            }
            // Two-byte escape: ESC [@-Z\\-_]
            '@'..='Z' | '\\'..='_' => {
                chars.next();
            }
            // Stray/invalid ESC: drop only the ESC.
            _ => {}
        }
    }

    let mut out = String::with_capacity(stripped.len());
    for (i, line) in stripped.split('\n').enumerate() {
        if i > 0 {
            out.push('\n');
        }
        let trimmed = line.trim_end_matches('\r');
        let last = trimmed.rsplit('\r').next().unwrap_or("");
        out.push_str(last);
    }
    out
}

/// Last non-empty log line, cleaned, truncated to at most `max` characters (never cuts bytes).
pub fn last_log_line(text: Option<&str>, max: usize) -> String {
    let Some(text) = text else {
        return String::new();
    };
    if text.is_empty() || max == 0 {
        return String::new();
    }
    let cleaned = clean_log(text);
    for line in cleaned.rsplit('\n') {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if trimmed.chars().count() <= max {
            return trimmed.to_owned();
        }
        let mut s: String = trimmed.chars().take(max.saturating_sub(1)).collect();
        s.push('…');
        return s;
    }
    String::new()
}

/// First line of the command, as shown in rows.
pub fn command_label(command: &str) -> String {
    let first = command.split('\n').next().unwrap_or("").trim();
    if first.is_empty() {
        command.trim().to_owned()
    } else {
        first.to_owned()
    }
}
