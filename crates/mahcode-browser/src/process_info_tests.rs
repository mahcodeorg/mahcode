use super::process_info::{
    extract_user_data_dir, normalize_dir_path, parse_linux_cmdline, parse_macos_procargs2,
};

fn build_procargs2(exec_path: &str, padding_nuls: usize, argv: &[&str], env: &[&str]) -> Vec<u8> {
    let mut buf = Vec::new();
    buf.extend_from_slice(&(argv.len() as i32).to_ne_bytes());
    buf.extend_from_slice(exec_path.as_bytes());
    buf.extend(std::iter::repeat_n(0u8, padding_nuls.max(1)));
    for arg in argv {
        buf.extend_from_slice(arg.as_bytes());
        buf.push(0);
    }
    for var in env {
        buf.extend_from_slice(var.as_bytes());
        buf.push(0);
    }
    buf
}

#[test]
fn parses_macos_procargs2_with_spaces_and_padding() {
    let raw = build_procargs2(
        "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
        4,
        &[
            "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
            "--remote-debugging-port=9223",
            "--user-data-dir=/tmp/my bot profile",
        ],
        &["HOME=/Users/tester", "PATH=/usr/bin"],
    );
    let argv = parse_macos_procargs2(&raw);
    assert_eq!(
        argv,
        vec![
            "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
            "--remote-debugging-port=9223",
            "--user-data-dir=/tmp/my bot profile",
        ]
    );
    assert_eq!(
        extract_user_data_dir(&argv).as_deref(),
        Some("/tmp/my bot profile")
    );
}

#[test]
fn parses_macos_procargs2_handles_short_and_zero_argc() {
    assert!(parse_macos_procargs2(&[]).is_empty());
    assert!(parse_macos_procargs2(&[0, 0]).is_empty());
    assert!(parse_macos_procargs2(&0i32.to_ne_bytes()).is_empty());
    assert!(parse_macos_procargs2(&(-1i32).to_ne_bytes()).is_empty());
}

#[test]
fn parses_linux_cmdline_and_extracts_both_user_data_dir_forms() {
    let raw = b"/usr/bin/chromium\0--user-data-dir\0/var/lib/bot profile\0--no-sandbox\0";
    let argv = parse_linux_cmdline(raw);
    assert_eq!(
        extract_user_data_dir(&argv).as_deref(),
        Some("/var/lib/bot profile")
    );

    let repeated = vec![
        "chrome".into(),
        "--user-data-dir=/first".into(),
        "--user-data-dir=/second".into(),
    ];
    assert_eq!(extract_user_data_dir(&repeated).as_deref(), Some("/second"));

    let missing = vec!["chrome".into(), "--remote-debugging-port=9223".into()];
    assert_eq!(extract_user_data_dir(&missing), None);

    let empty = vec!["chrome".into(), "--user-data-dir=".into()];
    assert_eq!(extract_user_data_dir(&empty), None);
}

#[test]
fn normalize_dir_path_canonicalizes_symlinks_and_trims_slashes() {
    let dir = tempfile::tempdir().unwrap();
    let real = dir.path().join("real-profile");
    std::fs::create_dir(&real).unwrap();
    let link = dir.path().join("link-profile");
    std::os::unix::fs::symlink(&real, &link).unwrap();

    assert_eq!(
        normalize_dir_path(&link.to_string_lossy()),
        normalize_dir_path(&real.to_string_lossy()),
    );
    assert_eq!(normalize_dir_path("/nonexistent/bot/dir///"), "/nonexistent/bot/dir");
    assert_eq!(normalize_dir_path("/"), "/");
}
