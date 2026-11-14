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
}

impl McpStatusCache {
    /// Create an empty cache whose explicit refreshes are rate-limited to one
    /// per `window` per workspace.
    pub fn new(window: Duration) -> Self {
        Self {
            entries: Mutex::new(HashMap::new()),
            window,
        }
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

    fn fresh(&self, workspace: &Path) -> Option<Vec<McpServerStatus>> {
        self.lock()
            .get(&key(workspace))
            .filter(|entry| entry.at.elapsed() < self.window)
            .map(|entry| entry.statuses.clone())
    }

    /// Answer a status read.
    ///
    /// Without `refresh`, returns cached statuses or, when nothing has been
    /// discovered yet, `configured(workspace)` (config parsing only); neither
    /// path calls `discover`. With `refresh`, runs `discover` unless the cache
    /// was filled within the rate-limit window, and records the result.
    pub async fn statuses<D, Fut, C>(
        &self,
        workspace: &Path,
        refresh: bool,
        discover: D,
        configured: C,
    ) -> Vec<McpServerStatus>
    where
        D: FnOnce(PathBuf) -> Fut,
        Fut: Future<Output = Vec<McpServerStatus>>,
        C: FnOnce(&Path) -> Vec<McpServerStatus>,
    {
        if !refresh {
            return self
                .cached(workspace)
                .unwrap_or_else(|| configured(workspace));
        }
        if let Some(statuses) = self.fresh(workspace) {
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
