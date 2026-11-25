//! `[browser]` safety policy: tools switched off in config and the domain
//! allow/deny lists. Enforced in the daemon before anything reaches the
//! extension, so a compromised or confused page cannot opt out of it.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};

use mahcode_core::BrowserSettings;

use crate::tools::{direct_tool_spec, remote_name};

/// One `allow_domains` / `deny_domains` entry.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Rule {
    /// `x.com`: x.com itself and every subdomain.
    Domain(String),
    /// `*.x.com`: subdomains of x.com, not x.com itself.
    Subdomains(String),
}

impl Rule {
    fn parse(raw: &str) -> Option<Self> {
        let raw = raw.trim();
        if let Some(rest) = raw.strip_prefix("*.") {
            return normalize_host(rest).map(Rule::Subdomains);
        }
        // Tolerate a pasted URL (`https://x.com/path`) as well as a bare host.
        let host = if raw.contains("://") { host_of(raw)? } else { normalize_host(raw)? };
        Some(Rule::Domain(host))
    }

    fn matches(&self, host: &str) -> bool {
        match self {
            Rule::Domain(d) => host == d || is_subdomain(host, d),
            Rule::Subdomains(d) => is_subdomain(host, d),
        }
    }
}

fn is_subdomain(host: &str, domain: &str) -> bool {
    host.len() > domain.len() + 1
        && host.ends_with(domain)
        && host.as_bytes()[host.len() - domain.len() - 1] == b'.'
}

/// Lowercase, strip a trailing dot and the port; `None` when empty.
fn normalize_host(raw: &str) -> Option<String> {
    let raw = raw.trim();
    let host = if let Some(rest) = raw.strip_prefix('[') {
        // IPv6 literal: keep the brackets' content.
        rest.split(']').next().unwrap_or_default()
    } else {
        raw.split(':').next().unwrap_or_default()
    };
    let host = host.trim_end_matches('.').to_ascii_lowercase();
    (!host.is_empty()).then_some(host)
}

/// Host of an `http(s)://` URL (userinfo and port removed).
fn host_of(url: &str) -> Option<String> {
    let (_, rest) = url.split_once("://")?;
    // Browsers treat `\` like `/` in http(s) URLs, so it ends the authority too.
    let authority = rest.split(['/', '\\', '?', '#']).next().unwrap_or_default();
    let authority = authority.rsplit('@').next().unwrap_or_default();
    normalize_host(authority)
}

/// Allow/deny lists from `[browser]`. Empty lists allow everything.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DomainPolicy {
    allow: Vec<Rule>,
    deny: Vec<Rule>,
}

impl DomainPolicy {
    pub fn new(allow: &[String], deny: &[String]) -> Self {
        let parse = |list: &[String]| -> Vec<Rule> {
            list.iter()
                .filter_map(|raw| {
                    let rule = Rule::parse(raw);
                    if rule.is_none() {
                        tracing::warn!(entry = %raw, "ignoring empty [browser] domain entry");
                    }
                    rule
                })
                .collect()
        };
        Self { allow: parse(allow), deny: parse(deny) }
    }

    /// Whether any rule is configured (otherwise checks are skipped).
    pub fn is_active(&self) -> bool {
        !self.allow.is_empty() || !self.deny.is_empty()
    }

    /// `Err(message)` when `url` may not be opened or acted on. A URL
    /// without a scheme is treated as `https://` (as `navigate` does).
    /// `about:blank` (fresh tabs) is always allowed; other non-http(s)
    /// schemes (`file:`, `data:`, `javascript:`, `chrome:`) are denied
    /// whenever an allow list is set.
    pub fn check(&self, url: &str) -> Result<(), String> {
        let url = url.trim();
        if url.is_empty() || url.eq_ignore_ascii_case("about:blank") {
            return Ok(());
        }
        let scheme = scheme_of(url);
        let host = match scheme.as_deref() {
            None => normalize_host(url.split(['/', '\\', '?', '#']).next().unwrap_or_default()),
            Some("http" | "https") => host_of(url),
            // Wrappers around another URL: judge the inner one.
            Some(s @ ("view-source" | "blob")) => return self.check(&url[s.len() + 1..]),
            Some(other) => {
                return if self.allow.is_empty() { Ok(()) } else { Err(blocked(&format!("{other}:"))) };
            }
        };
        let Some(host) = host else {
            return if self.allow.is_empty() { Ok(()) } else { Err(blocked(url)) };
        };
        if self.deny.iter().any(|r| r.matches(&host)) {
            return Err(blocked(&host));
        }
        if !self.allow.is_empty() && !self.allow.iter().any(|r| r.matches(&host)) {
            return Err(blocked(&host));
        }
        Ok(())
    }
}

/// The error text the agent sees for a blocked host.
pub fn blocked(what: &str) -> String {
    format!("blocked by browser.deny_domains/allow_domains: {what}")
}

/// Lowercased scheme, if `url` starts with `scheme:` (and is not `host:port`).
fn scheme_of(url: &str) -> Option<String> {
    let (scheme, rest) = url.split_once(':')?;
    let valid = scheme.chars().next().is_some_and(|c| c.is_ascii_alphabetic())
        && scheme.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '.' | '-'));
    // `example.com:8080/x` has a "scheme" that is really a host.
    let host_port = rest.chars().next().is_some_and(|c| c.is_ascii_digit());
    (valid && !host_port).then(|| scheme.to_ascii_lowercase())
}

/// Everything `[browser]` configures, resolved for enforcement.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BrowserPolicy {
    pub domains: DomainPolicy,
    /// Extension (Claude in Chrome) names of tools disabled for model turns.
    disabled: BTreeSet<&'static str>,
    /// Extension names of tools disabled for direct (non-LLM) API calls.
    direct_disabled: BTreeSet<&'static str>,
    /// Allowlisted directories from which direct API clients may upload files.
    direct_upload_dirs: Vec<PathBuf>,
}

fn expand_home(raw: &str) -> PathBuf {
    let trimmed = raw.trim();
    if let Some(rest) = trimmed.strip_prefix("~/")
        && let Ok(home) = std::env::var("HOME")
    {
        return PathBuf::from(home).join(rest);
    }
    PathBuf::from(trimmed)
}

impl BrowserPolicy {
    pub fn from_settings(settings: &BrowserSettings) -> Self {
        let mut disabled = BTreeSet::new();
        for name in &settings.disabled_tools {
            match remote_name(name) {
                Some(remote) => {
                    disabled.insert(remote);
                }
                None => tracing::warn!(tool = %name, "unknown tool in browser.disabled_tools"),
            }
        }
        let mut direct_disabled = BTreeSet::new();
        for name in &settings.direct_disabled_tools {
            match remote_name(name).or_else(|| direct_tool_spec(name).map(|spec| spec.remote)) {
                Some(remote) => {
                    direct_disabled.insert(remote);
                }
                None => tracing::warn!(tool = %name, "unknown tool in browser.direct_disabled_tools"),
            }
        }
        let direct_upload_dirs = settings
            .direct_upload_dirs
            .iter()
            .map(|raw| raw.trim())
            .filter(|raw| !raw.is_empty())
            .map(expand_home)
            .collect();
        Self {
            domains: DomainPolicy::new(&settings.allow_domains, &settings.deny_domains),
            disabled,
            direct_disabled,
            direct_upload_dirs,
        }
    }

    /// Whether the tool with this extension name is switched off for model turns.
    pub fn is_disabled(&self, remote: &str) -> bool {
        self.disabled.contains(remote)
    }

    /// Whether the tool with this extension name is switched off for direct API calls.
    pub fn is_direct_disabled(&self, remote: &str) -> bool {
        self.direct_disabled.contains(remote)
    }

    /// Validate and canonicalize file paths for direct-client uploads against
    /// `[browser].direct_upload_dirs`. Fails closed when no directories are configured.
    pub fn check_direct_upload_paths(&self, paths: &[String]) -> Result<Vec<String>, String> {
        if paths.is_empty() {
            return Err("at least one file path is required for upload".into());
        }
        if self.direct_upload_dirs.is_empty() {
            return Err(
                "browser.direct_upload_dirs is not configured; direct file uploads are denied"
                    .into(),
            );
        }
        let allowed_roots: Vec<PathBuf> = self
            .direct_upload_dirs
            .iter()
            .filter_map(|dir| std::fs::canonicalize(dir).ok())
            .filter(|dir| dir.is_dir())
            .collect();
        if allowed_roots.is_empty() {
            return Err(
                "no existing allowlisted directory found in browser.direct_upload_dirs".into(),
            );
        }
        let mut canonical_paths = Vec::with_capacity(paths.len());
        for raw in paths {
            let trimmed = raw.trim();
            if trimmed.is_empty() || !Path::new(trimmed).is_absolute() {
                return Err(format!(
                    "upload path must be an absolute path under browser.direct_upload_dirs: {raw}"
                ));
            }
            let canonical = std::fs::canonicalize(trimmed).map_err(|_| {
                format!("upload path does not exist or cannot be resolved: {trimmed}")
            })?;
            if !canonical.is_file() {
                return Err(format!("upload path is not a regular file: {trimmed}"));
            }
            if !allowed_roots.iter().any(|root| canonical.starts_with(root)) {
                return Err(format!(
                    "upload path is outside browser.direct_upload_dirs: {trimmed}"
                ));
            }
            canonical_paths.push(canonical.to_string_lossy().into_owned());
        }
        Ok(canonical_paths)
    }

    /// Derived policy for direct (non-LLM) API calls: preserves all domain
    /// rules (`allow_domains` / `deny_domains`) and `direct_upload_dirs` while
    /// enforcing `direct_disabled_tools` instead of model-only `disabled_tools`.
    pub fn for_direct_client(&self) -> Self {
        Self {
            domains: self.domains.clone(),
            disabled: self.direct_disabled.clone(),
            direct_disabled: self.direct_disabled.clone(),
            direct_upload_dirs: self.direct_upload_dirs.clone(),
        }
    }
}

static POLICY: RwLock<Option<Arc<BrowserPolicy>>> = RwLock::new(None);

/// Install the daemon-wide policy (called once at daemon start).
pub fn configure(settings: &BrowserSettings) {
    let policy = Arc::new(BrowserPolicy::from_settings(settings));
    *POLICY.write().expect("browser policy lock") = Some(policy);
}

/// The daemon-wide policy; unrestricted until [`configure`] runs.
pub fn policy() -> Arc<BrowserPolicy> {
    POLICY.read().expect("browser policy lock").clone().unwrap_or_default()
}
