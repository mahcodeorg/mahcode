use super::{
    cache_dir_from, config_dir_from, data_dir_from, executable_candidates, expand_tilde_with,
    find_executable_preferring_native_with, has_windows_alternate_data_stream_str, home_dir_from,
    is_env_file_name_for, is_windows_batch_script, path_is_within_str, strip_verbatim_prefix,
    strip_verbatim_str, system_protected_dirs_from, xdg_config_root_from,
};
#[cfg(unix)]
use super::{
    find_executable_in_dirs, find_executable_in_dirs_with, find_executable_in_path_var, home_dir,
    home_dir_or_account,
};
use std::ffi::OsStr;
#[cfg(unix)]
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

#[test]
fn app_dirs_unix_match_old_formulas_exhaustively() {
    let home_values: [Option<&str>; 3] = [Some("/home/alice"), Some(""), None];
    let xdg_values: [Option<&str>; 3] = [Some("/xdg/root"), Some(""), None];
    let data_values: [Option<&str>; 3] = [Some("/custom/data"), Some(""), None];
    let appdata = Some(OsStr::new(r"C:\Users\alice\AppData\Roaming"));
    let local_appdata = Some(OsStr::new(r"C:\Users\alice\AppData\Local"));

    for home_raw in home_values {
        let home_os = home_raw.map(OsStr::new);
        let home = home_dir_from(home_os, None, None, None, false);

        // config_dir: old formula = home_dir()?.join(".config").join("mahcode")
        let old_config = home.as_ref().map(|h| h.join(".config").join("mahcode"));
        assert_eq!(
            config_dir_from(appdata, home.as_deref(), false),
            old_config,
            "config_dir parity failed for home={home_raw:?}"
        );

        for xdg_raw in xdg_values {
            let xdg_os = xdg_raw.map(OsStr::new);

            // xdg_config_root: old formula = non-empty XDG_CONFIG_HOME else home?.join(".config")
            let old_xdg_root = xdg_os
                .filter(|v| !v.is_empty())
                .map(PathBuf::from)
                .or_else(|| home.as_ref().map(|h| h.join(".config")));
            assert_eq!(
                xdg_config_root_from(xdg_os, appdata, home.as_deref(), false),
                old_xdg_root,
                "xdg_config_root parity failed for home={home_raw:?} xdg={xdg_raw:?}"
            );

            // cache_dir: old formula = non-empty XDG_CACHE_HOME/mahcode else home?.join(".cache/mahcode")
            let old_cache = xdg_os
                .filter(|v| !v.is_empty())
                .map(|v| PathBuf::from(v).join("mahcode"))
                .or_else(|| home.as_ref().map(|h| h.join(".cache").join("mahcode")));
            assert_eq!(
                cache_dir_from(xdg_os, local_appdata, home.as_deref(), false),
                old_cache,
                "cache_dir parity failed for home={home_raw:?} xdg={xdg_raw:?}"
            );
        }

        for data_raw in data_values {
            let data_os = data_raw.map(OsStr::new);
            // data_dir: old formula = non-empty MAHCODE_DATA_DIR else home?.join(".local/share/mahcode")
            let old_data = data_os
                .filter(|v| !v.is_empty())
                .map(PathBuf::from)
                .or_else(|| home.as_ref().map(|h| h.join(".local").join("share").join("mahcode")));
            assert_eq!(
                data_dir_from(data_os, local_appdata, home.as_deref(), false),
                old_data,
                "data_dir parity failed for home={home_raw:?} data={data_raw:?}"
            );
        }
    }
}

#[test]
fn app_dirs_windows_precedence_and_fallbacks() {
    let home = Path::new(r"C:\Users\alice");
    let appdata = OsStr::new(r"C:\Users\alice\AppData\Roaming");
    let local_appdata = OsStr::new(r"C:\Users\alice\AppData\Local");
    let xdg = OsStr::new(r"D:\xdg");
    let custom_data = OsStr::new(r"D:\mahcode-data");
    let empty = OsStr::new("");

    // config_dir
    assert_eq!(
        config_dir_from(Some(appdata), Some(home), true),
        Some(PathBuf::from(appdata).join("mahcode"))
    );
    assert_eq!(
        config_dir_from(Some(empty), Some(home), true),
        Some(home.join(".config").join("mahcode"))
    );
    assert_eq!(
        config_dir_from(None, Some(home), true),
        Some(home.join(".config").join("mahcode"))
    );
    assert_eq!(config_dir_from(None, None, true), None);

    // xdg_config_root
    assert_eq!(
        xdg_config_root_from(Some(xdg), Some(appdata), Some(home), true),
        Some(PathBuf::from(xdg))
    );
    assert_eq!(
        xdg_config_root_from(Some(empty), Some(appdata), Some(home), true),
        Some(PathBuf::from(appdata))
    );
    assert_eq!(
        xdg_config_root_from(None, Some(empty), Some(home), true),
        Some(home.join(".config"))
    );
    assert_eq!(xdg_config_root_from(None, None, None, true), None);

    // data_dir
    assert_eq!(
        data_dir_from(Some(custom_data), Some(local_appdata), Some(home), true),
        Some(PathBuf::from(custom_data))
    );
    assert_eq!(
        data_dir_from(Some(empty), Some(local_appdata), Some(home), true),
        Some(PathBuf::from(local_appdata).join("mahcode"))
    );
    assert_eq!(
        data_dir_from(None, Some(empty), Some(home), true),
        Some(home.join(".local").join("share").join("mahcode"))
    );
    assert_eq!(data_dir_from(None, None, None, true), None);

    // cache_dir
    assert_eq!(
        cache_dir_from(Some(xdg), Some(local_appdata), Some(home), true),
        Some(PathBuf::from(xdg).join("mahcode"))
    );
    assert_eq!(
        cache_dir_from(Some(empty), Some(local_appdata), Some(home), true),
        Some(PathBuf::from(local_appdata).join("mahcode").join("cache"))
    );
    assert_eq!(
        cache_dir_from(None, Some(empty), Some(home), true),
        Some(home.join(".cache").join("mahcode"))
    );
    assert_eq!(cache_dir_from(None, None, None, true), None);
}

#[test]
fn strip_verbatim_handles_drive_and_unc_prefixes() {
    assert_eq!(strip_verbatim_str(r"\\?\C:\Users\dev\code"), r"C:\Users\dev\code");
    assert_eq!(strip_verbatim_str(r"\\?\UNC\server\share\dir"), r"\\server\share\dir");
    assert_eq!(strip_verbatim_str(r"\\?\unc\server\share"), r"\\server\share");
    assert_eq!(strip_verbatim_str(r"\\?\"), r"\\?\");
    assert_eq!(
        strip_verbatim_str(r"\\?\GLOBALROOT\Device\Harddisk0"),
        r"\\?\GLOBALROOT\Device\Harddisk0"
    );
    assert_eq!(strip_verbatim_str(r"\\?\Volume{abc-123}\"), r"\\?\Volume{abc-123}\");
    assert_eq!(strip_verbatim_str(r"\\?\C:/forward/slash"), r"C:/forward/slash");
    assert_eq!(strip_verbatim_str("/home/dev/code"), "/home/dev/code");
    assert_eq!(strip_verbatim_str(r"C:\plain\path"), r"C:\plain\path");
    #[cfg(windows)]
    assert_eq!(
        strip_verbatim_prefix(PathBuf::from(r"\\?\C:\repo")),
        PathBuf::from(r"C:\repo")
    );
    #[cfg(not(windows))]
    assert_eq!(
        strip_verbatim_prefix(PathBuf::from(r"\\?\C:\repo")),
        PathBuf::from(r"\\?\C:\repo")
    );
    assert_eq!(
        strip_verbatim_prefix(PathBuf::from("/tmp/repo")),
        PathBuf::from("/tmp/repo")
    );
}

#[test]
fn expand_tilde_handles_separators_and_ignores_other_users() {
    let home = Path::new("/home/alice");

    assert_eq!(expand_tilde_with("~", Some(home), false), home);
    assert_eq!(
        expand_tilde_with("~/docs/a.txt", Some(home), false),
        home.join("docs/a.txt")
    );
    assert_eq!(
        expand_tilde_with(r"~\docs\a.txt", Some(home), false),
        PathBuf::from(r"~\docs\a.txt")
    );
    assert_eq!(
        expand_tilde_with(r"~\docs\a.txt", Some(home), true),
        home.join(r"docs\a.txt")
    );
    assert_eq!(
        expand_tilde_with("~alice/docs", Some(home), true),
        PathBuf::from("~alice/docs")
    );
    assert_eq!(
        expand_tilde_with("~alice", Some(home), false),
        PathBuf::from("~alice")
    );
    assert_eq!(
        expand_tilde_with("~/docs", None, true),
        PathBuf::from("~/docs")
    );
    assert_eq!(
        expand_tilde_with("~", Some(Path::new("")), false),
        PathBuf::from("~")
    );
    assert_eq!(
        expand_tilde_with("~/docs", Some(Path::new("")), true),
        PathBuf::from("~/docs")
    );
    assert_eq!(
        expand_tilde_with("/abs/path", Some(home), true),
        PathBuf::from("/abs/path")
    );
}

#[test]
fn path_is_within_str_handles_unix_and_windows_rules() {
    // Unix: exact component prefix matching.
    assert!(path_is_within_str("/home/me/sub", "/home/me", false));
    assert!(path_is_within_str("/home/me", "/home/me", false));
    assert!(!path_is_within_str("/home/me2", "/home/me", false));
    assert!(!path_is_within_str("/home/Me/sub", "/home/me", false));

    // Windows: case-insensitive, slash normalization, verbatim & UNC stripping, trailing slashes.
    assert!(path_is_within_str(r"C:\Users\Me\sub", "c:/users/me", true));
    assert!(path_is_within_str(r"C:\Users\Me\", r"c:\users\me", true));
    assert!(path_is_within_str(r"\\?\C:\Users\Me\sub", r"C:\Users\Me", true));
    assert!(path_is_within_str(r"C:\Users\Me\sub", r"\\?\C:\Users\Me", true));
    assert!(path_is_within_str(
        r"\\?\UNC\server\share\sub",
        r"\\server\share",
        true
    ));
    assert!(path_is_within_str(
        r"\\server\share\sub",
        r"\\?\UNC\SERVER\SHARE\",
        true
    ));
    assert!(path_is_within_str(r"C:\foo", r"C:\", true));

    // Windows negative cases.
    assert!(!path_is_within_str(r"C:\Users\Me2", r"C:\Users\Me", true));
    assert!(!path_is_within_str(r"D:\Users\Me\sub", r"C:\Users\Me", true));
    assert!(!path_is_within_str(
        r"\\server\share2\sub",
        r"\\server\share",
        true
    ));
    assert!(!path_is_within_str(
        r"server\share\sub",
        r"\\server\share",
        true
    ));
    // Rejects un-normalized `..` traversal components.
    assert!(!path_is_within_str(
        r"C:\Users\Me\..\Other",
        r"C:\Users\Me",
        true
    ));
    assert!(!path_is_within_str(
        r"C:\Users\Me\sub",
        r"C:\Users\Me\..",
        true
    ));
    // Rejects bare drive roots, drive-relative paths, and incomplete UNC roots.
    assert!(!path_is_within_str(r"C:\Users\alice\secret", r"C:", true));
    assert!(!path_is_within_str(r"C:relative", r"C:\", true));
    assert!(!path_is_within_str(r"\\server\share\sub", r"\\", true));
    assert!(!path_is_within_str(r"\\server\share\sub", r"\\server", true));
    assert!(!path_is_within_str("", r"C:\Users\Me", true));
    assert!(!path_is_within_str(r"C:\Users\Me", "", true));
}

#[test]
fn is_env_file_name_respects_os_case_sensitivity() {
    assert!(is_env_file_name_for(OsStr::new(".env"), false));
    assert!(!is_env_file_name_for(OsStr::new(".ENV"), false));
    assert!(!is_env_file_name_for(OsStr::new(".env."), false));
    assert!(!is_env_file_name_for(OsStr::new(".env "), false));
    assert!(!is_env_file_name_for(OsStr::new(".env.local"), false));

    assert!(is_env_file_name_for(OsStr::new(".env"), true));
    assert!(is_env_file_name_for(OsStr::new(".ENV"), true));
    assert!(is_env_file_name_for(OsStr::new(".Env"), true));
    assert!(is_env_file_name_for(OsStr::new(".env."), true));
    assert!(is_env_file_name_for(OsStr::new(".env "), true));
    assert!(is_env_file_name_for(OsStr::new(".ENV. "), true));
    assert!(is_env_file_name_for(OsStr::new(".env::$DATA"), true));
    assert!(is_env_file_name_for(OsStr::new(".env:x"), true));
    assert!(is_env_file_name_for(OsStr::new(".ENV.:stream"), true));
    assert!(!is_env_file_name_for(OsStr::new(".env::$DATA"), false));
    assert!(!is_env_file_name_for(OsStr::new(".env:x"), false));
    assert!(!is_env_file_name_for(OsStr::new(".env.local"), true));
}

#[test]
fn path_is_within_str_uses_unicode_case_folding_on_windows_only() {
    assert!(path_is_within_str(
        r"C:\Users\ä\sub",
        r"C:\Users\Ä",
        true
    ));
    assert!(path_is_within_str(
        r"C:\Users\Ä\secret",
        r"c:\users\ä",
        true
    ));
    // Unix must remain case-sensitive for non-ASCII characters as well.
    assert!(!path_is_within_str("/home/ä/sub", "/home/Ä", false));
    assert!(!path_is_within_str("/home/Ä/sub", "/home/ä", false));
}

#[test]
fn has_windows_alternate_data_stream_str_detects_ntfs_streams() {
    assert!(has_windows_alternate_data_stream_str(".env::$DATA", true));
    assert!(has_windows_alternate_data_stream_str(".env:x", true));
    assert!(has_windows_alternate_data_stream_str(
        r"C:\repo\file:stream",
        true
    ));
    assert!(has_windows_alternate_data_stream_str(
        r"\\?\C:\repo\file:stream",
        true
    ));
    assert!(has_windows_alternate_data_stream_str(
        r"\\server\share\file:ads",
        true
    ));
    assert!(has_windows_alternate_data_stream_str(
        r"C:\dir:stream\file.txt",
        true
    ));
    assert!(!has_windows_alternate_data_stream_str(
        r"C:\repo\file.txt",
        true
    ));
    assert!(!has_windows_alternate_data_stream_str(
        r"\\?\C:\repo\file.txt",
        true
    ));
    assert!(!has_windows_alternate_data_stream_str(
        r"\\server\share\file.txt",
        true
    ));
    // Unix allows `:` in filenames.
    assert!(!has_windows_alternate_data_stream_str("foo:bar", false));
    assert!(!has_windows_alternate_data_stream_str(".env::$DATA", false));
}

#[test]
fn system_protected_dirs_from_matches_unix_and_windows_defaults() {
    assert_eq!(
        system_protected_dirs_from(None, None, None, None, false),
        ["/usr", "/etc", "/proc", "/sys", "/dev", "/boot", "/var/lib"]
            .into_iter()
            .map(PathBuf::from)
            .collect::<Vec<_>>()
    );
    assert_eq!(
        system_protected_dirs_from(
            Some(OsStr::new("")),
            None,
            Some(OsStr::new(r"D:\PF86")),
            Some(OsStr::new(r"D:\ProgramData")),
            true,
        ),
        vec![
            PathBuf::from(r"C:\Windows"),
            PathBuf::from(r"C:\Program Files"),
            PathBuf::from(r"D:\PF86"),
            PathBuf::from(r"D:\ProgramData"),
        ]
    );
}

#[test]
fn find_executable_preferring_native_picks_exe_over_earlier_cmd() {
    let npm_dir = PathBuf::from("/fake/npm");
    let local_bin = PathBuf::from("/fake/local/bin");
    let cmd_path = npm_dir.join("claude.CMD");
    let exe_path = local_bin.join("claude.EXE");

    // Native .exe in a later dir wins over .cmd in an earlier dir on Windows.
    let found = find_executable_preferring_native_with(
        "claude",
        vec![npm_dir.clone(), local_bin.clone()],
        Some(".EXE;.CMD"),
        true,
        |p| p == cmd_path || p == exe_path,
    );
    assert_eq!(found, Some(exe_path));

    // Falls back to .cmd when no native .exe exists anywhere.
    let found_shim = find_executable_preferring_native_with(
        "claude",
        vec![npm_dir, local_bin],
        Some(".EXE;.CMD"),
        true,
        |p| p == cmd_path,
    );
    assert_eq!(found_shim, Some(cmd_path));
}

#[test]
fn find_executable_preferring_native_preserves_order_on_unix() {
    let first = PathBuf::from("/first");
    let second = PathBuf::from("/second");
    let found = find_executable_preferring_native_with(
        "claude",
        vec![first.clone(), second.clone()],
        None,
        false,
        |p| p == first.join("claude") || p == second.join("claude"),
    );
    assert_eq!(found, Some(first.join("claude")));
}
