//! Pure status bar, usage strip, usage popover, and usage history view-model helpers.
//! Mirrors `statusBarItems.ts`, `quotaMeter.ts`, `ShellStatusBar.tsx`, `usageModel.ts`,
//! and `usageHistoryModel.ts`.

use std::collections::{HashMap, HashSet};

use chrono::{DateTime, Local, Utc};

use super::overview::text::{ago, date_time, duration_left, from_ms, parse_time};
use super::overview::types::Session;
use super::settings::types::{
    RelayStatus, UsageHistoryPoint, UsageOverview, UsageProviderItem, UsageWindow,
};
use super::sidebar::types::{UsageMode, UsagePrefs};

pub const QUOTA_WARN_AT: f64 = 0.8;
pub const QUOTA_DANGER_AT: f64 = 0.95;
pub const HISTORY_GAP_MS: i64 = 6 * 60 * 60 * 1000;
const DAY_MS: i64 = 24 * 60 * 60 * 1000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StatusBarItemDef {
    pub id: &'static str,
    pub label: &'static str,
}

pub const STATUS_BAR_ITEMS: &[StatusBarItemDef] = &[
    StatusBarItemDef {
        id: "host",
        label: "Host connection",
    },
    StatusBarItemDef {
        id: "sessions",
        label: "Session activity",
    },
    StatusBarItemDef {
        id: "quota",
        label: "Provider quotas",
    },
    StatusBarItemDef {
        id: "processes",
        label: "Background processes",
    },
    StatusBarItemDef {
        id: "relay",
        label: "Relay status",
    },
    StatusBarItemDef {
        id: "branch",
        label: "Git branch",
    },
    StatusBarItemDef {
        id: "version",
        label: "Version",
    },
];

pub fn is_item_visible(hidden: &[String], id: &str) -> bool {
    !hidden.iter().any(|h| h == id)
}

/// New hidden list with `id` flipped; unknown ids are kept out (`statusBarItems.ts`).
pub fn toggle_item(hidden: &[String], id: &str) -> Vec<String> {
    let mut known: Vec<String> = hidden
        .iter()
        .filter(|h| STATUS_BAR_ITEMS.iter().any(|i| i.id == h.as_str()))
        .cloned()
        .collect();
    if !STATUS_BAR_ITEMS.iter().any(|i| i.id == id) {
        return known;
    }
    if let Some(pos) = known.iter().position(|h| h == id) {
        known.remove(pos);
    } else {
        known.push(id.to_owned());
    }
    known
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QuotaTone {
    Ok,
    Warn,
    Danger,
}

pub fn quota_tone(fraction: f64) -> QuotaTone {
    if fraction >= QUOTA_DANGER_AT {
        QuotaTone::Danger
    } else if fraction >= QUOTA_WARN_AT {
        QuotaTone::Warn
    } else {
        QuotaTone::Ok
    }
}

pub fn clamp01(value: f64) -> f64 {
    if !value.is_finite() {
        return 0.0;
    }
    value.clamp(0.0, 1.0)
}

pub fn format_quota_percent(fraction: f64) -> String {
    format!("{}%", (clamp01(fraction) * 100.0).round() as u32)
}

pub fn display_fraction(used: f64, mode: UsageMode) -> f64 {
    let clamped = clamp01(used);
    match mode {
        UsageMode::Left => 1.0 - clamped,
        UsageMode::Used => clamped,
    }
}

pub fn relay_tone(state: &str) -> QuotaTone {
    match state {
        "online" => QuotaTone::Ok,
        "connecting" => QuotaTone::Warn,
        _ => QuotaTone::Danger,
    }
}

pub fn relay_state_label(status: &RelayStatus) -> &str {
    if status.state == "credential_rejected" {
        "rejected"
    } else {
        &status.state
    }
}

/// Counts top-level sessions that are working or need attention (`ShellStatusBar.tsx`).
pub fn session_counts(sessions: &[Session]) -> (usize, usize) {
    let mut working = 0;
    let mut needs_you = 0;
    for s in sessions {
        if s.parent_session_id.is_some() {
            continue;
        }
        if s.attention.is_some() {
            needs_you += 1;
        } else if s.status == "running" {
            working += 1;
        }
    }
    (working, needs_you)
}

pub fn ordered_providers<'a>(
    overview: &'a UsageOverview,
    prefs: &UsagePrefs,
) -> Vec<&'a UsageProviderItem> {
    let hidden: HashSet<&str> = prefs.hidden.iter().map(String::as_str).collect();
    let rank: HashMap<&str, usize> = prefs
        .order
        .iter()
        .enumerate()
        .map(|(idx, id)| (id.as_str(), idx))
        .collect();

    let mut visible: Vec<&UsageProviderItem> = overview
        .providers
        .iter()
        .filter(|p| !hidden.contains(p.id.as_str()))
        .collect();
    visible.sort_by_key(|p| rank.get(p.id.as_str()).copied().unwrap_or(usize::MAX));

    let configured: Vec<&UsageProviderItem> = visible
        .iter()
        .copied()
        .filter(|p| p.status != "not_configured")
        .collect();
    if configured.is_empty() {
        visible
    } else {
        configured
    }
}

pub fn headline_window(provider: &UsageProviderItem) -> Option<&UsageWindow> {
    let headline = provider.headline.as_ref()?;
    let group = provider.groups.iter().find(|g| g.label == headline.group)?;
    group.windows.iter().find(|w| w.id == headline.window_id)
}

pub fn status_text(status: &str) -> &'static str {
    match status {
        "ok" => "OK",
        "stale" => "Stale",
        "refresh_failed" => "Refresh failed",
        "sign_in_required" => "Sign-in expired",
        "not_configured" => "Not configured",
        _ => "Unknown",
    }
}

pub fn reset_in(resets_at: Option<&str>, now: DateTime<Utc>) -> Option<String> {
    let at = parse_time(resets_at?)?;
    Some(duration_left(at, now))
}

pub fn updated_label(fetched_at: Option<&str>, now: DateTime<Utc>) -> Option<String> {
    let at = parse_time(fetched_at?)?;
    let text = ago(at, now);
    if text == "just now" {
        Some("Updated just now".to_owned())
    } else {
        Some(format!("Updated {text}"))
    }
}

pub fn short_group_label(label: &str) -> String {
    let trimmed = label.trim();
    let stripped =
        if trimmed.len() >= 7 && trimmed[trimmed.len() - 7..].eq_ignore_ascii_case(" models") {
            trimmed[..trimmed.len() - 7].trim_end()
        } else {
            trimmed
        };
    if stripped.eq_ignore_ascii_case("claude and gpt") {
        "Claude/GPT".to_owned()
    } else {
        stripped.to_owned()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct UsageGroupSummaryItem {
    pub label: String,
    pub used_fraction: f64,
    pub display_fraction: f64,
    pub percent: String,
    pub tone: QuotaTone,
}

pub fn group_summary(provider: &UsageProviderItem, mode: UsageMode) -> Vec<UsageGroupSummaryItem> {
    if provider.groups.len() <= 1
        || provider
            .groups
            .iter()
            .any(|g| g.label.trim().eq_ignore_ascii_case("all models"))
    {
        return Vec::new();
    }
    let mut items = Vec::new();
    for group in &provider.groups {
        let Some(worst) = group.windows.iter().max_by(|a, b| {
            clamp01(a.used_fraction)
                .partial_cmp(&clamp01(b.used_fraction))
                .unwrap_or(std::cmp::Ordering::Equal)
        }) else {
            continue;
        };
        let used = clamp01(worst.used_fraction);
        let shown = display_fraction(used, mode);
        items.push(UsageGroupSummaryItem {
            label: short_group_label(&group.label),
            used_fraction: used,
            display_fraction: shown,
            percent: format_quota_percent(shown),
            tone: quota_tone(used),
        });
    }
    items
}

pub fn default_history_selection(overview: &UsageOverview, prefs: &UsagePrefs) -> (String, String) {
    let ordered = ordered_providers(overview, prefs);
    let candidates: Vec<&UsageProviderItem> = if ordered.is_empty() {
        overview.providers.iter().collect()
    } else {
        ordered
    };
    for provider in &candidates {
        if let Some(hw) = headline_window(provider) {
            return (provider.id.clone(), hw.id.clone());
        }
        for group in &provider.groups {
            if let Some(win) = group.windows.first() {
                return (provider.id.clone(), win.id.clone());
            }
        }
    }
    let id = candidates
        .first()
        .map(|p| p.id.clone())
        .unwrap_or_else(|| "claude".to_owned());
    (id, "5h".to_owned())
}

#[derive(Clone, Debug, PartialEq)]
pub struct ChartPoint {
    pub x: f32,
    pub y: f32,
    pub t_ms: i64,
    pub used_fraction: f64,
    pub display_fraction: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct UsageHistorySummary {
    pub latest: Option<f64>,
    pub peak: Option<f64>,
    pub average: Option<f64>,
}

pub fn filter_history_range(
    points: &[UsageHistoryPoint],
    days: u32,
    now_ms: i64,
) -> Vec<(i64, f64)> {
    let cutoff = now_ms - i64::from(days) * DAY_MS;
    let mut parsed: Vec<(i64, f64)> = points
        .iter()
        .filter_map(|p| {
            let t_ms = parse_time(&p.t)?.timestamp_millis();
            if t_ms >= cutoff && t_ms <= now_ms {
                Some((t_ms, clamp01(p.used_fraction)))
            } else {
                None
            }
        })
        .collect();
    parsed.sort_by_key(|(t, _)| *t);
    parsed
}

pub fn history_summary(points: &[(i64, f64)]) -> UsageHistorySummary {
    if points.is_empty() {
        return UsageHistorySummary {
            latest: None,
            peak: None,
            average: None,
        };
    }
    let latest = points.last().map(|(_, f)| *f);
    let mut peak = 0.0_f64;
    let mut sum = 0.0_f64;
    for &(_, f) in points {
        peak = peak.max(f);
        sum += f;
    }
    UsageHistorySummary {
        latest,
        peak: Some(peak),
        average: Some(sum / points.len() as f64),
    }
}

pub fn build_chart_segments(
    points: &[(i64, f64)],
    width: f32,
    height: f32,
    mode: UsageMode,
    from_ms: i64,
    to_ms: i64,
) -> Vec<Vec<ChartPoint>> {
    if points.is_empty() || width <= 0.0 || height <= 0.0 {
        return Vec::new();
    }
    let span = (to_ms - from_ms) as f64;
    let mut segments: Vec<Vec<ChartPoint>> = Vec::new();
    let mut prev_t: Option<i64> = None;
    for &(t_ms, used) in points {
        let x_ratio = if span > 0.0 {
            clamp01((t_ms - from_ms) as f64 / span)
        } else {
            0.5
        };
        let shown = display_fraction(used, mode);
        let pt = ChartPoint {
            x: (x_ratio as f32) * width,
            y: ((1.0 - shown) as f32) * height,
            t_ms,
            used_fraction: used,
            display_fraction: shown,
        };
        let is_break = prev_t.is_none_or(|p| t_ms - p > HISTORY_GAP_MS);
        if is_break {
            segments.push(vec![pt]);
        } else if let Some(last) = segments.last_mut() {
            last.push(pt);
        }
        prev_t = Some(t_ms);
    }
    segments
}

pub fn format_axis_date(ms: i64) -> String {
    from_ms(ms)
        .map(|dt| dt.with_timezone(&Local).format("%b %-d").to_string())
        .unwrap_or_default()
}

pub fn format_tooltip_time(ms: i64) -> String {
    from_ms(ms).map(date_time).unwrap_or_default()
}
