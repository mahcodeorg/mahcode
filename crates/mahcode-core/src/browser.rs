//! `[browser]` settings of `config.toml`, shared by the CLI (parsing), the
//! daemon (transport) and the optional `mahcode-browser` module (enforcement).

use serde::{Deserialize, Serialize};

/// Safety controls for the browser-control module. Every field is optional;
/// the default leaves browser control unrestricted.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct BrowserSettings {
    /// Tools that are not offered to the agent at all, by their Claude in
    /// Chrome name (`javascript_tool`, `read_network_requests`, …) or the
    /// mahcode name without the `browser_` prefix (`javascript`, `network`).
    pub disabled_tools: Vec<String>,
    /// Tools disabled for direct (non-LLM) browser API clients. Kept separate
    /// from `disabled_tools` so model restrictions do not affect trusted
    /// external clients and vice versa.
    pub direct_disabled_tools: Vec<String>,
    /// Allowlisted directories from which direct browser API clients may attach
    /// files via `browser_frame_upload`. Empty denies all direct uploads.
    /// Untrusted project configs cannot widen this list.
    pub direct_upload_dirs: Vec<String>,
    /// When non-empty, only these hosts may be opened or acted on.
    /// `x.com` matches x.com and its subdomains, `*.x.com` only subdomains.
    pub allow_domains: Vec<String>,
    /// Hosts that are never opened or acted on; wins over `allow_domains`.
    pub deny_domains: Vec<String>,
}

impl BrowserSettings {
    /// Combine trusted settings with an untrusted layer (a project's
    /// `.mahcode/config.toml`) so that layer can only tighten them: its
    /// disabled tools and denied domains are added, and its allow list is
    /// used only when the trusted settings allow every domain.
    pub fn tightened_by(&self, untrusted: &BrowserSettings) -> BrowserSettings {
        let union = |base: &[String], extra: &[String]| {
            let mut merged = base.to_vec();
            for item in extra {
                if !merged.contains(item) {
                    merged.push(item.clone());
                }
            }
            merged
        };
        BrowserSettings {
            disabled_tools: union(&self.disabled_tools, &untrusted.disabled_tools),
            direct_disabled_tools: union(
                &self.direct_disabled_tools,
                &untrusted.direct_disabled_tools,
            ),
            direct_upload_dirs: self.direct_upload_dirs.clone(),
            allow_domains: if self.allow_domains.is_empty() {
                untrusted.allow_domains.clone()
            } else {
                self.allow_domains.clone()
            },
            deny_domains: union(&self.deny_domains, &untrusted.deny_domains),
        }
    }
}

#[cfg(test)]
#[path = "browser_tests.rs"]
mod tests;
