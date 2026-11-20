//! PTY terminal manager and history persistence for `mahcode-server`.
//!
//! [`TerminalRegistry`] spawns real pseudo-terminals via `portable-pty`,
//! maintains a bounded in-memory ring buffer (2 MiB) of raw PTY output,
//! broadcasts live output chunks to WebSocket subscribers, and optionally
//! persists output to `<history_dir>/<id>.log` and SQLite (`project_terminals`)
//! when `save_history` is enabled.

use std::collections::{HashMap, VecDeque};
use std::fs::{self, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};

use chrono::{DateTime, Utc};
use portable_pty::{ChildKiller, CommandBuilder, MasterPty, PtySize, native_pty_system};
use serde::{Deserialize, Serialize};
use tokio::sync::{broadcast, watch};
use uuid::Uuid;

use crate::db::Database;
use crate::error::ServerError;

/// In-memory output ring buffer capacity per terminal (2 MiB).
pub const RING_BUFFER_CAP: usize = 2 * 1024 * 1024;
/// Maximum number of trailing lines persisted in SQLite per terminal.
pub const HISTORY_TAIL_MAX_LINES: usize = 200;
/// Maximum byte size of the trailing history tail persisted in SQLite (64 KiB).
pub const HISTORY_TAIL_MAX_BYTES: usize = 64 * 1024;
/// Maximum size of a per-terminal disk history log before rotation (16 MiB).
const DISK_HISTORY_CAP: u64 = 16 * 1024 * 1024;
/// Broadcast channel capacity for live terminal output subscribers.
const BROADCAST_CAP: usize = 256;
/// Minimum interval between SQLite `history_tail` flushes during active output.
const DB_FLUSH_INTERVAL: Duration = Duration::from_secs(2);
/// Banner appended to restored terminal output after a daemon reload.
const RESTORE_BANNER: &[u8] =
    b"\r\n\x1b[90m--- restored last 200 lines after daemon reload ---\x1b[0m\r\n";

/// Lifecycle state of a managed PTY terminal.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TerminalStatus {
    Running,
    Exited { code: Option<i32> },
}

/// Serializable metadata for a managed PTY terminal.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TerminalRecord {
    pub id: String,
    pub project_id: String,
    pub title: String,
    pub cwd: String,
    pub cols: u16,
    pub rows: u16,
    pub status: TerminalStatus,
    pub save_history: bool,
    pub created_at: DateTime<Utc>,
}

struct TerminalEntry {
    record: Mutex<TerminalRecord>,
    buffer: Mutex<VecDeque<u8>>,
    tx: broadcast::Sender<Vec<u8>>,
    status_tx: watch::Sender<TerminalStatus>,
    writer: Mutex<Option<Box<dyn Write + Send>>>,
    master: Mutex<Option<Box<dyn MasterPty + Send>>>,
    killer: Mutex<Option<Box<dyn ChildKiller + Send + Sync>>>,
    spawn_lock: Mutex<()>,
    history_path: Option<PathBuf>,
    disk_lock: Mutex<()>,
}

/// Thread-safe registry of active and recently exited PTY terminals.
#[derive(Clone)]
pub struct TerminalRegistry {
    entries: Arc<RwLock<HashMap<String, Arc<TerminalEntry>>>>,
    history_dir: Option<PathBuf>,
    db: Option<Arc<Database>>,
}

/// Keep at most the last `max_lines` newline-delimited lines, capped at `max_bytes`.
pub fn trim_to_last_lines(bytes: &[u8], max_lines: usize, max_bytes: usize) -> Vec<u8> {
    if bytes.is_empty() || max_lines == 0 || max_bytes == 0 {
        return Vec::new();
    }
    let min_start = bytes.len().saturating_sub(max_bytes);
    let search_end = if bytes.last() == Some(&b'\n') {
        bytes.len() - 1
    } else {
        bytes.len()
    };
    let mut lines = 0usize;
    let mut start = min_start;
    let mut i = search_end;
    while i > min_start {
        i -= 1;
        if bytes[i] == b'\n' {
            lines += 1;
            if lines == max_lines {
                start = i + 1;
                break;
            }
        }
    }
    bytes[start..].to_vec()
}

impl TerminalRegistry {
    /// Create a new terminal registry, optionally persisting opt-in logs under `history_dir`.
    pub fn new(history_dir: Option<PathBuf>) -> Self {
        Self {
            entries: Arc::new(RwLock::new(HashMap::new())),
            history_dir,
            db: None,
        }
    }

    /// Create a terminal registry backed by SQLite persistence, restoring any saved terminals.
    pub fn with_db(history_dir: Option<PathBuf>, db: Arc<Database>) -> Self {
        let mut restored = HashMap::new();
        match db.list_saved_terminals() {
            Ok(saved) => {
                for (rec, history_tail) in saved {
                    let mut buffer = VecDeque::new();
                    if rec.save_history && !history_tail.is_empty() {
                        push_ring_bytes(&mut buffer, &history_tail);
                        push_ring_bytes(&mut buffer, RESTORE_BANNER);
                    } else if !history_tail.is_empty() {
                        push_ring_bytes(&mut buffer, &history_tail);
                    }
                    let id = rec.id.clone();
                    let history_path = history_dir.as_ref().map(|dir| dir.join(format!("{id}.log")));
                    let (tx, _rx) = broadcast::channel(BROADCAST_CAP);
                    let (status_tx, _status_rx) = watch::channel(rec.status.clone());
                    let entry = Arc::new(TerminalEntry {
                        record: Mutex::new(rec),
                        buffer: Mutex::new(buffer),
                        tx,
                        status_tx,
                        writer: Mutex::new(None),
                        master: Mutex::new(None),
                        killer: Mutex::new(None),
                        spawn_lock: Mutex::new(()),
                        history_path,
                        disk_lock: Mutex::new(()),
                    });
                    restored.insert(id, entry);
                }
            }
            Err(err) => {
                tracing::warn!(error = %err, "failed to load saved project terminals from SQLite");
            }
        }

        Self {
            entries: Arc::new(RwLock::new(restored)),
            history_dir,
            db: Some(db),
        }
    }

    /// Create an in-memory registry with disk history disabled (for unit tests).
    pub fn in_memory_for_tests() -> Self {
        Self::new(None)
    }

    /// Spawn a new PTY terminal in `cwd` for `project_id`.
    pub fn create(
        &self,
        project_id: &str,
        cwd: &str,
        title: Option<String>,
        cols: u16,
        rows: u16,
        save_history: bool,
    ) -> Result<TerminalRecord, ServerError> {
        let cols = cols.max(1);
        let rows = rows.max(1);
        let id = Uuid::new_v4().to_string();
        let clean_title = title
            .map(|t| t.trim().to_string())
            .filter(|t| !t.is_empty())
            .unwrap_or_else(|| "Terminal".to_string());

        let (master, writer, killer, reader, child) = spawn_pty(cwd, cols, rows)?;

        let record = TerminalRecord {
            id: id.clone(),
            project_id: project_id.to_string(),
            title: clean_title,
            cwd: cwd.to_string(),
            cols,
            rows,
            status: TerminalStatus::Running,
            save_history,
            created_at: Utc::now(),
        };

        let history_path = self.history_dir.as_ref().map(|dir| dir.join(format!("{id}.log")));
        let (tx, _rx) = broadcast::channel(BROADCAST_CAP);
        let (status_tx, _status_rx) = watch::channel(TerminalStatus::Running);

        let entry = Arc::new(TerminalEntry {
            record: Mutex::new(record.clone()),
            buffer: Mutex::new(VecDeque::new()),
            tx,
            status_tx,
            writer: Mutex::new(Some(writer)),
            master: Mutex::new(Some(master)),
            killer: Mutex::new(Some(killer)),
            spawn_lock: Mutex::new(()),
            history_path,
            disk_lock: Mutex::new(()),
        });

        if let Some(db) = &self.db {
            db.upsert_terminal(&record)?;
        }

        self.entries
            .write()
            .expect("terminal registry lock poisoned")
            .insert(id, Arc::clone(&entry));

        spawn_reader_thread(entry, reader, child, self.db.clone());
        Ok(record)
    }

    /// Ensure a restored terminal entry has a live PTY spawned (lazy spawn on first use).
    fn ensure_pty_spawned(&self, entry: &Arc<TerminalEntry>) -> Result<(), ServerError> {
        {
            let status = entry
                .record
                .lock()
                .expect("terminal record lock poisoned")
                .status
                .clone();
            if matches!(status, TerminalStatus::Exited { .. }) {
                return Ok(());
            }
            if entry
                .master
                .lock()
                .expect("master lock poisoned")
                .is_some()
            {
                return Ok(());
            }
        }

        let _spawn_guard = entry.spawn_lock.lock().expect("spawn lock poisoned");
        let rec = entry
            .record
            .lock()
            .expect("terminal record lock poisoned")
            .clone();
        if matches!(rec.status, TerminalStatus::Exited { .. }) {
            return Ok(());
        }
        if entry
            .master
            .lock()
            .expect("master lock poisoned")
            .is_some()
        {
            return Ok(());
        }

        let spawn_cwd = resolve_spawn_cwd(&rec.cwd);
        let (master, writer, killer, reader, child) =
            spawn_pty(&spawn_cwd, rec.cols.max(1), rec.rows.max(1))?;

        *entry.writer.lock().expect("writer lock poisoned") = Some(writer);
        *entry.master.lock().expect("master lock poisoned") = Some(master);
        *entry.killer.lock().expect("killer lock poisoned") = Some(killer);

        spawn_reader_thread(Arc::clone(entry), reader, child, self.db.clone());
        Ok(())
    }

    /// List all terminals belonging to `project_id`, oldest first.
    pub fn list(&self, project_id: &str) -> Vec<TerminalRecord> {
        let entries = self.entries.read().expect("terminal registry lock poisoned");
        let mut records: Vec<TerminalRecord> = entries
            .values()
            .filter_map(|entry| {
                let rec = entry.record.lock().expect("terminal record lock poisoned");
                if rec.project_id == project_id {
                    Some(rec.clone())
                } else {
                    None
                }
            })
            .collect();
        records.sort_by_key(|r| r.created_at);
        records
    }

    /// Fetch a single terminal record by ID.
    pub fn get(&self, id: &str) -> Option<TerminalRecord> {
        let entry = self.entry(id)?;
        Some(entry.record.lock().expect("terminal record lock poisoned").clone())
    }

    /// Rename a terminal and return the updated record.
    pub fn rename(&self, id: &str, title: String) -> Option<TerminalRecord> {
        let entry = self.entry(id)?;
        let snapshot = {
            let mut rec = entry.record.lock().expect("terminal record lock poisoned");
            let trimmed = title.trim();
            if !trimmed.is_empty() {
                rec.title = trimmed.to_string();
            }
            rec.clone()
        };
        if let Some(db) = &self.db {
            let _ = db.update_terminal_meta(id, &snapshot.title, snapshot.save_history);
        }
        Some(snapshot)
    }

    /// Toggle opt-in history persistence for a terminal.
    pub fn set_save_history(&self, id: &str, save_history: bool) -> Option<TerminalRecord> {
        let entry = self.entry(id)?;
        let snapshot = {
            let mut rec = entry.record.lock().expect("terminal record lock poisoned");
            rec.save_history = save_history;
            rec.clone()
        };
        if save_history {
            if let Some(path) = &entry.history_path {
                if !path.exists() {
                    let bytes = collect_ring_bytes(&entry);
                    if !bytes.is_empty() {
                        let _guard = entry.disk_lock.lock().expect("disk lock poisoned");
                        let _ = append_history_file(path, &bytes);
                    }
                }
            }
            if let Some(db) = &self.db {
                let _ = db.update_terminal_meta(id, &snapshot.title, true);
                let tail = snapshot_trimmed_tail(&entry);
                if !tail.is_empty() {
                    let _ = db.save_terminal_history_tail(id, &tail);
                }
            }
        } else if let Some(db) = &self.db {
            let _ = db.update_terminal_meta(id, &snapshot.title, false);
            let _ = db.save_terminal_history_tail(id, &[]);
        }
        Some(snapshot)
    }

    /// Resize a terminal's PTY and update its recorded dimensions.
    pub fn resize(&self, id: &str, cols: u16, rows: u16) -> Result<bool, ServerError> {
        let Some(entry) = self.entry(id) else {
            return Ok(false);
        };
        self.ensure_pty_spawned(&entry)?;
        let cols = cols.max(1);
        let rows = rows.max(1);
        if let Some(master) = entry.master.lock().expect("master lock poisoned").as_ref() {
            master
                .resize(PtySize {
                    rows,
                    cols,
                    pixel_width: 0,
                    pixel_height: 0,
                })
                .map_err(|e| ServerError::Io(std::io::Error::other(e)))?;
        }
        {
            let mut rec = entry.record.lock().expect("terminal record lock poisoned");
            rec.cols = cols;
            rec.rows = rows;
        }
        if let Some(db) = &self.db {
            let _ = db.update_terminal_size(id, cols, rows);
        }
        Ok(true)
    }

    /// Write raw input bytes to the terminal's PTY.
    pub fn write(&self, id: &str, data: &[u8]) -> Result<bool, ServerError> {
        let Some(entry) = self.entry(id) else {
            return Ok(false);
        };
        self.ensure_pty_spawned(&entry)?;
        let mut guard = entry.writer.lock().expect("writer lock poisoned");
        let Some(writer) = guard.as_mut() else {
            return Err(ServerError::Io(std::io::Error::new(
                std::io::ErrorKind::BrokenPipe,
                "terminal has exited",
            )));
        };
        writer.write_all(data)?;
        writer.flush()?;
        Ok(true)
    }

    /// Subscribe to a terminal's output stream, returning the buffered snapshot,
    /// a broadcast receiver for live chunks, and the current status.
    pub fn subscribe(
        &self,
        id: &str,
    ) -> Option<(Vec<u8>, broadcast::Receiver<Vec<u8>>, TerminalStatus)> {
        let entry = self.entry(id)?;
        if let Err(err) = self.ensure_pty_spawned(&entry) {
            tracing::warn!(terminal_id = %id, error = %err, "failed to lazy-spawn restored terminal");
        }
        let rx = entry.tx.subscribe();
        let snapshot = collect_ring_bytes(&entry);
        let status = entry
            .record
            .lock()
            .expect("terminal record lock poisoned")
            .status
            .clone();
        Some((snapshot, rx, status))
    }

    /// Watch status transitions for a terminal (used by WebSocket handlers to emit exit frames).
    pub(crate) fn watch_status(&self, id: &str) -> Option<watch::Receiver<TerminalStatus>> {
        let entry = self.entry(id)?;
        Some(entry.status_tx.subscribe())
    }

    /// Read buffered or disk-persisted history bytes for a terminal.
    pub fn read_history(&self, id: &str) -> Option<Vec<u8>> {
        if let Some(entry) = self.entry(id) {
            let save_history = entry
                .record
                .lock()
                .expect("terminal record lock poisoned")
                .save_history;
            if save_history {
                if let Some(path) = &entry.history_path {
                    let _guard = entry.disk_lock.lock().expect("disk lock poisoned");
                    if let Ok(bytes) = fs::read(path) {
                        return Some(bytes);
                    }
                }
            }
            return Some(collect_ring_bytes(&entry));
        }

        if let Some(dir) = &self.history_dir {
            let path = dir.join(format!("{id}.log"));
            if let Ok(bytes) = fs::read(path) {
                return Some(bytes);
            }
        }
        None
    }

    /// Kill a terminal's child process and remove it from the registry and SQLite.
    pub fn kill(&self, id: &str) -> bool {
        let entry = self
            .entries
            .write()
            .expect("terminal registry lock poisoned")
            .remove(id);
        let Some(entry) = entry else {
            return false;
        };
        terminate_entry(&entry, false);
        if let Some(db) = &self.db {
            let _ = db.delete_terminal(id);
        }
        true
    }

    /// Kill all live PTYs, remove in-memory entries and disk logs, and delete SQLite rows for `project_id`.
    pub fn kill_for_project(&self, project_id: &str) {
        let removed: Vec<Arc<TerminalEntry>> = {
            let mut entries = self.entries.write().expect("terminal registry lock poisoned");
            let ids: Vec<String> = entries
                .iter()
                .filter_map(|(id, entry)| {
                    let rec = entry.record.lock().expect("terminal record lock poisoned");
                    (rec.project_id == project_id).then(|| id.clone())
                })
                .collect();
            ids.into_iter().filter_map(|id| entries.remove(&id)).collect()
        };
        for entry in removed {
            terminate_entry(&entry, true);
        }
        if let Some(db) = &self.db {
            let _ = db.delete_terminals_for_project(project_id);
        }
    }

    fn entry(&self, id: &str) -> Option<Arc<TerminalEntry>> {
        self.entries
            .read()
            .expect("terminal registry lock poisoned")
            .get(id)
            .cloned()
    }
}

fn terminate_entry(entry: &TerminalEntry, remove_disk_log: bool) {
    if remove_disk_log {
        entry
            .record
            .lock()
            .expect("terminal record lock poisoned")
            .save_history = false;
    }
    if let Some(mut killer) = entry.killer.lock().expect("killer lock poisoned").take() {
        let _ = killer.kill();
    }
    let _ = entry.writer.lock().expect("writer lock poisoned").take();
    let _ = entry.master.lock().expect("master lock poisoned").take();
    if remove_disk_log {
        if let Some(path) = &entry.history_path {
            let _guard = entry.disk_lock.lock().expect("disk lock poisoned");
            let _ = fs::remove_file(path);
        }
    }
}

type SpawnedPty = (
    Box<dyn MasterPty + Send>,
    Box<dyn Write + Send>,
    Box<dyn ChildKiller + Send + Sync>,
    Box<dyn Read + Send>,
    Box<dyn portable_pty::Child + Send + Sync>,
);

fn spawn_pty(cwd: &str, cols: u16, rows: u16) -> Result<SpawnedPty, ServerError> {
    let pty_system = native_pty_system();
    let pair = pty_system
        .openpty(PtySize {
            rows: rows.max(1),
            cols: cols.max(1),
            pixel_width: 0,
            pixel_height: 0,
        })
        .map_err(|e| ServerError::Io(std::io::Error::other(e)))?;

    let shell = resolve_shell();
    let mut cmd = CommandBuilder::new(&shell);
    if is_login_flag_shell(&shell) {
        cmd.arg("-l");
    }
    cmd.cwd(cwd);
    cmd.env("TERM", "xterm-256color");

    let child = pair
        .slave
        .spawn_command(cmd)
        .map_err(|e| ServerError::Io(std::io::Error::other(e)))?;
    drop(pair.slave);

    let killer = child.clone_killer();
    let reader = pair
        .master
        .try_clone_reader()
        .map_err(|e| ServerError::Io(std::io::Error::other(e)))?;
    let writer = pair
        .master
        .take_writer()
        .map_err(|e| ServerError::Io(std::io::Error::other(e)))?;

    Ok((pair.master, writer, killer, reader, child))
}

fn resolve_spawn_cwd(cwd: &str) -> String {
    if Path::new(cwd).is_dir() {
        return cwd.to_string();
    }
    if Path::new("/tmp").is_dir() {
        return "/tmp".to_string();
    }
    "/".to_string()
}

fn is_login_flag_shell(shell: &str) -> bool {
    matches!(
        Path::new(shell).file_name().and_then(|s| s.to_str()),
        Some("zsh" | "bash" | "fish" | "sh")
    )
}

fn resolve_shell() -> String {
    if let Ok(shell) = std::env::var("SHELL") {
        let trimmed = shell.trim();
        if !trimmed.is_empty() && Path::new(trimmed).exists() {
            return trimmed.to_string();
        }
    }
    if Path::new("/bin/zsh").exists() {
        "/bin/zsh".to_string()
    } else {
        "/bin/sh".to_string()
    }
}

fn push_ring_bytes(ring: &mut VecDeque<u8>, bytes: &[u8]) {
    for &b in bytes {
        if ring.len() == RING_BUFFER_CAP {
            ring.pop_front();
        }
        ring.push_back(b);
    }
}

fn collect_ring_bytes(entry: &TerminalEntry) -> Vec<u8> {
    entry
        .buffer
        .lock()
        .expect("terminal buffer lock poisoned")
        .iter()
        .copied()
        .collect()
}

fn snapshot_trimmed_tail(entry: &TerminalEntry) -> Vec<u8> {
    let raw = collect_ring_bytes(entry);
    let trimmed = trim_to_last_lines(&raw, HISTORY_TAIL_MAX_LINES, HISTORY_TAIL_MAX_BYTES);
    redact_terminal_secrets(&trimmed)
}

/// Best-effort redaction of common credentials (Bearer tokens, API keys, env secrets)
/// before persisting terminal scrollback to SQLite.
fn redact_terminal_secrets(bytes: &[u8]) -> Vec<u8> {
    let text = String::from_utf8_lossy(bytes);
    let mut out = String::with_capacity(text.len());
    for (idx, line) in text.split('\n').enumerate() {
        if idx > 0 {
            out.push('\n');
        }
        let trimmed = line.trim_start();
        if let Some((key, _val)) = trimmed.split_once('=') {
            let upper = key.trim().to_ascii_uppercase();
            if !key.trim().is_empty()
                && !key.trim().contains(' ')
                && (upper.contains("SECRET")
                    || upper.contains("TOKEN")
                    || upper.contains("PASSWORD")
                    || upper.contains("API_KEY")
                    || upper.contains("PRIVATE_KEY"))
            {
                let indent_len = line.len() - trimmed.len();
                out.push_str(&line[..indent_len]);
                out.push_str(key);
                out.push_str("=[REDACTED]");
                continue;
            }
        }
        out.push_str(line);
    }
    out.into_bytes()
}

fn flush_history_tail_to_db(entry: &TerminalEntry, db: Option<&Database>) {
    let Some(db) = db else {
        return;
    };
    let (id, save_history) = {
        let rec = entry.record.lock().expect("terminal record lock poisoned");
        (rec.id.clone(), rec.save_history)
    };
    if !save_history {
        return;
    }
    let tail = snapshot_trimmed_tail(entry);
    let _ = db.save_terminal_history_tail(&id, &tail);
}

fn spawn_reader_thread(
    entry: Arc<TerminalEntry>,
    mut reader: Box<dyn Read + Send>,
    mut child: Box<dyn portable_pty::Child + Send + Sync>,
    db: Option<Arc<Database>>,
) {
    std::thread::spawn(move || {
        let mut buf = [0u8; 8192];
        let mut last_db_flush = Instant::now();
        let mut dirty_db_tail = false;

        loop {
            match reader.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    let chunk = buf[..n].to_vec();
                    {
                        let mut ring = entry.buffer.lock().expect("terminal buffer lock poisoned");
                        push_ring_bytes(&mut ring, &chunk);
                    }
                    let save_history = entry
                        .record
                        .lock()
                        .expect("terminal record lock poisoned")
                        .save_history;
                    if save_history {
                        if let Some(path) = &entry.history_path {
                            let _guard = entry.disk_lock.lock().expect("disk lock poisoned");
                            let still_saving = entry
                                .record
                                .lock()
                                .expect("terminal record lock poisoned")
                                .save_history;
                            if still_saving {
                                let _ = append_history_file(path, &chunk);
                            }
                        }
                        dirty_db_tail = true;
                        if db.is_some() && last_db_flush.elapsed() >= DB_FLUSH_INTERVAL {
                            flush_history_tail_to_db(&entry, db.as_deref());
                            last_db_flush = Instant::now();
                            dirty_db_tail = false;
                        }
                    }
                    let _ = entry.tx.send(chunk);
                }
            }
        }

        if dirty_db_tail {
            flush_history_tail_to_db(&entry, db.as_deref());
        }

        let code = child
            .wait()
            .ok()
            .and_then(|status| i32::try_from(status.exit_code()).ok());
        let exited = TerminalStatus::Exited { code };
        {
            let mut rec = entry.record.lock().expect("terminal record lock poisoned");
            rec.status = exited.clone();
        }
        let _ = entry.writer.lock().expect("writer lock poisoned").take();
        let _ = entry.status_tx.send(exited);
    });
}

fn append_history_file(path: &Path, chunk: &[u8]) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let current_len = fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    if current_len + chunk.len() as u64 > DISK_HISTORY_CAP {
        // Keep the most recent half of the cap when rotating.
        let keep = (DISK_HISTORY_CAP / 2) as usize;
        let existing = fs::read(path).unwrap_or_default();
        let mut combined = existing;
        combined.extend_from_slice(chunk);
        let start = combined.len().saturating_sub(keep);
        fs::write(path, &combined[start..])?;
        return Ok(());
    }
    let mut file = OpenOptions::new().create(true).append(true).open(path)?;
    file.write_all(chunk)?;
    Ok(())
}
