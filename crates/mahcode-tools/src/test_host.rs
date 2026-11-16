//! In-memory [`ProcessHost`] for unit tests (mahcode-tools must not depend
//! on the server crate that owns the real registry). Like the real registry
//! it keeps logs in files under a unique temp dir, so commands may write
//! them directly.

use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use chrono::Utc;
use mahcode_core::{BackgroundProcess, ProcessHost, ProcessStatus};

pub(crate) struct FakeHost {
    dir: PathBuf,
    processes: Mutex<HashMap<String, BackgroundProcess>>,
    reported: Mutex<HashSet<String>>,
    /// Ids passed to `watch_log`.
    pub(crate) watched: Mutex<HashSet<String>>,
    /// Ids in the order `finish` moved them to a terminal state.
    pub(crate) finished: Mutex<Vec<String>>,
}

impl FakeHost {
    pub(crate) fn shared() -> Arc<Self> {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "mahcode-fake-host-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create fake host dir");
        Arc::new(Self {
            dir,
            processes: Mutex::default(),
            reported: Mutex::default(),
            watched: Mutex::default(),
            finished: Mutex::default(),
        })
    }

    pub(crate) fn log(&self, id: &str) -> String {
        std::fs::read_to_string(self.log_path_for(id)).unwrap_or_default()
    }

    pub(crate) fn all(&self) -> Vec<BackgroundProcess> {
        let mut all: Vec<_> = self.processes.lock().unwrap().values().cloned().collect();
        all.sort_by_key(|p| p.started_at);
        all
    }

    pub(crate) fn was_reported(&self, id: &str) -> bool {
        self.reported.lock().unwrap().contains(id)
    }

    /// Polls until `id` reaches a terminal state or `within` elapses.
    pub(crate) async fn wait_finished(
        &self,
        id: &str,
        within: Duration,
    ) -> Option<BackgroundProcess> {
        let deadline = tokio::time::Instant::now() + within;
        while tokio::time::Instant::now() < deadline {
            if let Some(process) = self.get(id).filter(|p| !p.is_running()) {
                return Some(process);
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        None
    }
}

impl ProcessHost for FakeHost {
    fn register(&self, mut process: BackgroundProcess) -> Result<BackgroundProcess, String> {
        process.log_path = self.log_path_for(&process.id);
        std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&process.log_path)
            .map_err(|e| e.to_string())?;
        self.processes
            .lock()
            .unwrap()
            .insert(process.id.clone(), process.clone());
        Ok(process)
    }

    fn append_output(&self, id: &str, bytes: &[u8]) {
        if self.processes.lock().unwrap().contains_key(id) {
            let mut file = std::fs::OpenOptions::new()
                .append(true)
                .open(self.log_path_for(id))
                .expect("open fake log");
            file.write_all(bytes).expect("append fake log");
        }
    }

    fn watch_log(&self, id: &str) {
        self.watched.lock().unwrap().insert(id.to_string());
    }

    fn finish(
        &self,
        id: &str,
        status: ProcessStatus,
        exit_code: Option<i32>,
    ) -> Option<BackgroundProcess> {
        let mut processes = self.processes.lock().unwrap();
        let process = processes.get_mut(id)?;
        if process.is_running() {
            process.status = status;
            process.exit_code = exit_code;
            process.ended_at = Some(Utc::now());
            self.finished.lock().unwrap().push(id.to_string());
        } else if process.exit_code.is_none() {
            process.exit_code = exit_code;
        }
        Some(process.clone())
    }

    fn get(&self, id: &str) -> Option<BackgroundProcess> {
        self.processes.lock().unwrap().get(id).cloned()
    }

    fn list(&self, session_id: mahcode_core::SessionId) -> Vec<BackgroundProcess> {
        let mut list: Vec<_> = self
            .all()
            .into_iter()
            .filter(|p| p.session_id == session_id)
            .collect();
        list.reverse();
        list
    }

    fn tail(&self, id: &str, max_bytes: usize) -> Option<String> {
        self.get(id)?;
        let log = std::fs::read(self.log_path_for(id)).unwrap_or_default();
        let start = log.len().saturating_sub(max_bytes);
        Some(String::from_utf8_lossy(&log[start..]).into_owned())
    }

    fn kill(&self, id: &str) -> Result<BackgroundProcess, String> {
        let process = self
            .get(id)
            .ok_or_else(|| format!("unknown process {id}"))?;
        if let Some(pgid) = process
            .pid
            .and_then(|pid| i32::try_from(pid).ok())
            .filter(|p| *p > 1)
        {
            // SAFETY: plain signal delivery to a test-owned process group.
            unsafe {
                libc::killpg(pgid, libc::SIGKILL);
            }
        }
        self.finish(id, ProcessStatus::Killed, None)
            .ok_or_else(|| format!("unknown process {id}"))
    }

    fn log_path_for(&self, id: &str) -> PathBuf {
        self.dir.join(format!("{id}.log"))
    }

    fn mark_reported(&self, id: &str) {
        self.reported.lock().unwrap().insert(id.to_string());
    }
}
