//! Antigravity quota meter backend.
//!
//! Discovers the local Antigravity `language_server` sidecar, reads its
//! ephemeral HTTPS port and CSRF token from the process command line, and
//! polls `RetrieveUserQuotaSummary` over loopback HTTPS using a self-signed
//! certificate (verification disabled for this loopback request only).
//! Results are kept in an in-process [`AntigravityQuotaCache`] with a 60s TTL
//! and stale-while-revalidate behavior.

#[cfg(any(unix, test))]
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;
#[cfg(any(unix, test))]
use std::time::SystemTime;

use axum::http::StatusCode;
use chrono::{DateTime, SecondsFormat, Utc};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use thiserror::Error;

/// How long a successful quota fetch is considered fresh.
const QUOTA_TTL: Duration = Duration::from_secs(60);

/// How long to wait before retrying a failed discovery when there is no
/// last-known-good value to fall back to.
const DISCOVERY_FAILED_RETRY: Duration = Duration::from_secs(30);

/// JSON-RPC method invoked on the language server.
const QUOTA_METHOD: &str =
    "/exa.language_server_pb.LanguageServerService/RetrieveUserQuotaSummary";

// ---------------------------------------------------------------------------
// Discovery
// ---------------------------------------------------------------------------

/// Discovered `language_server` endpoint: real HTTPS port + CSRF token.
pub type DiscoveredServer = (u16, String);

/// Extract the value of a `--flag` (or `--flag=value`) from a command line.
#[cfg(any(unix, test))]
fn flag_value(line: &str, flag: &str) -> Option<String> {
    let eq_prefix = format!("{}=", flag);
    let mut parts = line.split_whitespace();
    while let Some(part) = parts.next() {
        if part == flag {
            return parts.next().map(|s| s.to_string());
        }
        if let Some(rest) = part.strip_prefix(&eq_prefix) {
            return Some(rest.to_string());
        }
    }
    None
}

/// Parse a single `ps` output line looking for a `language_server` process.
///
/// Returns `(pid, https_port, csrf_token)`. When `--https_server_port` is `0`
/// the caller must resolve the real listening port via [`resolve_real_port`].
#[cfg(any(unix, test))]
fn parse_language_server_line(line: &str) -> Option<(u32, u16, String)> {
    let mut fields = line.split_whitespace();
    let pid: u32 = fields.next()?.parse().ok()?;
    let csrf = flag_value(line, "--csrf_token")?;
    let port: u16 = flag_value(line, "--https_server_port")?.parse().ok()?;
    Some((pid, port, csrf))
}

/// Resolve the real listening HTTPS port for a `language_server` PID.
///
/// On macOS this parses `lsof -nP -iTCP -sTCP:LISTEN -p <pid> -FpPn`. On
/// Linux it falls back to `ss -ltnp` and matches the PID. Only loopback
/// listeners are preferred; any non-zero listener is accepted.
#[cfg(unix)]
async fn resolve_real_port(pid: u32) -> Option<u16> {
    if let Some(port) = resolve_real_port_macos(pid).await {
        return Some(port);
    }
    resolve_real_port_linux(pid).await
}

/// macOS: parse `lsof -nP -a -iTCP -sTCP:LISTEN -p <pid> -FpPn`.
#[cfg(unix)]
async fn resolve_real_port_macos(pid: u32) -> Option<u16> {
    let output = tokio::process::Command::new("lsof")
        .args([
            "-nP",
            "-a",
            "-iTCP",
            "-sTCP:LISTEN",
            "-p",
            &pid.to_string(),
            "-FpPn",
        ])
        .output()
        .await
        .ok()?;
    let text = String::from_utf8_lossy(&output.stdout);
    parse_lsof_listen_ports(&text, pid)
}

/// Parse `lsof -FpPn` output for TCP LISTEN ports belonging to `pid`.
#[cfg(any(unix, test))]
pub(crate) fn parse_lsof_listen_ports(text: &str, pid: u32) -> Option<u16> {
    let mut current_pid: Option<u32> = None;
    let mut ports: Vec<(bool, u16)> = Vec::new();
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix('p') {
            current_pid = rest.parse().ok();
            continue;
        }
        // `f<fd>` and `PTCP` lines carry no address; skip them.
        if line.starts_with('f') || line.starts_with('P') {
            continue;
        }
        if let Some(rest) = line.strip_prefix('n') {
            if current_pid != Some(pid) {
                continue;
            }
            // `n` records look like `127.0.0.1:59555`, `[::1]:6985`, or `*:50553`.
            // Non-socket records (e.g. `n/`, `n->(none)`) lack `:` and must be skipped.
            let Some((host, port_str)) = rest.rsplit_once(':') else {
                continue;
            };
            if let Ok(port) = port_str.parse::<u16>()
                && port != 0
            {
                ports.push((is_loopback_host(host), port));
            }
        }
    }
    prefer_loopback(ports)
}

/// Linux best-effort: parse `ss -ltnp` and match the PID.
#[cfg(unix)]
async fn resolve_real_port_linux(pid: u32) -> Option<u16> {
    let output = tokio::process::Command::new("ss")
        .args(["-ltnp"])
        .output()
        .await
        .ok()?;
    let text = String::from_utf8_lossy(&output.stdout);
    let mut ports: Vec<(bool, u16)> = Vec::new();
    for line in text.lines() {
        // `ss -ltnp` example: `LISTEN 0 127.0.0.1:59555 0.0.0.0:* users:(("language_server",pid=97940,fd=7))`
        if !line.contains(&format!("pid={pid}")) {
            continue;
        }
        // Find the local address column (4th field) and extract port after `:`.
        let mut fields = line.split_whitespace();
        let mut local_addr: Option<&str> = None;
        for _ in 0..4 {
            local_addr = fields.next();
        }
        let Some(addr) = local_addr else {
            continue;
        };
        let Some((host, port_str)) = addr.rsplit_once(':') else {
            continue;
        };
        // Strip any trailing `)` or characters after the port.
        let port_str = port_str.trim_end_matches(|c: char| !c.is_ascii_digit());
        if let Ok(port) = port_str.parse::<u16>()
            && port != 0
        {
            ports.push((is_loopback_host(host), port));
        }
    }
    prefer_loopback(ports)
}

#[cfg(any(unix, test))]
fn is_loopback_host(host: &str) -> bool {
    host == "127.0.0.1" || host == "[::1]" || host == "::1"
}

/// Prefer a loopback listener (`127.0.0.1` or `[::1]`), fall back to the first non-zero port.
#[cfg(any(unix, test))]
fn prefer_loopback(candidates: Vec<(bool, u16)>) -> Option<u16> {
    candidates
        .iter()
        .find(|(is_loopback, _)| *is_loopback)
        .or_else(|| candidates.first())
        .map(|(_, port)| *port)
}

/// Discovery file written by Antigravity `language_server` under
/// `~/.gemini/antigravity/daemon/*.json`.
#[cfg(any(unix, test))]
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct DaemonDiscoveryFile {
    pid: u32,
    #[serde(default)]
    https_port: u16,
    #[serde(default)]
    csrf_token: String,
}

/// Parse a `language_server` daemon discovery JSON file into `(pid, https_port, csrf_token)`.
#[cfg(any(unix, test))]
fn parse_daemon_discovery(contents: &str) -> Option<(u32, u16, String)> {
    let parsed: DaemonDiscoveryFile = serde_json::from_str(contents).ok()?;
    if parsed.pid == 0 || parsed.https_port == 0 || parsed.csrf_token.trim().is_empty() {
        return None;
    }
    Some((parsed.pid, parsed.https_port, parsed.csrf_token))
}

/// Default Antigravity daemon discovery directory (`~/.gemini/antigravity/daemon`).
#[cfg(unix)]
fn default_daemon_dir() -> Option<PathBuf> {
    mahcode_core::platform::home_dir().map(|home| {
        home.join(".gemini")
            .join("antigravity")
            .join("daemon")
    })
}

/// Check whether `pid` is currently running.
#[cfg(unix)]
async fn is_pid_alive(pid: u32) -> bool {
    if pid == 0 {
        return false;
    }
    let Ok(output) = tokio::process::Command::new("ps")
        .args(["-p", &pid.to_string(), "-o", "pid="])
        .output()
        .await
    else {
        return false;
    };
    output.status.success() && !String::from_utf8_lossy(&output.stdout).trim().is_empty()
}

/// Discover a live `language_server` from `dir/*.json` (newest mtime first),
/// verifying each candidate's `pid` via `pid_alive`.
#[cfg(any(unix, test))]
pub(crate) async fn discover_from_daemon_dir<F, Fut>(
    dir: &Path,
    pid_alive: F,
) -> Option<DiscoveredServer>
where
    F: Fn(u32) -> Fut,
    Fut: std::future::Future<Output = bool>,
{
    let mut entries = tokio::fs::read_dir(dir).await.ok()?;
    let mut files: Vec<(SystemTime, PathBuf)> = Vec::new();
    while let Ok(Some(entry)) = entries.next_entry().await {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("json") {
            continue;
        }
        let mtime = entry
            .metadata()
            .await
            .ok()
            .and_then(|m| m.modified().ok())
            .unwrap_or(SystemTime::UNIX_EPOCH);
        files.push((mtime, path));
    }
    files.sort_by_key(|a| std::cmp::Reverse(a.0));

    for (_, path) in files {
        let Ok(contents) = tokio::fs::read_to_string(&path).await else {
            continue;
        };
        let Some((pid, port, csrf)) = parse_daemon_discovery(&contents) else {
            continue;
        };
        if pid_alive(pid).await {
            return Some((port, csrf));
        }
    }
    None
}

/// Discover the Antigravity `language_server` and return its real port + CSRF.
///
/// Prefers the `~/.gemini/antigravity/daemon/*.json` discovery files written by
/// modern `language_server` builds (which no longer pass `--csrf_token` on the
/// command line), falling back to `ps` + `lsof`/`ss` for older builds.
pub async fn discover_language_server() -> Option<DiscoveredServer> {
    #[cfg(not(unix))]
    {
        None
    }
    #[cfg(unix)]
    {
        if let Some(dir) = default_daemon_dir()
            && let Some(server) = discover_from_daemon_dir(&dir, is_pid_alive).await
        {
            return Some(server);
        }

        let output = tokio::process::Command::new("ps")
            .args(["-ax", "-o", "pid=,command="])
            .output()
            .await
            .ok()?;
        let text = String::from_utf8_lossy(&output.stdout);
        for line in text.lines() {
            if !line.contains("language_server") {
                continue;
            }
            let (pid, port, csrf) = match parse_language_server_line(line) {
                Some(t) => t,
                None => continue,
            };
            let real_port = if port == 0 {
                match resolve_real_port(pid).await {
                    Some(p) => p,
                    None => continue,
                }
            } else {
                port
            };
            return Some((real_port, csrf));
        }
        None
    }
}

// ---------------------------------------------------------------------------
// Fetch
// ---------------------------------------------------------------------------

/// Build an HTTP client that trusts the language server's self-signed loopback
/// cert. Certificate verification is disabled for this loopback client ONLY.
fn quota_client() -> Result<Client, QuotaError> {
    Client::builder()
        .danger_accept_invalid_certs(true)
        .danger_accept_invalid_hostnames(true)
        .timeout(Duration::from_secs(10))
        .build()
        .map_err(|e| QuotaError::Client(format!("failed to build HTTP client: {e}")))
}

/// `POST https://127.0.0.1:{port}/.../RetrieveUserQuotaSummary` with the CSRF
/// token. The CSRF token is never logged or persisted.
pub async fn fetch_quota_summary(
    port: u16,
    csrf: &str,
) -> Result<QuotaSummary, QuotaError> {
    let client = quota_client()?;
    let url = format!("https://127.0.0.1:{port}{QUOTA_METHOD}");
    let response = client
        .post(&url)
        .header(reqwest::header::CONTENT_TYPE, "application/json")
        .header("x-codeium-csrf-token", csrf)
        .json(&serde_json::json!({}))
        .send()
        .await
        .map_err(QuotaError::Transport)?;
    let status = response.status();
    let body = response
        .text()
        .await
        .map_err(QuotaError::Transport)?;
    if !status.is_success() {
        return Err(QuotaError::Http(status, body));
    }
    let envelope: QuotaSummaryEnvelope = serde_json::from_str(&body)
        .map_err(QuotaError::Serialization)?;
    Ok(envelope.response)
}

/// Envelope wrapping the real response shape: `{"response": {...}}`.
#[derive(Deserialize)]
struct QuotaSummaryEnvelope {
    response: QuotaSummary,
}

// ---------------------------------------------------------------------------
// Data models
// ---------------------------------------------------------------------------

/// Optional provider-supplied notice, promo, perk, or extra-usage note.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QuotaNote {
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
}

/// Full quota summary returned by the language server.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QuotaSummary {
    pub groups: Vec<QuotaGroup>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<QuotaNote>,
}

/// One group of quota buckets sharing a limit.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QuotaGroup {
    pub display_name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    pub buckets: Vec<QuotaBucket>,
}

/// One time-bounded quota bucket.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QuotaBucket {
    pub bucket_id: String,
    pub display_name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    pub window: String,
    pub remaining_fraction: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reset_time: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub multiplier: Option<String>,
}

// ---------------------------------------------------------------------------
// Snapshot
// ---------------------------------------------------------------------------

/// Serialized view returned by `GET /api/antigravity/quota`.
#[derive(Clone, Debug, Serialize)]
pub struct QuotaSnapshot {
    pub available: bool,
    pub groups: Vec<QuotaGroup>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fetched_at: Option<String>,
    pub stale: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<QuotaNote>,
}

impl QuotaSnapshot {
    pub fn unavailable() -> Self {
        Self {
            available: false,
            groups: Vec::new(),
            fetched_at: None,
            stale: false,
            error: None,
            notes: Vec::new(),
        }
    }

    pub fn unavailable_with_error(error: String) -> Self {
        Self {
            available: false,
            groups: Vec::new(),
            fetched_at: None,
            stale: false,
            error: Some(error),
            notes: Vec::new(),
        }
    }

    pub fn from_summary(summary: QuotaSummary, fetched_at: DateTime<Utc>, stale: bool) -> Self {
        Self::from_summary_with_error(summary, fetched_at, stale, None)
    }

    pub fn from_summary_with_error(
        summary: QuotaSummary,
        fetched_at: DateTime<Utc>,
        stale: bool,
        error: Option<String>,
    ) -> Self {
        Self {
            available: true,
            groups: summary.groups,
            fetched_at: Some(to_rfc3339_utc(fetched_at)),
            stale,
            error,
            notes: summary.notes,
        }
    }
}

/// Render a `DateTime<Utc>` as RFC3339 UTC with a `Z` suffix.
fn to_rfc3339_utc(dt: DateTime<Utc>) -> String {
    dt.to_rfc3339_opts(SecondsFormat::Secs, true)
}

// ---------------------------------------------------------------------------
// Clock (mockable for cache TTL tests)
// ---------------------------------------------------------------------------

/// Source of "now" for the quota cache TTL math.
pub(crate) trait Clock: Send + Sync {
    fn now(&self) -> DateTime<Utc>;
}

/// Real wall-clock used in production.
#[derive(Clone, Copy, Debug)]
pub(crate) struct RealClock;
impl Clock for RealClock {
    fn now(&self) -> DateTime<Utc> {
        Utc::now()
    }
}

// ---------------------------------------------------------------------------
// In-process cache
// ---------------------------------------------------------------------------

struct CacheInner {
    last_good: Option<QuotaSummary>,
    fetched_at: Option<DateTime<Utc>>,
    last_error: Option<String>,
    last_discovery_attempt: Option<DateTime<Utc>>,
}

pub(crate) type BoxFuture<'a, T> =
    std::pin::Pin<Box<dyn std::future::Future<Output = T> + Send + 'a>>;

pub(crate) trait QuotaSource: Send + Sync {
    fn discover(&self) -> BoxFuture<'_, Option<DiscoveredServer>>;
    fn fetch<'a>(
        &'a self,
        port: u16,
        csrf: &'a str,
    ) -> BoxFuture<'a, Result<QuotaSummary, QuotaError>>;
    fn fetch_cli(&self) -> BoxFuture<'_, Result<QuotaSummary, QuotaError>> {
        Box::pin(async { Err(QuotaError::Client("no agy CLI fallback".into())) })
    }
}

#[derive(Clone, Copy, Debug)]
struct RealQuotaSource;

impl QuotaSource for RealQuotaSource {
    fn discover(&self) -> BoxFuture<'_, Option<DiscoveredServer>> {
        Box::pin(discover_language_server())
    }

    fn fetch<'a>(
        &'a self,
        port: u16,
        csrf: &'a str,
    ) -> BoxFuture<'a, Result<QuotaSummary, QuotaError>> {
        Box::pin(fetch_quota_summary(port, csrf))
    }

    fn fetch_cli(&self) -> BoxFuture<'_, Result<QuotaSummary, QuotaError>> {
        Box::pin(crate::antigravity_quota_cli::fetch_cli_quota_summary())
    }
}

/// In-process, account-wide quota cache with a 60s TTL.
///
/// On a successful fetch the value is cached and returned fresh. On a failed
/// fetch the last-known-good value is returned (with `stale: true`) if one
/// exists; otherwise the error is returned. Failed discovery is rate-limited
/// to one attempt per 30s when there is no cached data.
#[derive(Clone)]
pub struct AntigravityQuotaCache {
    inner: Arc<tokio::sync::Mutex<CacheInner>>,
    clock: Arc<dyn Clock>,
    source: Arc<dyn QuotaSource>,
}

impl AntigravityQuotaCache {
    pub fn new() -> Self {
        Self::with_clock(RealClock)
    }

    pub(crate) fn with_clock(clock: impl Clock + 'static) -> Self {
        Self::with_clock_and_source(clock, RealQuotaSource)
    }

    pub(crate) fn with_clock_and_source(
        clock: impl Clock + 'static,
        source: impl QuotaSource + 'static,
    ) -> Self {
        Self {
            inner: Arc::new(tokio::sync::Mutex::new(CacheInner {
                last_good: None,
                fetched_at: None,
                last_error: None,
                last_discovery_attempt: None,
            })),
            clock: Arc::new(clock),
            source: Arc::new(source),
        }
    }

    /// Return the current quota snapshot, refreshing from the language server
    /// (or `agy usage --json` fallback) when the cache is stale or empty. Only
    /// one discovery+fetch runs at a time (the mutex serializes the fetch path).
    pub async fn get(&self) -> QuotaSnapshot {
        self.get_with_force(false).await
    }

    /// Return the in-memory cached snapshot without triggering any fetch or
    /// blocking on an in-flight refresh.
    pub(crate) fn peek_cached(&self) -> Option<QuotaSnapshot> {
        let inner = self.inner.try_lock().ok()?;
        let summary = inner.last_good.as_ref()?;
        let fetched_at = inner.fetched_at?;
        Some(QuotaSnapshot::from_summary(summary.clone(), fetched_at, false))
    }

    /// Return the current quota snapshot. When `force` is `true`, bypasses both
    /// the 60s fresh TTL and the 30s failed-discovery retry gate while keeping
    /// mutex serialization.
    pub async fn get_with_force(&self, force: bool) -> QuotaSnapshot {
        let mut inner = self.inner.lock().await;
        let now = self.clock.now();

        // Fresh cache hit.
        if !force && inner.is_fresh(now) {
            let summary = inner.last_good.clone().expect("fresh implies last_good");
            return QuotaSnapshot::from_summary(summary, inner.fetched_at.expect("fresh"), false);
        }

        // Rate-limit failed discovery when there is no last-known-good to fall back to.
        if !force && inner.last_good.is_none() {
            if let Some(last_attempt) = inner.last_discovery_attempt {
                if now.signed_duration_since(last_attempt)
                    < chrono::TimeDelta::from_std(DISCOVERY_FAILED_RETRY)
                        .expect("duration fits")
                {
                    return QuotaSnapshot::unavailable_with_error(
                        inner.last_error.clone().unwrap_or_default(),
                    );
                }
            }
        }

        inner.last_discovery_attempt = Some(now);

        match self.fetch_from_sources().await {
            Ok(summary) => {
                let fetched_at = now;
                inner.last_good = Some(summary.clone());
                inner.fetched_at = Some(fetched_at);
                inner.last_error = None;
                QuotaSnapshot::from_summary(summary, fetched_at, false)
            }
            Err(err_str) => {
                inner.last_error = Some(err_str.clone());
                if let Some(good) = inner.last_good.clone() {
                    let fetched_at = inner.fetched_at.expect("last_good implies fetched_at");
                    return QuotaSnapshot::from_summary(good, fetched_at, true);
                }
                QuotaSnapshot::unavailable_with_error(err_str)
            }
        }
    }

    async fn fetch_from_sources(&self) -> Result<QuotaSummary, String> {
        if let Some((port, csrf)) = self.source.discover().await {
            match self.source.fetch(port, &csrf).await {
                Ok(summary) => return Ok(summary),
                Err(server_err) => {
                    if let Ok(summary) = self.source.fetch_cli().await {
                        return Ok(summary);
                    }
                    return Err(server_err.to_string());
                }
            }
        }

        self.source.fetch_cli().await.map_err(|cli_err| {
            format!("no Antigravity language_server process found ({cli_err})")
        })
    }
}

impl CacheInner {
    fn is_fresh(&self, now: DateTime<Utc>) -> bool {
        self.last_good.is_some()
            && self
                .fetched_at
                .is_some_and(|fetched_at| now < fetched_at + QUOTA_TTL)
    }
}

impl Default for AntigravityQuotaCache {
    fn default() -> Self {
        Self::new()
    }
}

// ---------------------------------------------------------------------------
// Errors
// ---------------------------------------------------------------------------

/// Errors from discovering or fetching Antigravity quota data.
#[derive(Error, Debug)]
pub enum QuotaError {
    #[error("transport error: {0}")]
    Transport(#[from] reqwest::Error),
    #[error("HTTP {0}: {1}")]
    Http(StatusCode, String),
    #[error("serialization error: {0}")]
    Serialization(#[from] serde_json::Error),
    #[error("client error: {0}")]
    Client(String),
}

#[cfg(test)]
#[path = "antigravity_quota_tests.rs"]
mod antigravity_quota_tests;
