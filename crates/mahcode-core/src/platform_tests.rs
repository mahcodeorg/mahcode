use super::{
    executable_candidates, find_executable_in_dirs, find_executable_in_dirs_with,
    find_executable_in_path_var, home_dir, home_dir_from, home_dir_or_account,
    is_windows_batch_script,
};
use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};

#[test]
fn home_dir_on_unix_uses_only_non_empty_home() {
    let home = OsStr::new("/home/alice");
    let profile = OsStr::new(r"C:\Users\alice");
    let drive = OsStr::new("D:");
    let path = OsStr::new(r"\Users\alice");

    assert_eq!(
        home_dir_from(Some(home), Some(profile), Some(drive), Some(path), false),
        Some(PathBuf::from("/home/alice"))
    );
    assert_eq!(
        home_dir_from(
            Some(OsStr::new("")),
            Some(profile),
            Some(drive),
            Some(path),
            false
        ),
        None
    );
    assert_eq!(
        home_dir_from(None, Some(profile), Some(drive), Some(path), false),
        None
    );
}

#[test]
fn home_dir_on_windows_prefers_home_then_userprofile_then_homedrive_homepath() {
    let home = OsStr::new("/home/alice");
    let profile = OsStr::new(r"C:\Users\alice");
    let drive = OsStr::new("D:");
    let path = OsStr::new(r"\Users\alice");

    assert_eq!(
        home_dir_from(Some(home), Some(profile), Some(drive), Some(path), true),
        Some(PathBuf::from("/home/alice"))
    );
    assert_eq!(
        home_dir_from(
            Some(OsStr::new("")),
            Some(profile),
            Some(drive),
            Some(path),
            true
        ),
        Some(PathBuf::from(r"C:\Users\alice"))
    );
    assert_eq!(
        home_dir_from(None, Some(OsStr::new("")), Some(drive), Some(path), true),
        Some(PathBuf::from(r"D:\Users\alice"))
    );
    assert_eq!(
        home_dir_from(None, None, Some(drive), Some(OsStr::new("")), true),
        None
    );
    assert_eq!(home_dir_from(None, None, None, path.into(), true), None);
    assert_eq!(home_dir_from(None, None, None, None, true), None);
}

#[test]
fn executable_candidates_on_unix_returns_name_only() {
    assert_eq!(executable_candidates("agy", None, false), vec!["agy"]);
    assert_eq!(
        executable_candidates("agy", Some(".EXE;.CMD"), false),
        vec!["agy"]
    );
    assert_eq!(
        executable_candidates("tool.sh", None, false),
        vec!["tool.sh"]
    );
    assert!(executable_candidates("", None, false).is_empty());
}

#[test]
fn executable_candidates_on_windows_uses_default_and_custom_pathext() {
    assert_eq!(
        executable_candidates("agy", None, true),
        vec!["agy.COM", "agy.EXE", "agy.BAT", "agy.CMD"]
    );
    assert_eq!(
        executable_candidates("agy", Some(""), true),
        vec!["agy.COM", "agy.EXE", "agy.BAT", "agy.CMD"]
    );
    assert_eq!(
        executable_candidates("agy", Some(" ; "), true),
        vec!["agy.COM", "agy.EXE", "agy.BAT", "agy.CMD"]
    );
    assert_eq!(
        executable_candidates("claude", Some(".exe;.cmd;BAT"), true),
        vec!["claude.exe", "claude.cmd", "claude.BAT"]
    );
    // Dotted names like `tool-1.2` do not end in a PATHEXT extension, so they
    // must still be expanded rather than treated as already having an extension.
    assert_eq!(
        executable_candidates("tool-1.2", None, true),
        vec![
            "tool-1.2.COM",
            "tool-1.2.EXE",
            "tool-1.2.BAT",
            "tool-1.2.CMD"
        ]
    );
    assert_eq!(
        executable_candidates("codex.exe", Some(".COM;.EXE;.BAT;.CMD"), true),
        vec!["codex.exe"]
    );
    assert_eq!(
        executable_candidates("codex.cmd", None, true),
        vec!["codex.cmd"]
    );
    assert_eq!(
        executable_candidates("script.bat", None, true),
        vec!["script.bat"]
    );
    assert!(executable_candidates("", None, true).is_empty());
}

#[cfg(unix)]
#[test]
fn windows_lookup_skips_bare_npm_shim_and_prefers_exe_over_cmd() {
    let tmp = TempDirGuard::new("mahcode-platform-win-test");
    let dir = tmp.path();

    // Simulate npm installing bare shell script `claude`, `claude.cmd`, and `claude.ps1`.
    let bare = dir.join("claude");
    let cmd = dir.join("claude.CMD");
    let ps1 = dir.join("claude.ps1");
    fs::write(&bare, "#!/bin/sh\n").unwrap();
    fs::write(&cmd, "@echo off\n").unwrap();
    fs::write(&ps1, "Write-Host hi\n").unwrap();

    let found_cmd = find_executable_in_dirs_with(
        "claude",
        [dir.to_path_buf()],
        None,
        true,
        |p| p.is_file(),
    );
    assert_eq!(found_cmd, Some(cmd));

    // When `claude.EXE` is also present, it must win ahead of `.BAT` / `.CMD`.
    let exe = dir.join("claude.EXE");
    fs::write(&exe, "MZ").unwrap();
    let found_exe = find_executable_in_dirs_with(
        "claude",
        [dir.to_path_buf()],
        None,
        true,
        |p| p.is_file(),
    );
    assert_eq!(found_exe, Some(exe));
}

#[test]
fn is_windows_batch_script_is_case_insensitive() {
    assert!(is_windows_batch_script(Path::new("agy.cmd")));
    assert!(is_windows_batch_script(Path::new("AGY.CMD")));
    assert!(is_windows_batch_script(Path::new("tool.bat")));
    assert!(is_windows_batch_script(Path::new(r"C:\bin\Tool.BaT")));
    assert!(!is_windows_batch_script(Path::new("agy.exe")));
    assert!(!is_windows_batch_script(Path::new("agy.sh")));
    assert!(!is_windows_batch_script(Path::new("agy")));
    assert!(!is_windows_batch_script(Path::new("cmd")));
}

#[cfg(unix)]
struct TempDirGuard(PathBuf);

#[cfg(unix)]
impl TempDirGuard {
    fn new(prefix: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("{prefix}-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).expect("create temp dir");
        Self(dir)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

#[cfg(unix)]
impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[cfg(unix)]
#[test]
fn find_executable_in_dirs_checks_order_and_exec_bit() {
    use std::os::unix::fs::PermissionsExt;

    let tmp = TempDirGuard::new("mahcode-platform-test");
    let first = tmp.path().join("first");
    let second = tmp.path().join("second");
    fs::create_dir_all(&first).unwrap();
    fs::create_dir_all(&second).unwrap();

    // Non-executable file in first dir must be skipped.
    let non_exec = first.join("mybin");
    fs::write(&non_exec, "#!/bin/sh\n").unwrap();
    let mut perms = fs::metadata(&non_exec).unwrap().permissions();
    perms.set_mode(0o644);
    fs::set_permissions(&non_exec, perms).unwrap();

    // Executable file in second dir must be found.
    let exec = second.join("mybin");
    fs::write(&exec, "#!/bin/sh\n").unwrap();
    let mut perms = fs::metadata(&exec).unwrap().permissions();
    perms.set_mode(0o755);
    fs::set_permissions(&exec, perms).unwrap();

    let found = find_executable_in_dirs("mybin", [first, second]);
    assert_eq!(found, Some(exec));
    assert_eq!(
        find_executable_in_dirs("missing-bin", [tmp.path().to_path_buf()]),
        None
    );
}

#[cfg(unix)]
#[test]
fn find_executable_in_path_var_skips_empty_segments() {
    let tmp = TempDirGuard::new("mahcode-platform-empty-path");
    let exec = tmp.path().join("only-in-cwd");
    fs::write(&exec, "#!/bin/sh\n").unwrap();
    {
        use std::os::unix::fs::PermissionsExt;
        let mut perms = fs::metadata(&exec).unwrap().permissions();
        perms.set_mode(0o755);
        fs::set_permissions(&exec, perms).unwrap();
    }

    // Empty PATH must never search the current working directory.
    assert_eq!(find_executable_in_path_var("only-in-cwd", OsStr::new("")), None);
    assert_eq!(find_executable_in_path_var("only-in-cwd", OsStr::new("::")), None);

    // Valid directory still resolves normally.
    let found = find_executable_in_path_var(
        "only-in-cwd",
        &std::env::join_paths([Path::new(""), tmp.path()]).unwrap(),
    );
    assert_eq!(found, Some(exec));
}

#[cfg(unix)]
#[test]
fn home_dir_or_account_falls_back_when_home_is_unset() {
    const CHILD_MARKER: &str = "MAHCODE_PLATFORM_HOME_CHILD";
    if std::env::var_os(CHILD_MARKER).is_some() {
        assert_eq!(home_dir(), None);
        assert!(home_dir_or_account().is_some());
        return;
    }

    let status = std::process::Command::new(std::env::current_exe().expect("current_exe"))
        .args([
            "--exact",
            "platform::platform_tests::home_dir_or_account_falls_back_when_home_is_unset",
        ])
        .env_remove("HOME")
        .env(CHILD_MARKER, "1")
        .status()
        .expect("spawn child test");
    assert!(status.success(), "child test exited with {status}");
}
