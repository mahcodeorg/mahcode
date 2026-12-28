//! Which provider's quota applies to a model, and the rows a snapshot shows. Follows
//! `frontend/src/session/quotaModel.ts`.

use chrono::{DateTime, Utc};

use super::text::{duration_left, parse_time};
use super::types::{Bucket, Quota};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Provider {
    Antigravity,
    Claude,
    Codex,
    OpenCode,
}

impl Provider {
    pub fn of(model: &str) -> Option<Provider> {
        let lower = model.to_lowercase();
        let is = |names: &[&str]| {
            names.iter().any(|n| {
                lower == *n || lower.strip_prefix(n).is_some_and(|r| r.starts_with('/'))
            })
        };
        if is(&["antigravity", "agy"]) {
            Some(Provider::Antigravity)
        } else if is(&["claude-code", "claude-cli"]) {
            Some(Provider::Claude)
        } else if is(&["codex", "codex-cli"]) {
            Some(Provider::Codex)
        } else if is(&["opencode-go"]) {
            Some(Provider::OpenCode)
        } else {
            None
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Provider::Antigravity => "antigravity",
            Provider::Claude => "claude",
            Provider::Codex => "codex",
            Provider::OpenCode => "opencode",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Provider::Antigravity => "Antigravity quota",
            Provider::Claude => "Claude quota",
            Provider::Codex => "Codex quota",
            Provider::OpenCode => "OpenCode Go",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    Good,
    Warn,
    Low,
}

#[derive(Debug, PartialEq)]
pub struct Row {
    pub label: String,
    pub name: String,
    pub description: Option<String>,
    /// Used, 0 to 1.
    pub fraction: f32,
    pub percent: String,
    pub level: Level,
    pub reset_in: Option<String>,
    pub reset_passed: bool,
    pub multiplier: Option<String>,
}

pub fn row(bucket: &Bucket, now: DateTime<Utc>) -> Row {
    let used = 1.0 - bucket.remaining_fraction.clamp(0.0, 1.0);
    let reset = bucket.reset_time.as_deref().and_then(parse_time);
    Row {
        label: match bucket.window.to_lowercase().as_str() {
            "weekly" => "Weekly".to_owned(),
            "5h" => "5-hour".to_owned(),
            _ => bucket.window.clone(),
        },
        name: bucket.display_name.clone(),
        description: bucket.description.clone(),
        fraction: used as f32,
        percent: format!("{}% used", (used * 100.0).round()),
        level: if used >= 0.85 {
            Level::Low
        } else if used >= 0.6 {
            Level::Warn
        } else {
            Level::Good
        },
        reset_in: reset.map(|at| duration_left(at, now)),
        reset_passed: reset.is_some_and(|at| at <= now),
        multiplier: bucket.multiplier.clone(),
    }
}

/// A failed or empty answer does not hide a meter that already has data: the old one is kept
/// and marked stale.
pub fn keep_last_good(previous: Option<&Quota>, next: Quota) -> Quota {
    match previous {
        Some(old) if old.available && !next.available => Quota {
            stale: true,
            error: next.error.or_else(|| old.error.clone()),
            ..old.clone()
        },
        _ => next,
    }
}
