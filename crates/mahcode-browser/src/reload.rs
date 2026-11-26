//! Coordinate reloading connected unpacked extensions across every attached
//! browser (`mahcode browser reload` and post-unpack `mahcode browser install`).

use std::collections::HashSet;
use std::time::{Duration, Instant};

use crate::bridge::{BrowserBridge, ConnectedBrowser};
use crate::process_info::normalize_dir_path;
use crate::protocol::{BrowserInfo, EXTENSION_ID};

/// Default time to wait for a reloaded extension to reconnect with a new host.
pub const DEFAULT_RELOAD_TIMEOUT: Duration = Duration::from_secs(15);
/// Default poll interval while waiting for reconnected hosts.
pub const DEFAULT_RELOAD_POLL: Duration = Duration::from_millis(250);

/// Result of attempting to reload one connected browser's extension.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReloadStatus {
    /// Extension acknowledged reload and reconnected under a new native host.
    Reloaded { after_version: String, new_pid: u32 },
    /// Running extension did not advertise `"reload"` in its `hello` message.
    Unsupported,
    /// Reload was acknowledged, but the browser did not reconnect before the timeout
    /// (for example, Chrome disabled the extension due to a newly added permission).
    NotReconnected { timeout_secs: u64 },
    /// Sending the reload control frame failed.
    Failed(String),
}

/// Per-browser summary returned by [`reload_all`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReloadOutcome {
    pub name: String,
    pub version: String,
    pub browser_pid: Option<u32>,
    pub user_data_dir: Option<String>,
    pub old_pid: u32,
    pub before_version: String,
    pub status: ReloadStatus,
}

impl ReloadOutcome {
    fn from_browser(b: &ConnectedBrowser, status: ReloadStatus) -> Self {
        Self {
            name: b.info.name.clone(),
            version: b.info.version.clone(),
            browser_pid: b.info.browser_pid,
            user_data_dir: b.info.user_data_dir.clone(),
            old_pid: b.info.pid,
            before_version: b.info.extension_version.clone(),
            status,
        }
    }

    fn label(&self) -> String {
        let mut parts = Vec::new();
        if let Some(bpid) = self.browser_pid {
            parts.push(format!("browser_pid {bpid}"));
        }
        if let Some(dir) = self.user_data_dir.as_deref() {
            parts.push(format!("user_data_dir {dir}"));
        }
        let browser = format!("{} {}", self.name, self.version).trim().to_owned();
        if parts.is_empty() {
            browser
        } else {
            format!("{browser} ({})", parts.join(", "))
        }
    }
}

fn same_browser(target: &ConnectedBrowser, candidate: &BrowserInfo) -> bool {
    if candidate.pid == target.info.pid || candidate.extension_version.is_empty() {
        return false;
    }
    if let Some(bpid) = target.info.browser_pid {
        return candidate.browser_pid == Some(bpid);
    }
    if let Some(dir) = target.info.user_data_dir.as_deref() {
        return candidate
            .user_data_dir
            .as_deref()
            .is_some_and(|c| normalize_dir_path(c) == normalize_dir_path(dir));
    }
    candidate.name == target.info.name && candidate.version == target.info.version
}

/// Ask every currently connected browser to reload its unpacked extension and
/// wait up to `timeout` for each browser to reconnect and report its new version.
pub async fn reload_all(
    bridge: &BrowserBridge,
    timeout: Duration,
    poll_interval: Duration,
) -> Vec<ReloadOutcome> {
    let before = bridge.browsers().await;
    if before.is_empty() {
        return Vec::new();
    }

    let mut outcomes: Vec<Option<ReloadOutcome>> = vec![None; before.len()];
    let mut pending: Vec<usize> = Vec::new();

    for (idx, browser) in before.iter().enumerate() {
        if !browser.info.supports_reload() {
            outcomes[idx] = Some(ReloadOutcome::from_browser(browser, ReloadStatus::Unsupported));
            continue;
        }
        match bridge.send_reload(browser).await {
            Ok(()) => pending.push(idx),
            Err(err) => {
                outcomes[idx] = Some(ReloadOutcome::from_browser(
                    browser,
                    ReloadStatus::Failed(err.to_string()),
                ));
            }
        }
    }

    let deadline = Instant::now() + timeout;
    let mut claimed_pids: HashSet<u32> = HashSet::new();
    while !pending.is_empty() && Instant::now() < deadline {
        let remaining = deadline.saturating_duration_since(Instant::now());
        tokio::time::sleep(poll_interval.min(remaining)).await;
        let current = bridge.browsers().await;
        pending.retain(|&idx| {
            let target = &before[idx];
            let matched = current
                .iter()
                .find(|c| !claimed_pids.contains(&c.info.pid) && same_browser(target, &c.info));
            if let Some(reconnected) = matched {
                claimed_pids.insert(reconnected.info.pid);
                outcomes[idx] = Some(ReloadOutcome::from_browser(
                    target,
                    ReloadStatus::Reloaded {
                        after_version: reconnected.info.extension_version.clone(),
                        new_pid: reconnected.info.pid,
                    },
                ));
                false
            } else {
                true
            }
        });
    }

    let timeout_secs = timeout.as_secs().max(1);
    for idx in pending {
        outcomes[idx] = Some(ReloadOutcome::from_browser(
            &before[idx],
            ReloadStatus::NotReconnected { timeout_secs },
        ));
    }
    outcomes.into_iter().flatten().collect()
}

/// Format human-readable CLI output lines for [`reload_all`] outcomes.
pub fn format_reload_report(outcomes: &[ReloadOutcome]) -> Vec<String> {
    if outcomes.is_empty() {
        return vec![format!(
            "No browser is connected — load the extension (id {EXTENSION_ID}) in chrome://extensions first."
        )];
    }
    outcomes
        .iter()
        .map(|o| {
            let label = o.label();
            let before = if o.before_version.is_empty() {
                "unknown"
            } else {
                o.before_version.as_str()
            };
            match &o.status {
                ReloadStatus::Reloaded { after_version, new_pid } => format!(
                    "  ✓ {label}: extension {before} → {after_version} (reloaded, host pid {} → {new_pid})",
                    o.old_pid
                ),
                ReloadStatus::Unsupported => format!(
                    "  ! {label}: running extension {before} does not support automatic reload — click ⟳ once in chrome://extensions (id {EXTENSION_ID}); future updates will reload automatically."
                ),
                ReloadStatus::NotReconnected { timeout_secs } => format!(
                    "  ✗ {label}: was {before}, did not reconnect within {timeout_secs}s — open chrome://extensions (if the update added a permission, Chrome disables the extension until you approve and re-enable it)."
                ),
                ReloadStatus::Failed(reason) => {
                    format!("  ✗ {label}: reload failed ({before}): {reason}")
                }
            }
        })
        .collect()
}
