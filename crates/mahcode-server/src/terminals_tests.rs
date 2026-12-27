//! Unit tests for [`crate::terminals`].

use std::sync::Arc;
use std::time::Duration;

use tempfile::TempDir;

use crate::terminals::{
    HISTORY_TAIL_MAX_BYTES, HISTORY_TAIL_MAX_LINES, RING_BUFFER_CAP, TerminalRegistry,
    TerminalStatus, trim_to_last_lines,
};
use crate::{Database, ProjectRecord};

#[tokio::test]
async fn create_write_read_and_kill_pty() {
    let dir = TempDir::new().expect("tempdir");
    let registry = TerminalRegistry::new(Some(dir.path().to_path_buf()));

    let record = registry
        .create(
            "proj-1",
            dir.path().to_str().unwrap(),
            Some("Test Shell".to_string()),
            80,
            24,
            true,
        )
        .expect("create terminal");

    assert_eq!(record.project_id, "proj-1");
    assert_eq!(record.title, "Test Shell");
    assert_eq!(record.status, TerminalStatus::Running);
    assert!(record.save_history);

    let (_snapshot, mut rx, status) = registry.subscribe(&record.id).expect("subscribe");
    assert_eq!(status, TerminalStatus::Running);

    registry
        .write(&record.id, b"echo MAHCODE_PTY_OK\n")
        .expect("write");

    let mut collected = Vec::new();
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    while tokio::time::Instant::now() < deadline {
        if let Ok(Ok(chunk)) = tokio::time::timeout(Duration::from_millis(200), rx.recv()).await {
            collected.extend_from_slice(&chunk);
            if String::from_utf8_lossy(&collected).contains("MAHCODE_PTY_OK") {
                break;
            }
        }
    }
    assert!(
        String::from_utf8_lossy(&collected).contains("MAHCODE_PTY_OK"),
        "expected PTY output to contain marker, got: {}",
        String::from_utf8_lossy(&collected)
    );

    let history = registry.read_history(&record.id).expect("history");
    assert!(String::from_utf8_lossy(&history).contains("MAHCODE_PTY_OK"));
    assert!(dir.path().join(format!("{}.log", record.id)).exists());

    assert!(registry.kill(&record.id));
    assert!(registry.get(&record.id).is_none());
    assert!(!registry.kill(&record.id));
}

#[tokio::test]
async fn rename_resize_and_toggle_history() {
    let dir = TempDir::new().expect("tempdir");
    let registry = TerminalRegistry::new(Some(dir.path().to_path_buf()));

    let record = registry
        .create("proj-2", dir.path().to_str().unwrap(), None, 80, 24, false)
        .expect("create");
    assert_eq!(record.title, "Terminal");
    assert!(!record.save_history);

    let renamed = registry
        .rename(&record.id, "Build Watcher".to_string())
        .expect("rename");
    assert_eq!(renamed.title, "Build Watcher");

    assert!(registry.resize(&record.id, 120, 40).expect("resize"));
    let updated = registry.get(&record.id).expect("get");
    assert_eq!(updated.cols, 120);
    assert_eq!(updated.rows, 40);

    let toggled = registry
        .set_save_history(&record.id, true)
        .expect("set_save_history");
    assert!(toggled.save_history);

    let listed = registry.list("proj-2");
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].id, record.id);

    assert!(registry.kill(&record.id));
}

#[test]
fn ring_buffer_cap_is_two_mib() {
    assert_eq!(RING_BUFFER_CAP, 2 * 1024 * 1024);
}

#[test]
fn trim_to_last_lines_caps_lines_and_bytes() {
    assert!(trim_to_last_lines(b"", 200, 64 * 1024).is_empty());
    assert!(trim_to_last_lines(b"hello\n", 0, 64 * 1024).is_empty());
    assert!(trim_to_last_lines(b"hello\n", 200, 0).is_empty());

    let mut input = String::new();
    for i in 1..=250 {
        input.push_str(&format!("line-{i:03}\n"));
    }
    let trimmed = trim_to_last_lines(input.as_bytes(), HISTORY_TAIL_MAX_LINES, HISTORY_TAIL_MAX_BYTES);
    let text = String::from_utf8(trimmed).expect("utf8");
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines.len(), 200);
    assert_eq!(lines.first().copied(), Some("line-051"));
    assert_eq!(lines.last().copied(), Some("line-250"));

    // Byte cap takes precedence when 200 lines exceed max_bytes.
    let byte_capped = trim_to_last_lines(input.as_bytes(), 200, 32);
    assert!(byte_capped.len() <= 32);
    assert!(String::from_utf8_lossy(&byte_capped).ends_with("line-250\n"));
}

#[tokio::test]
async fn sqlite_save_and_restore_across_reload() {
    let dir = TempDir::new().expect("tempdir");
    let db = Arc::new(Database::open_in_memory().expect("db"));
    let project = ProjectRecord {
        id: "proj-restore".to_string(),
        path: dir.path().to_str().unwrap().to_string(),
        name: "restore".to_string(),
        created_at: chrono::Utc::now(),
    };
    db.insert_project(&project).expect("insert project");

    let term_id = {
        let registry = TerminalRegistry::with_db(Some(dir.path().to_path_buf()), Arc::clone(&db));
        let rec = registry
            .create(
                &project.id,
                &project.path,
                Some("Persisted".to_string()),
                90,
                30,
                true,
            )
            .expect("create");
        let (_snap, mut rx, _status) = registry.subscribe(&rec.id).expect("subscribe");
        registry
            .write(&rec.id, if cfg!(windows) {
                b"echo RESTORE_MARKER_123\rexit\r"
            } else {
                b"echo RESTORE_MARKER_123 && exit\n"
            })
            .expect("write");

        let mut collected = Vec::new();
        let deadline = tokio::time::Instant::now() + Duration::from_secs(if cfg!(windows) { 60 } else { 5 });
        while tokio::time::Instant::now() < deadline {
            if let Ok(Ok(chunk)) = tokio::time::timeout(Duration::from_millis(200), rx.recv()).await
            {
                collected.extend_from_slice(&chunk);
                if String::from_utf8_lossy(&collected).contains("RESTORE_MARKER_123") {
                    break;
                }
            }
        }
        assert!(String::from_utf8_lossy(&collected).contains("RESTORE_MARKER_123"));

        // Wait for the reader thread to exit and flush history_tail to SQLite.
        let mut status_rx = registry.watch_status(&rec.id).expect("watch_status");
        let wait_exit = tokio::time::timeout(Duration::from_secs(if cfg!(windows) { 60 } else { 5 }), async {
            loop {
                if matches!(*status_rx.borrow(), TerminalStatus::Exited { .. }) {
                    break;
                }
                if status_rx.changed().await.is_err() {
                    break;
                }
            }
        })
        .await;
        assert!(wait_exit.is_ok(), "timed out waiting for shell exit flush");
        rec.id
    };

    // Simulate daemon reload with a brand-new TerminalRegistry backed by the same DB.
    let reloaded = TerminalRegistry::with_db(Some(dir.path().to_path_buf()), Arc::clone(&db));
    let listed = reloaded.list(&project.id);
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].id, term_id);
    assert_eq!(listed[0].title, "Persisted");
    assert_eq!(listed[0].cols, 90);
    assert_eq!(listed[0].rows, 30);

    let (snapshot, mut rx, status) = reloaded.subscribe(&term_id).expect("subscribe restored");
    assert_eq!(status, TerminalStatus::Running);
    let snap_text = String::from_utf8_lossy(&snapshot);
    assert!(
        snap_text.contains("RESTORE_MARKER_123"),
        "expected restored snapshot to contain marker, got: {snap_text}"
    );
    assert!(
        snap_text.contains("restored last 200 lines after daemon reload"),
        "expected restore banner in snapshot, got: {snap_text}"
    );

    // Verify lazy-spawned PTY accepts input and produces live output.
    reloaded
        .write(&term_id, b"echo LAZY_SPAWN_OK\n")
        .expect("write lazy");
    let mut live = Vec::new();
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    while tokio::time::Instant::now() < deadline {
        if let Ok(Ok(chunk)) = tokio::time::timeout(Duration::from_millis(200), rx.recv()).await {
            live.extend_from_slice(&chunk);
            if String::from_utf8_lossy(&live).contains("LAZY_SPAWN_OK") {
                break;
            }
        }
    }
    assert!(String::from_utf8_lossy(&live).contains("LAZY_SPAWN_OK"));
    assert!(reloaded.kill(&term_id));
}

#[tokio::test]
async fn kill_for_project_and_cascade_cleanup() {
    let dir = TempDir::new().expect("tempdir");
    let db = Arc::new(Database::open_in_memory().expect("db"));
    let proj_a = ProjectRecord {
        id: "proj-a".to_string(),
        path: dir.path().join("a").to_str().unwrap().to_string(),
        name: "a".to_string(),
        created_at: chrono::Utc::now(),
    };
    let proj_b = ProjectRecord {
        id: "proj-b".to_string(),
        path: dir.path().join("b").to_str().unwrap().to_string(),
        name: "b".to_string(),
        created_at: chrono::Utc::now(),
    };
    std::fs::create_dir_all(&proj_a.path).unwrap();
    std::fs::create_dir_all(&proj_b.path).unwrap();
    db.insert_project(&proj_a).expect("proj_a");
    db.insert_project(&proj_b).expect("proj_b");

    let registry = TerminalRegistry::with_db(Some(dir.path().to_path_buf()), Arc::clone(&db));
    let term_a = registry
        .create(&proj_a.id, &proj_a.path, None, 80, 24, true)
        .expect("term_a");
    let term_b = registry
        .create(&proj_b.id, &proj_b.path, None, 80, 24, true)
        .expect("term_b");

    registry.kill_for_project(&proj_a.id);
    assert!(registry.list(&proj_a.id).is_empty());
    assert_eq!(registry.list(&proj_b.id).len(), 1);
    assert!(!dir.path().join(format!("{}.log", term_a.id)).exists());

    let saved = db.list_saved_terminals().expect("saved");
    assert_eq!(saved.len(), 1);
    assert_eq!(saved[0].0.id, term_b.id);

    // Deleting proj_b from SQLite also cascades project_terminals rows away.
    db.delete_project(&proj_b.id).expect("delete proj_b");
    assert!(db.list_saved_terminals().expect("saved").is_empty());
}

/// Reads terminal output until `tag=<digits>=` appears and returns the number.
#[cfg(unix)]
async fn read_pid(rx: &mut tokio::sync::broadcast::Receiver<Vec<u8>>, seen: &mut String, tag: &str) -> i32 {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
    while tokio::time::Instant::now() < deadline {
        // The echoed command line holds `$$`, so only the output has digits.
        let found = seen.split(&format!("{tag}=")).skip(1).find_map(|rest| {
            let (pid, _) = rest.split_once('=')?;
            pid.parse().ok()
        });
        if let Some(pid) = found {
            return pid;
        }
        if let Ok(Ok(chunk)) = tokio::time::timeout(Duration::from_millis(200), rx.recv()).await {
            seen.push_str(&String::from_utf8_lossy(&chunk));
        }
    }
    panic!("no {tag} pid in terminal output: {seen}");
}

#[cfg(unix)]
#[tokio::test]
async fn closing_a_terminal_ends_its_shell_and_foreground_command() {
    let dir = TempDir::new().expect("tempdir");
    let registry = TerminalRegistry::new(None);
    let record = registry
        .create("proj-close", dir.path().to_str().unwrap(), None, 80, 24, false)
        .expect("create");
    let (_snapshot, mut rx, _status) = registry.subscribe(&record.id).expect("subscribe");
    let mut seen = String::new();

    registry
        .write(&record.id, b"sh -c 'echo \"SHELL=$PPID=\"'\n")
        .expect("write");
    let shell = read_pid(&mut rx, &mut seen, "SHELL").await;
    registry
        .write(&record.id, b"sh -c 'echo \"CHILD=$$=\"; exec sleep 30'\n")
        .expect("write");
    let child = read_pid(&mut rx, &mut seen, "CHILD").await;

    assert!(registry.kill(&record.id));
    let gone = |pid: i32| {
        // SAFETY: signal 0 performs only an existence check.
        unsafe { libc::kill(pid, 0) != 0 }
    };
    let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
    while !(gone(shell) && gone(child)) {
        assert!(
            tokio::time::Instant::now() < deadline,
            "still alive: shell {}, child {}",
            !gone(shell),
            !gone(child)
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}
