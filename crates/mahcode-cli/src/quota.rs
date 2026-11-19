//! Non-blocking quota fetcher for the TUI telemetry drawer.

use std::time::{Duration, Instant};

use chrono::{DateTime, Utc};
use mahcode_tui::App;
use mahcode_tui::telemetry_quota::{
    QuotaBucketDisplay, QuotaDisplay, QuotaGroupDisplay, bucket_window_label,
    quota_provider_for_model, quota_provider_label,
};
use serde::Deserialize;
use tokio::sync::mpsc::UnboundedSender;

const QUOTA_REFRESH_INTERVAL: Duration = Duration::from_secs(60);

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct WireQuotaBucket {
    display_name: String,
    window: String,
    remaining_fraction: f64,
    #[serde(default)]
    reset_time: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct WireQuotaGroup {
    display_name: String,
    buckets: Vec<WireQuotaBucket>,
}

#[derive(Deserialize)]
struct WireQuotaSnapshot {
    available: bool,
    #[serde(default)]
    groups: Vec<WireQuotaGroup>,
    #[serde(default)]
    stale: bool,
    #[serde(default)]
    error: Option<String>,
}

pub(super) struct QuotaUpdate {
    pub provider: String,
    pub display: QuotaDisplay,
}

pub(super) struct QuotaPoller {
    last_provider: Option<&'static str>,
    last_fetched_at: Option<Instant>,
    in_flight: bool,
    tx: UnboundedSender<QuotaUpdate>,
    client: reqwest::Client,
    base_url: String,
}

impl QuotaPoller {
    pub(super) fn new(
        tx: UnboundedSender<QuotaUpdate>,
        client: reqwest::Client,
        base_url: String,
    ) -> Self {
        Self {
            last_provider: None,
            last_fetched_at: None,
            in_flight: false,
            tx,
            client,
            base_url,
        }
    }

    /// Triggers a background fetch when the active model's quota provider
    /// changes or its 60s refresh interval elapses.
    pub(super) fn sync(&mut self, app: &mut App, force: bool) {
        let provider = quota_provider_for_model(app.active_model.as_deref());
        let Some(provider) = provider else {
            if self.last_provider.is_some() || app.quota_display.is_some() {
                self.last_provider = None;
                self.last_fetched_at = None;
                app.quota_display = None;
            }
            return;
        };

        let provider_changed = self.last_provider != Some(provider);
        let stale = self
            .last_fetched_at
            .is_none_or(|t| t.elapsed() >= QUOTA_REFRESH_INTERVAL);
        if (!force && !provider_changed && !stale) || self.in_flight {
            return;
        }

        if provider_changed {
            app.quota_display = None;
        }
        self.last_provider = Some(provider);
        self.last_fetched_at = Some(Instant::now());
        self.in_flight = true;

        let client = self.client.clone();
        let url = format!("{}/api/{provider}/quota", self.base_url);
        let tx = self.tx.clone();
        tokio::spawn(async move {
            let display = fetch_quota_display(&client, &url, provider).await;
            let _ = tx.send(QuotaUpdate {
                provider: provider.to_string(),
                display,
            });
        });
    }

    pub(super) fn apply(&mut self, app: &mut App, update: QuotaUpdate) {
        self.in_flight = false;
        if quota_provider_for_model(app.active_model.as_deref()) == Some(update.provider.as_str())
        {
            app.quota_display = Some(update.display);
        }
    }
}

async fn fetch_quota_display(
    client: &reqwest::Client,
    url: &str,
    provider: &str,
) -> QuotaDisplay {
    let provider_label = quota_provider_label(provider).to_string();
    let res = match client.get(url).timeout(Duration::from_secs(5)).send().await {
        Ok(res) if res.status().is_success() => res,
        Ok(res) => {
            return QuotaDisplay {
                provider_label,
                groups: Vec::new(),
                stale: false,
                error: Some(format!("HTTP {}", res.status())),
            };
        }
        Err(_) => {
            return QuotaDisplay {
                provider_label,
                groups: Vec::new(),
                stale: false,
                error: Some("Unavailable".to_string()),
            };
        }
    };
    let Ok(snap) = res.json::<WireQuotaSnapshot>().await else {
        return QuotaDisplay {
            provider_label,
            groups: Vec::new(),
            stale: false,
            error: Some("Invalid quota response".to_string()),
        };
    };

    let now = Utc::now();
    let mut groups = Vec::new();
    for group in snap.groups {
        if group.buckets.is_empty() {
            continue;
        }
        let buckets = group
            .buckets
            .into_iter()
            .map(|b| {
                let remaining = b.remaining_fraction.clamp(0.0, 1.0);
                let used_percent = ((1.0 - remaining) * 100.0).round().clamp(0.0, 100.0) as u8;
                QuotaBucketDisplay {
                    label: bucket_window_label(&b.window, &b.display_name),
                    used_percent,
                    reset_in: format_reset_in(b.reset_time.as_deref(), now),
                }
            })
            .collect();
        groups.push(QuotaGroupDisplay {
            display_name: group.display_name,
            buckets,
        });
    }

    QuotaDisplay {
        provider_label,
        groups,
        stale: snap.stale,
        error: if snap.available { None } else { snap.error },
    }
}

fn format_reset_in(reset_time: Option<&str>, now: DateTime<Utc>) -> Option<String> {
    let raw = reset_time?.trim();
    if raw.is_empty() {
        return None;
    }
    let target = DateTime::parse_from_rfc3339(raw).ok()?.with_timezone(&Utc);
    let diff_secs = target.signed_duration_since(now).num_seconds();
    if diff_secs <= 0 {
        return Some("now".to_string());
    }
    if diff_secs < 60 {
        return Some("<1m".to_string());
    }
    let total_mins = diff_secs / 60;
    let days = total_mins / (24 * 60);
    let hours = (total_mins % (24 * 60)) / 60;
    let mins = total_mins % 60;
    if days > 0 {
        Some(if hours > 0 {
            format!("{days}d {hours}h")
        } else {
            format!("{days}d")
        })
    } else if hours > 0 {
        Some(if mins > 0 {
            format!("{hours}h {mins}m")
        } else {
            format!("{hours}h")
        })
    } else {
        Some(format!("{total_mins}m"))
    }
}
