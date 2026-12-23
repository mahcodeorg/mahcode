//! Pure mapping from per-provider [`QuotaSnapshot`]s to [`ProviderUsage`] DTOs.
//!
//! ## Auth Error Mapping
//! Each quota backend reports authentication/sign-in failures in `QuotaSnapshot.error`:
//! - **Claude** (`claude_quota.rs`):
//!   - `"Claude Code is not signed in with a subscription"` (`token_from_credentials`)
//!   - `"Claude OAuth token expired; run `claude` to refresh"` (`token_from_credentials`)
//!   - `"Claude OAuth token missing"` (`token_from_credentials`)
//!   - `"usage endpoint returned HTTP 401"` / `"HTTP 403"` (`fetch_usage`)
//! - **Codex** (`codex_quota.rs`):
//!   - HTTP 401/403 or `"unauthorized"` / `"unauthenticated"` / `"not signed in"` / `"token expired"`
//! - **Antigravity** (`antigravity_quota.rs`, `antigravity_quota_cli.rs`):
//!   - `"HTTP 401: ..."` / `"HTTP 403: ..."` (`QuotaError::Http`)
//!   - CLI or server errors containing `"401"`, `"403"`, `"unauthorized"`,
//!     `"unauthenticated"`, `"not signed in"`, or `"sign in"`
//! - **OpenCode Go** (`opencode_quota.rs`):
//!   - `"usage endpoint returned HTTP 401"` / `"HTTP 403"` (`fetch_usage_and_caps`)

use crate::antigravity_quota::QuotaSnapshot;
use crate::usage_overview::{
    ProviderUsage, UsageGroup, UsageProviderId, UsageStatus, UsageWindow, pick_headline,
};

const MAX_MESSAGE_CHARS: usize = 200;

/// Human-readable display label for each provider.
pub fn provider_label(id: UsageProviderId) -> &'static str {
    match id {
        UsageProviderId::Claude => "Claude",
        UsageProviderId::Codex => "Codex",
        UsageProviderId::Antigravity => "Antigravity",
        UsageProviderId::OpenCodeGo => "OpenCode Go",
    }
}

/// Map a backend bucket `window` string to `(id, label)`.
pub fn map_window(raw: &str) -> (String, String) {
    match raw.trim().to_ascii_lowercase().as_str() {
        "5h" | "five_hour" | "5-hour" | "rolling" => ("5h".to_string(), "5h".to_string()),
        "daily" | "1d" | "24h" => ("daily".to_string(), "Daily".to_string()),
        "weekly" | "seven_day" | "7d" => ("weekly".to_string(), "Weekly".to_string()),
        "monthly" | "30d" => ("monthly".to_string(), "Monthly".to_string()),
        _ => (raw.to_string(), raw.to_string()),
    }
}

/// Determine whether a provider is configured based on its [`QuotaSnapshot`].
///
/// Reuses each quota module's "unavailable / not configured" signal:
/// - `available == true` is always configured.
/// - **Claude**: `available == false` with `None` or `"no Claude Code credentials found"`
///   means not configured; sign-in/expiry/HTTP errors mean configured.
/// - **Codex**: `available == false` with `error: None` means no rollout files found
///   (not configured).
/// - **Antigravity**: `available == false` with `None` or
///   `"no Antigravity language_server process found..."` (without an auth error)
///   means not configured.
/// - **OpenCode Go**: `available == false` with `None` or
///   `"no OpenCode Go provider configured"` means not configured.
pub fn is_configured(id: UsageProviderId, snapshot: &QuotaSnapshot) -> bool {
    if snapshot.available {
        return true;
    }
    let Some(err) = snapshot.error.as_deref() else {
        return false;
    };
    match id {
        UsageProviderId::Claude => !err.contains("no Claude Code credentials found"),
        UsageProviderId::Codex => true,
        UsageProviderId::Antigravity => {
            !(err.starts_with("no Antigravity language_server process found")
                && !is_auth_error(id, err))
        }
        UsageProviderId::OpenCodeGo => !err.contains("no OpenCode Go provider configured"),
    }
}

fn contains_word(haystack: &str, needle: &str) -> bool {
    let bytes = haystack.as_bytes();
    let mut start = 0;
    while let Some(rel) = haystack[start..].find(needle) {
        let idx = start + rel;
        let end = idx + needle.len();
        let left_ok = idx == 0 || !bytes[idx - 1].is_ascii_alphanumeric();
        let right_ok = end == bytes.len() || !bytes[end].is_ascii_alphanumeric();
        if left_ok && right_ok {
            return true;
        }
        start = idx + 1;
    }
    false
}

fn has_http_auth_status(lower: &str) -> bool {
    let has_status_word = lower.contains("http") || lower.contains("status");
    has_status_word && (contains_word(lower, "401") || contains_word(lower, "403"))
}

/// Returns `true` when `err` represents an authentication / sign-in failure
/// for `id`.
pub fn is_auth_error(id: UsageProviderId, err: &str) -> bool {
    let lower = err.to_ascii_lowercase();
    let http_auth = has_http_auth_status(&lower)
        || contains_word(&lower, "unauthorized")
        || contains_word(&lower, "unauthenticated");

    match id {
        UsageProviderId::Claude => {
            http_auth
                || lower.contains("not signed in")
                || lower.contains("token expired")
                || lower.contains("token missing")
        }
        UsageProviderId::Codex => {
            http_auth || lower.contains("not signed in") || lower.contains("token expired")
        }
        UsageProviderId::Antigravity => {
            http_auth || lower.contains("not signed in") || lower.contains("sign-in required")
        }
        UsageProviderId::OpenCodeGo => http_auth,
    }
}

/// Sanitize an error message for display:
/// - Strips anything from `"Bearer"` (case-insensitive) onwards so tokens never leak.
/// - Collapses whitespace/newlines and truncates to [`MAX_MESSAGE_CHARS`] chars.
pub fn sanitize_message(raw: &str) -> Option<String> {
    let lower = raw.to_ascii_lowercase();
    let stripped = match lower.find("bearer") {
        Some(idx) => raw[..idx].trim_end_matches(|c: char| c.is_whitespace() || c == ':'),
        None => raw,
    };

    let collapsed: String = stripped.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.is_empty() {
        return None;
    }

    if collapsed.chars().count() <= MAX_MESSAGE_CHARS {
        return Some(collapsed);
    }

    let truncated: String = collapsed.chars().take(MAX_MESSAGE_CHARS - 3).collect();
    Some(format!("{truncated}..."))
}

fn format_plan_label(raw: &str) -> Option<String> {
    let words: Vec<String> = raw
        .split(|c: char| c == '-' || c == '_' || c.is_whitespace())
        .filter(|part| !part.is_empty())
        .map(|part| {
            let mut chars = part.chars();
            match chars.next() {
                Some(first) => {
                    let mut word = first.to_uppercase().to_string();
                    word.push_str(chars.as_str());
                    word
                }
                None => String::new(),
            }
        })
        .collect();
    if words.is_empty() {
        None
    } else {
        Some(words.join(" "))
    }
}

fn normalize_plan(id: UsageProviderId, configured: bool, plan: Option<String>) -> Option<String> {
    if !configured {
        return None;
    }
    match id {
        UsageProviderId::OpenCodeGo => plan
            .as_deref()
            .and_then(format_plan_label)
            .or_else(|| Some("Go".to_string())),
        UsageProviderId::Claude | UsageProviderId::Codex | UsageProviderId::Antigravity => {
            plan.as_deref().and_then(format_plan_label)
        }
    }
}

fn map_groups(snapshot: &QuotaSnapshot) -> Vec<UsageGroup> {
    snapshot
        .groups
        .iter()
        .filter_map(|group| {
            let windows: Vec<UsageWindow> = group
                .buckets
                .iter()
                .filter_map(|bucket| {
                    if !bucket.remaining_fraction.is_finite() {
                        return None;
                    }
                    let used = (1.0 - bucket.remaining_fraction).clamp(0.0, 1.0);
                    let used_fraction = if used == 0.0 { 0.0 } else { used };
                    let (id, label) = map_window(&bucket.window);
                    Some(UsageWindow {
                        id,
                        label,
                        used_fraction,
                        resets_at: bucket.reset_time.clone(),
                        multiplier: bucket.multiplier.clone(),
                    })
                })
                .collect();

            if windows.is_empty() {
                None
            } else {
                Some(UsageGroup {
                    label: group.display_name.clone(),
                    windows,
                })
            }
        })
        .collect()
}

/// Map a provider's [`QuotaSnapshot`] into the normalized [`ProviderUsage`] DTO.
pub fn provider_usage(
    id: UsageProviderId,
    snapshot: &QuotaSnapshot,
    configured: bool,
    plan: Option<String>,
) -> ProviderUsage {
    let label = provider_label(id).to_string();
    let plan = normalize_plan(id, configured, plan);

    if !configured {
        return ProviderUsage {
            id,
            label,
            plan: None,
            status: UsageStatus::NotConfigured,
            message: Some("Provider is not configured.".to_string()),
            fetched_at: None,
            can_refresh: false,
            groups: Vec::new(),
            headline: None,
        };
    }

    let groups = map_groups(snapshot);
    let has_data = !groups.is_empty();
    let auth_err = snapshot
        .error
        .as_deref()
        .is_some_and(|err| is_auth_error(id, err));

    let status = if auth_err {
        UsageStatus::SignInRequired
    } else if snapshot.error.is_some() {
        if has_data {
            UsageStatus::Stale
        } else {
            UsageStatus::RefreshFailed
        }
    } else if snapshot.stale && has_data {
        UsageStatus::Stale
    } else if !snapshot.available && !has_data {
        UsageStatus::RefreshFailed
    } else {
        UsageStatus::Ok
    };

    let message = match status {
        UsageStatus::Ok => None,
        UsageStatus::NotConfigured => Some("Provider is not configured.".to_string()),
        UsageStatus::SignInRequired => snapshot
            .error
            .as_deref()
            .and_then(sanitize_message)
            .or_else(|| Some("Sign-in required.".to_string())),
        UsageStatus::Stale => snapshot
            .error
            .as_deref()
            .and_then(sanitize_message)
            .or_else(|| Some("Showing cached usage.".to_string())),
        UsageStatus::RefreshFailed => snapshot
            .error
            .as_deref()
            .and_then(sanitize_message)
            .or_else(|| Some("Refresh failed.".to_string())),
    };

    let headline = pick_headline(&groups);

    ProviderUsage {
        id,
        label,
        plan,
        status,
        message,
        fetched_at: snapshot.fetched_at.clone(),
        can_refresh: true,
        groups,
        headline,
    }
}

#[cfg(test)]
#[path = "usage_map_tests.rs"]
mod tests;
