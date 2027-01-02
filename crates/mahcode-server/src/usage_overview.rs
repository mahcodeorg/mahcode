//! Usage panel API contract DTOs (E9 Q0).
//!
//! Pure data transfer types and headline selection logic mirroring
//! `frontend/src/api/usage.ts` (tag v1.12.0).

use serde::{Deserialize, Serialize};

/// Supported quota providers in the usage panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UsageProviderId {
    Claude,
    Codex,
    Antigravity,
    #[serde(rename = "opencode-go")]
    OpenCodeGo,
}

impl UsageProviderId {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Claude => "claude",
            Self::Codex => "codex",
            Self::Antigravity => "antigravity",
            Self::OpenCodeGo => "opencode-go",
        }
    }
}

/// Normalized status of a provider's quota snapshot.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UsageStatus {
    Ok,
    Stale,
    RefreshFailed,
    SignInRequired,
    NotConfigured,
}

/// Single quota window (e.g. `5h`, `weekly`) within a provider group.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UsageWindow {
    pub id: String,
    pub label: String,
    pub used_fraction: f64,
    pub resets_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub multiplier: Option<String>,
}

/// Named group of quota windows for a provider.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UsageGroup {
    pub label: String,
    pub windows: Vec<UsageWindow>,
}

/// Reference to the most constrained window shown on the provider row/strip.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UsageHeadline {
    pub group: String,
    pub window_id: String,
}

/// Aggregated usage state for a single provider.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProviderUsage {
    pub id: UsageProviderId,
    pub label: String,
    pub plan: Option<String>,
    pub status: UsageStatus,
    pub message: Option<String>,
    pub fetched_at: Option<String>,
    pub can_refresh: bool,
    pub groups: Vec<UsageGroup>,
    pub headline: Option<UsageHeadline>,
}

/// Response payload for `GET /api/usage` and `POST /api/usage/refresh`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UsageOverview {
    pub providers: Vec<ProviderUsage>,
}

/// Single time-series sample in `GET /api/usage/history`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UsageHistoryPoint {
    pub t: String,
    pub used_fraction: f64,
}

/// Response payload for `GET /api/usage/history`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UsageHistory {
    pub points: Vec<UsageHistoryPoint>,
}

/// WebSocket notification emitted when a provider's usage is refreshed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UsageUpdatedEvent {
    #[serde(rename = "type")]
    pub event_type: String,
    pub provider: UsageProviderId,
}

fn window_duration_rank(id: &str) -> u8 {
    match id {
        "5h" => 0,
        "daily" => 1,
        "weekly" => 2,
        "monthly" => 3,
        _ => 4,
    }
}

/// Pick the headline window: highest `used_fraction`, breaking ties by shortest
/// window duration (`"5h"` < `"daily"` < `"weekly"` < `"monthly"`, unknown last).
pub fn pick_headline(groups: &[UsageGroup]) -> Option<UsageHeadline> {
    let mut best: Option<(&str, &UsageWindow, u8)> = None;

    for group in groups {
        for window in &group.windows {
            let rank = window_duration_rank(&window.id);
            let replace = match best {
                None => true,
                Some((_, best_win, best_rank)) => {
                    window.used_fraction > best_win.used_fraction
                        || (window.used_fraction == best_win.used_fraction && rank < best_rank)
                }
            };
            if replace {
                best = Some((&group.label, window, rank));
            }
        }
    }

    best.map(|(group_label, window, _)| UsageHeadline {
        group: group_label.to_string(),
        window_id: window.id.clone(),
    })
}

#[cfg(test)]
#[path = "usage_overview_tests.rs"]
mod tests;
