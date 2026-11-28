//! End-to-end CLI integration tests for the `mahcode` binary.

use std::process::Command;

fn mahcode_bin() -> std::path::PathBuf {
    // CARGO_BIN_EXE_mahcode is set by cargo when running integration tests
    if let Ok(path) = std::env::var("CARGO_BIN_EXE_mahcode") {
        return std::path::PathBuf::from(path);
    }
    // Fallback to target directory
    let mut path = std::env::current_exe().expect("current_exe");
    path.pop(); // drop test binary name
    if path.ends_with("deps") {
        path.pop();
    }
    path.push("mahcode");
    path
}

#[test]
fn test_cli_version_flag() {
    let output = Command::new(mahcode_bin())
        .arg("--version")
        .output()
        .expect("runs mahcode --version");

    assert!(output.status.success(), "exit status must be success");
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains("mahcode"),
        "must contain binary name: {stdout}"
    );
    assert!(
        stdout.contains(env!("CARGO_PKG_VERSION")),
        "must contain version: {stdout}"
    );
}

#[test]
fn test_cli_help_flag() {
    let output = Command::new(mahcode_bin())
        .arg("--help")
        .output()
        .expect("runs mahcode --help");

    assert!(output.status.success(), "exit status must be success");
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("Commands:"), "must list commands: {stdout}");
    assert!(stdout.contains("run"), "must list run: {stdout}");
    assert!(stdout.contains("serve"), "must list serve: {stdout}");
    assert!(stdout.contains("web"), "must list web: {stdout}");
    assert!(stdout.contains("tui"), "must list tui: {stdout}");
    assert!(stdout.contains("config"), "must list config: {stdout}");
}

#[test]
fn test_cli_config_full_dump() {
    let output = Command::new(mahcode_bin())
        .arg("config")
        .output()
        .expect("runs mahcode config");

    assert!(output.status.success(), "exit status must be success");
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains("server_port = 4040"),
        "must show default server_port: {stdout}"
    );
    assert!(
        stdout.contains("server_host = \"127.0.0.1\""),
        "must show default server_host: {stdout}"
    );
}

#[test]
fn test_cli_config_single_key() {
    let output = Command::new(mahcode_bin())
        .args(["config", "server_port"])
        .output()
        .expect("runs mahcode config server_port");

    assert!(output.status.success(), "exit status must be success");
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert_eq!(stdout.trim(), "server_port = 4040");
}

#[test]
fn test_cli_config_unknown_key_fails() {
    let output = Command::new(mahcode_bin())
        .args(["config", "nonexistent_key_xyz"])
        .output()
        .expect("runs mahcode config with unknown key");

    assert!(
        !output.status.success(),
        "exit status must be non-zero for unknown key"
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("unknown configuration key"),
        "must report unknown key: {stderr}"
    );
}
