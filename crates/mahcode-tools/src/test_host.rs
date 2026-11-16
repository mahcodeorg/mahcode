//! In-memory [`ProcessHost`] for unit tests (mahcode-tools must not depend
//! on the server crate that owns the real registry).

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use chrono::Utc;
use mahcode_core::{BackgroundProcess, ProcessHost, ProcessStatus};

#[derive(Default)]
pub(crate) struct FakeHost {
    processes: Mutex<HashMap<String, (BackgroundProcess, Vec<u8>)>>,
    reported: Mutex<HashSet<String>>,
    /// Ids in the order `finish` moved them to a terminal state.
    pub(crate) finished: Mutex<Vec<String>>,
}

impl FakeHost {
    pub(crate) fn shared() -> Arc<Self> {
        Arc::new(Self::default())
    }

    pub(crate) fn log(&self, id: &str) -> String {
        self.processes
            .lock()
            .unwrap()
            .get(id)
            .map(|(_, log)| String::from_utf8_lossy(log).into_owned())
            .unwrap_or_default()
    }

    pub(crate) fn all(&self) -> Vec<BackgroundProcess> {
        let mut all: Vec<_> = self
            .processes
            .lock()
            .unwrap()
            .values()
            .map(|(process, _)| process.clone())
            .collect();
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
        self.processes
            .lock()
            .unwrap()
            .insert(process.id.clone(), (process.clone(), Vec::new()));
        Ok(process)
    }

    fn append_output(&self, id: &str, bytes: &[u8]) {
        if let Some((_, log)) = self.processes.lock().unwrap().get_mut(id) {
            log.extend_from_slice(bytes);
        }
    }

    fn watch_log(&self, _id: &str) {}

    fn finish(
        &self,
        id: &str,
        status: ProcessStatus,
        exit_code: Option<i32>,
    ) -> Option<BackgroundProcess> {
        let mut processes = self.processes.lock().unwrap();
        let (process, _) = processes.get_mut(id)?;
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
        self.processes
            .lock()
            .unwrap()
            .get(id)
            .map(|(p, _)| p.clone())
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
        let processes = self.processes.lock().unwrap();
        let (_, log) = processes.get(id)?;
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
        PathBuf::from(format!("/nonexistent/{id}.log"))
    }

    fn mark_reported(&self, id: &str) {
        self.reported.lock().unwrap().insert(id.to_string());
    }
}
