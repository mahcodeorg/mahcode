//! Daemon-wide cache of the last MCP discovery statuses per workspace.
//!
//! Real discovery connects to every configured server and spawns stdio
//! servers, which on macOS can trigger privacy prompts attributed to the
//! daemon. View-only reads (`GET /api/sessions/{id}/mcp` without `refresh`)
//! therefore answer from this cache, or from configuration parsing alone, and
//! never start a server. Discovery that a session turn performs anyway is
//! recorded here so the read path shows live results without re-running it.

use std::collections::HashMap;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use super::McpServerStatus;

/// Minimum interval between explicit refreshes of one workspace.
pub const REFRESH_WINDOW: Duration = Duration::from_secs(10);

/// `?auto=1` reads re-run discovery once the cached result is older than this.
pub const AUTO_MAX_AGE: Duration = Duration::from_secs(10 * 60);

/// How a status read may use discovery.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadMode {
    /// Cache or config only; never connects or spawns a server.
    Cached,
    /// Discover once when nothing is cached or the cache is older than
    /// [`AUTO_MAX_AGE`]; otherwise answer from the cache. Used when a client
    /// opens a session so the list loads without respawning servers per open.
    Auto,
    /// Explicit "Check now": discover unless refreshed within the window.
    Refresh,
}

/// Status reported for an enabled server that has not been started yet.
pub const NOT_STARTED: &str = "not started";

struct Entry {
    at: Instant,
    statuses: Vec<McpServerStatus>,
}

/// Last discovery statuses keyed by canonical workspace path.
pub struct McpStatusCache {
    entries: Mutex<HashMap<PathBuf, Entry>>,
    window: Duration,
    auto_max_age: Duration,
}

impl McpStatusCache {
    /// Create an empty cache whose explicit refreshes are rate-limited to one
    /// per `window` per workspace.
    pub fn new(window: Duration) -> Self {
        Self {
            entries: Mutex::new(HashMap::new()),
            window,
            auto_max_age: AUTO_MAX_AGE,
        }
    }

    /// Override the age after which [`ReadMode::Auto`] rediscovers (tests).
    pub fn with_auto_max_age(mut self, age: Duration) -> Self {
        self.auto_max_age = age;
        self
    }

    /// The process-wide cache shared by session turns and the HTTP route.
    pub fn global() -> &'static Self {
        static CACHE: OnceLock<McpStatusCache> = OnceLock::new();
        CACHE.get_or_init(|| Self::new(REFRESH_WINDOW))
    }

    /// Record statuses from a discovery that actually ran.
    pub fn record(&self, workspace: &Path, statuses: &[McpServerStatus]) {
        self.lock().insert(
            key(workspace),
            Entry {
                at: Instant::now(),
                statuses: statuses.to_vec(),
            },
        );
    }

    /// Last recorded statuses for `workspace`, regardless of age.
    pub fn cached(&self, workspace: &Path) -> Option<Vec<McpServerStatus>> {
        self.lock()
            .get(&key(workspace))
            .map(|entry| entry.statuses.clone())
    }

    fn younger_than(&self, workspace: &Path, age: Duration) -> Option<Vec<McpServerStatus>> {
        self.lock()
            .get(&key(workspace))
            .filter(|entry| entry.at.elapsed() < age)
            .map(|entry| entry.statuses.clone())
    }

    /// Answer a status read.
    ///
    /// [`ReadMode::Cached`] returns cached statuses or, when nothing has been
    /// discovered yet, `configured(workspace)` (config parsing only); neither
    /// path calls `discover`. [`ReadMode::Auto`] answers from a cache younger
    /// than the auto max age and otherwise discovers. [`ReadMode::Refresh`]
    /// runs `discover` unless the cache was filled within the rate-limit
    /// window. Discovery results are recorded.
    pub async fn statuses<D, Fut, C>(
        &self,
        workspace: &Path,
        mode: ReadMode,
        discover: D,
        configured: C,
    ) -> Vec<McpServerStatus>
    where
        D: FnOnce(PathBuf) -> Fut,
        Fut: Future<Output = Vec<McpServerStatus>>,
        C: FnOnce(&Path) -> Vec<McpServerStatus>,
    {
        let max_age = match mode {
            ReadMode::Cached => {
                return self
                    .cached(workspace)
                    .unwrap_or_else(|| configured(workspace));
            }
            ReadMode::Auto => self.auto_max_age.max(self.window),
            ReadMode::Refresh => self.window,
        };
        if let Some(statuses) = self.younger_than(workspace, max_age) {
            return statuses;
        }
        let statuses = discover(workspace.to_path_buf()).await;
        self.record(workspace, &statuses);
        statuses
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<PathBuf, Entry>> {
        self.entries
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

fn key(workspace: &Path) -> PathBuf {
    std::fs::canonicalize(workspace).unwrap_or_else(|_| workspace.to_path_buf())
}
