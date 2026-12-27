use std::path::{Path, PathBuf};
use std::time::Duration;

use super::*;

/// Writes an executable from another process, so no write handle of this one can
/// be inherited by a parallel spawn ("text file busy").
pub(crate) fn script(path: &Path, body: &str) -> PathBuf {
    use std::io::Write;
    let mut writer = std::process::Command::new("sh")
        .args(["-c", "cat > \"$0\" && chmod 755 \"$0\""])
        .arg(path)
        .stdin(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    writer.stdin.take().unwrap().write_all(format!("#!/bin/sh\n{body}\n").as_bytes()).unwrap();
    assert!(writer.wait().unwrap().success());
    path.to_path_buf()
}

/// Waits for the process to be gone (a zombie counts as gone).
pub(crate) async fn gone(pid: &str) -> bool {
    let pid: libc::pid_t = pid.trim().parse().expect("a pid");
    for _ in 0..100 {
        // SAFETY: signal 0 only asks whether the process exists.
        let exists = unsafe { libc::kill(pid, 0) } == 0;
        let zombie = std::fs::read_to_string(format!("/proc/{pid}/stat"))
            .is_ok_and(|stat| stat.rsplit_once(')').is_some_and(|(_, rest)| rest.trim_start().starts_with('Z')));
        if !exists || zombie {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    false
}

/// An installer run with a fake `curl` that prints `served` and ends with `code`.
async fn install(dir: &Path, served: &str, code: u8) -> Result<(), String> {
    std::fs::write(dir.join("served"), served).unwrap();
    let curl = script(
        &dir.join("curl"),
        &format!("cat '{}'\n[ {code} = 0 ] || echo 'curl: (22) The requested URL returned error' >&2\nexit {code}", dir.join("served").display()),
    );
    let mut cmd = script_command("Fake", "https://example.invalid/install.sh", |tool| match tool {
        "bash" => Some(PathBuf::from("/bin/bash")),
        _ => Some(curl.clone()),
    })?;
    cmd.env("PATH", format!("{}:/usr/bin:/bin", dir.display()));
    run_command("Fake", cmd, Duration::from_secs(20)).await
}

#[tokio::test]
async fn runs_a_bash_script_that_dash_cannot() {
    let dir = tempfile::tempdir().unwrap();
    let done = dir.path().join("done");
    let served = format!("set -o pipefail\nif [[ -n x ]]; then touch '{}'; fi\n", done.display());
    install(dir.path(), &served, 0).await.unwrap();
    assert!(done.exists());
}

#[tokio::test]
async fn a_failed_or_empty_download_fails_the_install() {
    let dir = tempfile::tempdir().unwrap();
    let ran = dir.path().join("ran");
    let error = install(dir.path(), &format!("touch '{}'", ran.display()), 22).await.unwrap_err();
    assert!(error.contains("curl: (22)"), "{error}");
    assert!(!ran.exists(), "a partial download must not run");
    let error = install(dir.path(), "", 0).await.unwrap_err();
    assert!(error.contains("empty"), "{error}");
}

#[test]
fn a_missing_tool_is_named() {
    for missing in ["bash", "curl"] {
        let error = script_command("Claude Code", "https://claude.ai/install.sh", |tool| {
            (tool != missing).then(|| PathBuf::from("/bin/true"))
        })
        .unwrap_err();
        assert!(error.contains(&format!("needs {missing}")), "{error}");
        assert!(error.contains("curl -fsSL https://claude.ai/install.sh | bash"), "{error}");
    }
}

#[tokio::test]
async fn nothing_stays_behind_after_an_install_or_a_timeout() {
    let dir = tempfile::tempdir().unwrap();
    let pid_file = dir.path().join("pid");
    // A helper left in the background keeps the pipes open.
    let served = format!("sleep 60 &\necho $! > '{}'\n", pid_file.display());
    install(dir.path(), &served, 0).await.unwrap();
    assert!(gone(&std::fs::read_to_string(&pid_file).unwrap()).await);

    let mut cmd = Command::new("/bin/sh");
    cmd.args(["-c", "sleep 60 & echo $! > \"$0\"; wait"]).arg(&pid_file);
    let error = run_command("Fake", cmd, Duration::from_secs(1)).await.unwrap_err();
    assert!(error.contains("Timed out"), "{error}");
    assert!(gone(&std::fs::read_to_string(&pid_file).unwrap()).await);
}
