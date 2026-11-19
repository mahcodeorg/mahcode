//! Quota meter formatting and rendering for the TUI telemetry panel.

use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};

use crate::theme::TuiTheme;

/// One time-window quota bucket formatted for the telemetry drawer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QuotaBucketDisplay {
    pub label: String,
    pub used_percent: u8,
    pub reset_in: Option<String>,
}

/// One group of quota buckets sharing a limit (e.g. `Gemini Models`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QuotaGroupDisplay {
    pub display_name: String,
    pub buckets: Vec<QuotaBucketDisplay>,
}

/// Provider quota summary shown in the telemetry drawer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QuotaDisplay {
    pub provider_label: String,
    pub groups: Vec<QuotaGroupDisplay>,
    pub stale: bool,
    pub error: Option<String>,
}

/// Returns `"antigravity"`, `"claude"`, or `"opencode"` when `model_id` maps
/// to a daemon quota endpoint.
pub fn quota_provider_for_model(model_id: Option<&str>) -> Option<&'static str> {
    let lower = model_id?.trim().to_ascii_lowercase();
    if lower.starts_with("antigravity/")
        || lower.starts_with("agy/")
        || lower == "antigravity"
        || lower == "agy"
    {
        return Some("antigravity");
    }
    if lower.starts_with("claude-code/")
        || lower.starts_with("claude-cli/")
        || lower == "claude-code"
        || lower == "claude-cli"
    {
        return Some("claude");
    }
    if lower.starts_with("opencode-go/") || lower == "opencode-go" {
        return Some("opencode");
    }
    None
}

/// Human-readable provider title for the `▼ Quota` section.
pub fn quota_provider_label(provider: &str) -> &'static str {
    match provider {
        "antigravity" => "Antigravity",
        "claude" => "Claude",
        "opencode" => "OpenCode Go",
        _ => "Quota",
    }
}

/// Shortens a quota window name (`"5h"` -> `"5-hour"`, `"weekly"` -> `"Weekly"`).
pub fn bucket_window_label(window: &str, fallback_display_name: &str) -> String {
    match window.trim().to_ascii_lowercase().as_str() {
        "5h" => "5-hour".to_string(),
        "weekly" => "Weekly".to_string(),
        "" => fallback_display_name.to_string(),
        _ => fallback_display_name.to_string(),
    }
}

/// Renders the `▼ Quota` section lines for the TUI telemetry drawer.
pub(crate) fn quota_section_lines(
    quota: &QuotaDisplay,
    theme: &TuiTheme,
    width: u16,
) -> Vec<Line<'static>> {
    let section_style = Style::default()
        .fg(theme.accent)
        .add_modifier(Modifier::BOLD);
    let muted = Style::default().fg(theme.text_muted);

    let mut lines = Vec::new();
    let header = if quota.stale {
        format!("▼ Quota · {} (stale)", quota.provider_label)
    } else {
        format!("▼ Quota · {}", quota.provider_label)
    };
    lines.push(Line::from(Span::styled(header, section_style)));

    let has_buckets = quota.groups.iter().any(|g| !g.buckets.is_empty());
    if !has_buckets {
        let msg = quota
            .error
            .as_deref()
            .unwrap_or("Quota unavailable");
        for piece in crate::telemetry::wrap_at_width(msg, usize::from(width.max(1))) {
            lines.push(Line::from(Span::styled(piece, muted)));
        }
        return lines;
    }

    let group_style = Style::default()
        .fg(theme.text_muted)
        .add_modifier(Modifier::BOLD);
    let bar_width = usize::from(width).clamp(12, 24).saturating_sub(6).max(8);
    let mut first_group = true;
    for group in &quota.groups {
        if group.buckets.is_empty() {
            continue;
        }
        if !first_group {
            lines.push(Line::from(""));
        }
        first_group = false;

        let heading = group.display_name.trim().to_uppercase();
        if !heading.is_empty() {
            for piece in crate::telemetry::wrap_at_width(&heading, usize::from(width.max(1))) {
                lines.push(Line::from(Span::styled(piece, group_style)));
            }
        }

        for bucket in &group.buckets {
            let tone_color = if bucket.used_percent >= 85 {
                theme.danger
            } else if bucket.used_percent >= 60 {
                theme.warning
            } else {
                theme.success
            };
            let reset_suffix = bucket
                .reset_in
                .as_deref()
                .map(|r| format!(" · {r}"))
                .unwrap_or_default();
            lines.push(Line::from(vec![
                Span::styled(
                    format!("  {}: ", bucket.label),
                    Style::default().fg(theme.text_primary),
                ),
                Span::styled(
                    format!("{}% used", bucket.used_percent),
                    Style::default().fg(tone_color),
                ),
                Span::styled(reset_suffix, muted),
            ]));

            let filled = (usize::from(bucket.used_percent) * bar_width + 50) / 100;
            let filled = filled.min(bar_width);
            let empty = bar_width.saturating_sub(filled);
            lines.push(Line::from(vec![
                Span::styled("  [", muted),
                Span::styled("█".repeat(filled), Style::default().fg(tone_color)),
                Span::styled("░".repeat(empty), muted),
                Span::styled("]", muted),
            ]));
        }
    }
    lines
}

#[cfg(test)]
#[path = "telemetry_quota_tests.rs"]
mod tests;
