//! Daemon-side registry of background processes ([`ProcessHost`] impl).
//!
//! [`ProcessRegistry`] keeps every process registered during this daemon run
//! in memory, mirrors each change into the `background_processes` table, and
//! publishes `ProcessStarted` / `ProcessOutput` / `ProcessFinished` on the
//! event bus. `ProcessOutput` is throttled per process (at most one event per
//! [`ProcessRegistryConfig::output_interval`], with a trailing flush so the
//! last output is never stale) and carries the last
//! [`OUTPUT_TAIL_BYTES`] of the log.
//!
//! Native logs live at `<log_dir>/<id>.log`; engine processes point at their
//! own log file and are followed with [`ProcessHost::watch_log`].

use std::collections::{HashMap, HashSet};
use std::fs::OpenOptions;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant, SystemTime};

use chrono::Utc;
use mahcode_core::{
    BackgroundProcess, EventBus, ProcessEngine, ProcessHost, ProcessStatus, SessionId, SystemEvent,
};
use tracing::warn;

use crate::Database;
use crate::process_signals;

/// Maximum size of the `tail` carried by a `ProcessOutput` event.
pub const OUTPUT_TAIL_BYTES: usize = 4096;

/// Timing knobs; tests shorten them.
#[derive(Clone, Copy, Debug)]
pub struct ProcessRegistryConfig {
    /// Minimum spacing between two `ProcessOutput` events of one process.
    pub output_interval: Duration,
    /// Poll interval for watched log files and recovered pids.
    pub poll_interval: Duration,
    /// Grace period between SIGTERM and SIGKILL on `kill`.
    pub kill_grace: Duration,
}

impl Default for ProcessRegistryConfig {
    fn default() -> Self {
        Self {
            output_interval: Duration::from_millis(500),
            poll_interval: Duration::from_secs(1),
            kill_grace: Duration::from_secs(3),
        }
    }
}

struct Entry {
    process: BackgroundProcess,
    last_emit: Option<Instant>,
    flush_scheduled: bool,
    watching: bool,
}

struct Inner {
    db: Option<Arc<Database>>,
    event_bus: EventBus,
    log_dir: PathBuf,
    config: ProcessRegistryConfig,
    entries: Mutex<HashMap<String, Entry>>,
    /// Ids whose completion the starting tool already reported inline.
    reported: Mutex<HashSet<String>>,
}

/// Shared, cheaply cloneable background-process registry.
#[derive(Clone)]
pub struct ProcessRegistry {
    inner: Arc<Inner>,
}

impl ProcessRegistry {
    /// Registry persisting to `db`, writing native logs under `log_dir`, with
    /// default timings. Runs startup recovery immediately.
    pub fn new(db: Arc<Database>, event_bus: EventBus, log_dir: PathBuf) -> Self {
        Self::with_config(
            Some(db),
            event_bus,
            log_dir,
            ProcessRegistryConfig::default(),
        )
    }

    /// Fully configurable constructor; `db = None` keeps records in memory.
    pub fn with_config(
        db: Option<Arc<Database>>,
        event_bus: EventBus,
        log_dir: PathBuf,
        config: ProcessRegistryConfig,
    ) -> Self {
        let registry = Self {
            inner: Arc::new(Inner {
                db,
                event_bus,
                log_dir,
                config,
                entries: Mutex::new(HashMap::new()),
                reported: Mutex::new(HashSet::new()),
            }),
        };
        registry.recover();
        registry
    }

    /// Whether `watch_log` is currently attached to `id` (tests only).
    #[cfg(test)]
    pub(crate) fn is_watching(&self, id: &str) -> bool {
        self.lock().get(id).is_some_and(|entry| entry.watching)
    }

    /// Memory-only registry with its own bus and a unique temp log dir.
    #[cfg(test)]
    pub(crate) fn in_memory_for_tests() -> Self {
        let dir = std::env::temp_dir()
            .join("mahcode-test-processes")
            .join(uuid::Uuid::new_v4().simple().to_string());
        Self::with_config(
            None,
            EventBus::default(),
            dir,
            ProcessRegistryConfig::default(),
        )
    }

    /// Directory holding native process logs.
    pub fn log_dir(&self) -> &Path {
        &self.inner.log_dir
    }

    /// Startup recovery: `running` rows whose pid is gone (or that have no
    /// pid to check, e.g. engine tasks) become `lost`; native rows whose pid
    /// or process group is still alive are tracked again: their log file
    /// (written directly by `background: true` processes) is followed with
    /// [`ProcessHost::watch_log`] and they are finished once the group is
    /// gone. Returns the records marked lost.
    pub fn recover(&self) -> Vec<BackgroundProcess> {
        let Some(db) = &self.inner.db else {
            return Vec::new();
        };
        let rows = match db.list_running_background_processes() {
            Ok(rows) => rows,
            Err(error) => {
                warn!(%error, "failed to load running background processes");
                return Vec::new();
            }
        };
        let mut lost = Vec::new();
        for mut process in rows {
            let alive = process.engine == ProcessEngine::Native
                && process
                    .pid
                    .is_some_and(process_signals::process_or_group_alive);
            if alive {
                let id = process.id.clone();
                self.insert(process);
                self.watch_log(&id);
                self.spawn_pid_watch(id);
                continue;
            }
            process.status = ProcessStatus::Lost;
            process.ended_at = Some(Utc::now());
            self.persist(&process);
            self.insert(process.clone());
            lost.push(process);
        }
        lost
    }

    /// Last `max_bytes` of the log plus whether earlier bytes were dropped.
    /// `None` for unknown ids; a missing log file reads as empty.
    pub fn read_log_tail(&self, id: &str, max_bytes: usize) -> Option<(String, bool)> {
        let process = self.get(id)?;
        Some(read_tail(&process.log_path, max_bytes))
    }

    /// Whether the tool that started `id` already reported its completion
    /// (see [`ProcessHost::mark_reported`]); consumes the mark.
    pub fn take_reported(&self, id: &str) -> bool {
        self.inner
            .reported
            .lock()
            .expect("process registry reported lock poisoned")
            .remove(id)
    }

    fn insert(&self, process: BackgroundProcess) {
        let id = process.id.clone();
        self.lock().insert(
            id,
            Entry {
                process,
                last_emit: None,
                flush_scheduled: false,
                watching: false,
            },
        );
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<String, Entry>> {
        self.inner
            .entries
            .lock()
            .expect("process registry lock poisoned")
    }

    fn persist(&self, process: &BackgroundProcess) {
        if let Some(db) = &self.inner.db
            && let Err(error) = db.upsert_background_process(process)
        {
            warn!(%error, id = %process.id, "failed to persist background process");
        }
    }

    fn publish(&self, event: SystemEvent) {
        let _ = self.inner.event_bus.publish(event);
    }

    /// Note that the log of `id` grew; publishes now or schedules a flush.
    fn output_changed(&self, id: &str) {
        let interval = self.inner.config.output_interval;
        let now = Instant::now();
        let delay = {
            let mut entries = self.lock();
            let Some(entry) = entries.get_mut(id) else {
                return;
            };
            if !entry.process.is_running() {
                return;
            }
            match entry.last_emit.map(|at| now.duration_since(at)) {
                Some(elapsed) if elapsed < interval => {
                    if entry.flush_scheduled {
                        return;
                    }
                    entry.flush_scheduled = true;
                    Some(interval - elapsed)
                }
                _ => {
                    entry.last_emit = Some(now);
                    None
                }
            }
        };
        match delay {
            None => self.emit_output(id),
            Some(delay) => {
                let weak = Arc::downgrade(&self.inner);
                let id = id.to_string();
                spawn_delayed(delay, move || {
                    if let Some(registry) = upgrade(&weak) {
                        registry.flush_pending(&id);
                    }
                });
            }
        }
    }

    fn flush_pending(&self, id: &str) {
        {
            let mut entries = self.lock();
            let Some(entry) = entries.get_mut(id) else {
                return;
            };
            entry.flush_scheduled = false;
            if !entry.process.is_running() {
                return;
            }
            entry.last_emit = Some(Instant::now());
        }
        self.emit_output(id);
    }

    fn emit_output(&self, id: &str) {
        let Some(process) = self.lock().get(id).map(|entry| entry.process.clone()) else {
            return;
        };
        let (tail, _) = read_tail(&process.log_path, OUTPUT_TAIL_BYTES);
        self.publish(SystemEvent::ProcessOutput {
            session_id: process.session_id,
            process_id: process.id,
            tail,
        });
    }

    fn spawn_pid_watch(&self, id: String) {
        let weak = Arc::downgrade(&self.inner);
        let interval = self.inner.config.poll_interval;
        spawn_poll(interval, move || {
            let Some(registry) = upgrade(&weak) else {
                return false;
            };
            let Some(pid) = registry
                .get(&id)
                .filter(|p| p.is_running())
                .and_then(|p| p.pid)
            else {
                return false;
            };
            if process_signals::process_or_group_alive(pid) {
                return true;
            }
            registry.finish(&id, ProcessStatus::Exited, None);
            false
        });
    }
}

impl ProcessHost for ProcessRegistry {
    fn register(&self, mut process: BackgroundProcess) -> Result<BackgroundProcess, String> {
        if process.log_path.as_os_str().is_empty() {
            process.log_path = self.log_path_for(&process.id);
        }
        if process.engine == ProcessEngine::Native {
            if let Some(parent) = process.log_path.parent() {
                std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
            }
            OpenOptions::new()
                .create(true)
                .append(true)
                .open(&process.log_path)
                .map_err(|error| format!("cannot create process log: {error}"))?;
        }
        self.persist(&process);
        self.insert(process.clone());
        self.publish(SystemEvent::ProcessStarted {
            session_id: process.session_id,
            process: process.clone(),
        });
        Ok(process)
    }

    fn append_output(&self, id: &str, bytes: &[u8]) {
        let Some(path) = self
            .lock()
            .get(id)
            .map(|entry| entry.process.log_path.clone())
        else {
            return;
        };
        let written = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)
            .and_then(|mut file| file.write_all(bytes));
        if let Err(error) = written {
            warn!(%error, %id, "failed to append background process output");
            return;
        }
        self.output_changed(id);
    }

    fn watch_log(&self, id: &str) {
        {
            let mut entries = self.lock();
            let Some(entry) = entries.get_mut(id) else {
                return;
            };
            if entry.watching || !entry.process.is_running() {
                return;
            }
            entry.watching = true;
        }
        let weak = Arc::downgrade(&self.inner);
        let id = id.to_string();
        let mut last = None;
        spawn_poll(self.inner.config.poll_interval, move || {
            let Some(registry) = upgrade(&weak) else {
                return false;
            };
            let Some(path) = registry
                .lock()
                .get(&id)
                .filter(|entry| entry.process.is_running())
                .map(|entry| entry.process.log_path.clone())
            else {
                if let Some(entry) = registry.lock().get_mut(&id) {
                    entry.watching = false;
                }
                return false;
            };
            let current = log_signature(&path);
            if current.is_some() && current != last {
                last = current;
                registry.output_changed(&id);
            }
            true
        });
    }

    fn finish(
        &self,
        id: &str,
        status: ProcessStatus,
        exit_code: Option<i32>,
    ) -> Option<BackgroundProcess> {
        if !self.lock().contains_key(id) {
            let stored = self.inner.db.as_ref()?.get_background_process(id).ok()??;
            self.insert(stored);
        }
        let (process, newly_finished) = {
            let mut entries = self.lock();
            let entry = entries.get_mut(id)?;
            let process = &mut entry.process;
            let newly_finished = process.is_running() && status.is_terminal();
            if newly_finished {
                process.status = status;
                process.exit_code = exit_code;
                process.ended_at = Some(Utc::now());
            } else if process.exit_code.is_none() && exit_code.is_some() {
                process.exit_code = exit_code;
            } else {
                return Some(process.clone());
            }
            (process.clone(), newly_finished)
        };
        self.persist(&process);
        if newly_finished {
            let (tail, _) = read_tail(&process.log_path, OUTPUT_TAIL_BYTES);
            if !tail.is_empty() {
                self.publish(SystemEvent::ProcessOutput {
                    session_id: process.session_id,
                    process_id: process.id.clone(),
                    tail,
                });
            }
            self.publish(SystemEvent::ProcessFinished {
                session_id: process.session_id,
                process: process.clone(),
            });
        }
        Some(process)
    }

    fn get(&self, id: &str) -> Option<BackgroundProcess> {
        if let Some(entry) = self.lock().get(id) {
            return Some(entry.process.clone());
        }
        self.inner
            .db
            .as_ref()?
            .get_background_process(id)
            .ok()
            .flatten()
    }

    fn list(&self, session_id: SessionId) -> Vec<BackgroundProcess> {
        if let Some(db) = &self.inner.db {
            match db.list_background_processes(session_id) {
                Ok(list) => return list,
                Err(error) => warn!(%error, "failed to list background processes"),
            }
        }
        let mut list: Vec<_> = self
            .lock()
            .values()
            .filter(|entry| entry.process.session_id == session_id)
            .map(|entry| entry.process.clone())
            .collect();
        list.sort_by(|a, b| b.started_at.cmp(&a.started_at).then(b.id.cmp(&a.id)));
        list
    }

    fn tail(&self, id: &str, max_bytes: usize) -> Option<String> {
        self.read_log_tail(id, max_bytes).map(|(text, _)| text)
    }

    fn kill(&self, id: &str) -> Result<BackgroundProcess, String> {
        let process = self
            .get(id)
            .ok_or_else(|| format!("unknown process {id}"))?;
        if !process.killable {
            return Err(format!("process {id} is not killable"));
        }
        if !process.is_running() {
            return Err(format!("process {id} is not running"));
        }
        let pid = process
            .pid
            .ok_or_else(|| format!("process {id} has no pid"))?;
        process_signals::terminate_group(pid, self.inner.config.kill_grace)?;
        self.finish(id, ProcessStatus::Killed, None)
            .ok_or_else(|| format!("unknown process {id}"))
    }

    fn log_path_for(&self, id: &str) -> PathBuf {
        let safe: String = id
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        self.inner.log_dir.join(format!("{safe}.log"))
    }

    fn mark_reported(&self, id: &str) {
        self.inner
            .reported
            .lock()
            .expect("process registry reported lock poisoned")
            .insert(id.to_string());
    }
}

fn upgrade(weak: &Weak<Inner>) -> Option<ProcessRegistry> {
    weak.upgrade().map(|inner| ProcessRegistry { inner })
}

/// Run `task` once after `delay` (on tokio when available, else a thread).
fn spawn_delayed(delay: Duration, task: impl FnOnce() + Send + 'static) {
    if let Ok(handle) = tokio::runtime::Handle::try_current() {
        handle.spawn(async move {
            tokio::time::sleep(delay).await;
            task();
        });
    } else {
        std::thread::spawn(move || {
            std::thread::sleep(delay);
            task();
        });
    }
}

/// Call `tick` every `interval` until it returns `false`.
fn spawn_poll(interval: Duration, mut tick: impl FnMut() -> bool + Send + 'static) {
    if let Ok(handle) = tokio::runtime::Handle::try_current() {
        handle.spawn(async move {
            loop {
                tokio::time::sleep(interval).await;
                if !tick() {
                    break;
                }
            }
        });
    } else {
        std::thread::spawn(move || {
            loop {
                std::thread::sleep(interval);
                if !tick() {
                    break;
                }
            }
        });
    }
}

fn log_signature(path: &Path) -> Option<(u64, Option<SystemTime>)> {
    let meta = std::fs::metadata(path).ok()?;
    Some((meta.len(), meta.modified().ok()))
}

/// Last `max_bytes` of `path` as lossy UTF-8 (never starting mid-character)
/// and whether earlier bytes were dropped. Missing files read as empty.
pub(crate) fn read_tail(path: &Path, max_bytes: usize) -> (String, bool) {
    let Ok(mut file) = std::fs::File::open(path) else {
        return (String::new(), false);
    };
    let len = file.metadata().map(|meta| meta.len()).unwrap_or(0);
    let start = len.saturating_sub(max_bytes as u64);
    if file.seek(SeekFrom::Start(start)).is_err() {
        return (String::new(), false);
    }
    let mut bytes = Vec::with_capacity(usize::try_from(len - start).unwrap_or(0));
    if file.take(max_bytes as u64).read_to_end(&mut bytes).is_err() {
        return (String::new(), false);
    }
    let truncated = start > 0;
    let skip = if truncated {
        bytes
            .iter()
            .take(3)
            .take_while(|byte| (**byte & 0xC0) == 0x80)
            .count()
    } else {
        0
    };
    (
        String::from_utf8_lossy(&bytes[skip..]).into_owned(),
        truncated,
    )
}

#[cfg(test)]
#[path = "process_registry_tests.rs"]
mod process_registry_tests;

#[cfg(all(test, unix))]
#[path = "process_restart_tests.rs"]
mod process_restart_tests;
