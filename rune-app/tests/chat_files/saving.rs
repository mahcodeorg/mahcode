use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use super::*;

struct Directory(PathBuf);

impl Directory {
    fn new() -> Self {
        let path =
            PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(uuid::Uuid::new_v4().to_string());
        fs::create_dir(&path).unwrap();
        Self(path)
    }

    fn file(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}

impl Drop for Directory {
    fn drop(&mut self) {
        let _ = fs::set_permissions(&self.0, fs::Permissions::from_mode(0o700));
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn save_dialog(rt: &mut Runtime<State>, updates: &Receiver<Update>, target: &Path) {
    rt.resolve_file_dialog(Some(target.to_owned())).unwrap();
    settle(rt);
    let saved = updates.recv_timeout(WAIT).unwrap();
    rt.update(move |state, tx| saved(state, Some(tx)));
    assert!(rt.state.toast.is_none());
}

#[test]
fn saves_existing_file_without_folder_write_access() {
    let dir = Directory::new();
    let target = dir.file("report.pdf");
    fs::write(&target, b"old longer contents").unwrap();
    fs::set_permissions(&dir.0, fs::Permissions::from_mode(0o500)).unwrap();
    assert!(fs::write(dir.file("sibling"), b"").is_err());

    let fixture = Fixture::new();
    let (mut rt, updates) = window(&fixture, (1200.0, 800.0), true, false, false);
    press(&mut rt);
    respond(fixture.part(0), "200 OK", b"report");
    until(&mut rt, &updates, |rt| rt.file_dialog_json().is_some());
    save_dialog(&mut rt, &updates, &target);
    assert_eq!(fs::read(target).unwrap(), b"report");
}

#[test]
fn new_file_uses_default_permissions() {
    let dir = Directory::new();
    let target = dir.file("report.pdf");
    let control = dir.file("ordinary-file");
    fs::write(&control, b"").unwrap();
    let fixture = Fixture::new();
    let (mut rt, updates) = window(&fixture, (1200.0, 800.0), true, false, false);
    press(&mut rt);
    respond(fixture.part(0), "200 OK", b"report");
    until(&mut rt, &updates, |rt| rt.file_dialog_json().is_some());
    save_dialog(&mut rt, &updates, &target);
    assert_eq!(
        fs::metadata(target).unwrap().permissions().mode() & 0o777,
        fs::metadata(control).unwrap().permissions().mode() & 0o777
    );
}

#[test]
fn failed_write_removes_new_file() {
    const TARGET: &str = "MAHCODE_TEST_LIMITED_SAVE_PATH";
    if let Some(target) = std::env::var_os(TARGET).map(PathBuf::from) {
        assert!(file_download::save_selected(&target, &[0; 16_384]).is_err());
        assert!(!target.exists());
        return;
    }
    let dir = Directory::new();
    let target = dir.file("incomplete.pdf");
    // Run only this test in a process with a one-block file size limit. An
    // ignored SIGXFSZ makes a subsequent write return EFBIG as on a full disk.
    let output = std::process::Command::new("/bin/sh")
        .args([
            "-c",
            "trap '' XFSZ; ulimit -f 1 && exec \"$@\"",
            "limited-save",
        ])
        .arg(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "chat_files::saving::failed_write_removes_new_file",
        ])
        .env(TARGET, target)
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        output.status.success() && stdout.contains("1 passed"),
        "{stdout}\n{stderr}"
    );
}

#[test]
fn chat_switch_still_offers_and_saves_the_file() {
    let fixture = Fixture::new();
    let (mut rt, updates) = window(&fixture, (1200.0, 800.0), true, false, false);
    press(&mut rt);
    let pending = fixture.part(0);
    rt.update(|state, _| {
        let other = "22222222-2222-3333-4444-555555555555";
        state.open_unlisted(other);
        assert_eq!(state.focused_session_id(), Some(other));
    });
    settle(&mut rt);
    respond(pending, "200 OK", b"garden");
    until(&mut rt, &updates, |rt| rt.file_dialog_json().is_some());
    let dir = Directory::new();
    let target = dir.file("report.pdf");
    save_dialog(&mut rt, &updates, &target);
    assert_eq!(fs::read(target).unwrap(), b"garden");
}

#[test]
fn a_chosen_target_is_saved_after_switching_servers() {
    for fail in [false, true] {
        let fixture = Fixture::new();
        let other = Fixture::new();
        let (mut rt, updates) = window(&fixture, (1200.0, 800.0), true, false, false);
        press(&mut rt);
        respond(fixture.part(0), "200 OK", b"garden");
        until(&mut rt, &updates, |rt| rt.file_dialog_json().is_some());
        let dir = Directory::new();
        let target = dir.file("report.pdf");
        if fail {
            fs::create_dir(&target).unwrap();
        }
        rt.resolve_file_dialog(Some(target.clone())).unwrap();
        settle(&mut rt);
        // Keep the worker's completion queued until the state has switched.
        switch_server(&mut rt, &other);
        let saved = updates.recv_timeout(WAIT).unwrap();
        rt.update(move |state, tx| saved(state, Some(tx)));
        if fail {
            assert_eq!(
                rt.state.toast.as_ref().unwrap().message,
                format!("Could not download {NAME}: The destination is not a regular file")
            );
        } else {
            assert_eq!(fs::read(target).unwrap(), b"garden");
            assert!(rt.state.toast.is_none());
        }
    }
}

#[test]
fn switching_servers_with_the_dialog_open_saves_nothing() {
    let fixture = Fixture::new();
    let other = Fixture::new();
    let (mut rt, updates) = window(&fixture, (1200.0, 800.0), true, false, false);
    press(&mut rt);
    respond(fixture.part(0), "200 OK", b"garden");
    until(&mut rt, &updates, |rt| rt.file_dialog_json().is_some());
    switch_server(&mut rt, &other);
    let dir = Directory::new();
    let target = dir.file("report.pdf");
    rt.resolve_file_dialog(Some(target.clone())).unwrap();
    settle(&mut rt);
    assert!(updates.recv_timeout(Duration::from_millis(200)).is_err());
    assert!(!target.exists());
    assert!(rt.state.toast.is_none());
}
