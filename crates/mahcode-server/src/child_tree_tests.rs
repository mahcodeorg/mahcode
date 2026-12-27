//! Unit tests for [`crate::child_tree`].

use super::{adopt, prepare};
use tokio::process::Command;

#[cfg(unix)]
#[test]
fn unix_guard_is_zero_sized_noop() {
    use super::ChildTreeGuard;
    assert_eq!(std::mem::size_of::<ChildTreeGuard>(), 0);
    let guard = ChildTreeGuard::default();
    guard.kill();
    drop(guard);
}

#[tokio::test]
async fn prepare_and_adopt_allow_child_to_run_and_exit() {
    #[cfg(unix)]
    let mut cmd = Command::new("true");
    #[cfg(windows)]
    let mut cmd = {
        let mut c = Command::new("cmd");
        c.args(["/C", "exit", "0"]);
        c
    };

    prepare(&mut cmd);
    let mut child = cmd.spawn().expect("spawn test child");
    let guard = adopt(&mut child).expect("adopt test child");
    let status = child.wait().await.expect("wait for test child");
    assert!(status.success(), "expected zero exit, got {status:?}");
    guard.kill();
    drop(guard);
}

#[cfg(windows)]
mod windows_grandchild_tests {
    use std::process::Stdio;
    use std::time::Duration;

    use tokio::io::{AsyncBufReadExt, BufReader};
    use tokio::process::Command;

    use super::super::{ChildTreeGuard, adopt, prepare};

    const PATIENCE: Duration = Duration::from_secs(15);

    fn running(pid: u32) -> bool {
        let listed = std::process::Command::new("tasklist")
            .args(["/NH", "/FO", "CSV", "/FI", &format!("PID eq {pid}")])
            .output()
            .expect("tasklist runs");
        String::from_utf8_lossy(&listed.stdout).contains(&format!("\"{pid}\""))
    }

    async fn wait_until(what: &str, mut done: impl FnMut() -> bool) {
        let deadline = tokio::time::Instant::now() + PATIENCE;
        while !done() {
            assert!(tokio::time::Instant::now() < deadline, "timed out: {what}");
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }

    async fn spawn_grandchild(exit_direct_child: bool) -> (tokio::process::Child, ChildTreeGuard, u32) {
        let tail = if exit_direct_child {
            "exit 0"
        } else {
            "Start-Sleep -Seconds 90"
        };
        let script = format!(
            "$p = Start-Process ping.exe -ArgumentList '-n','90','127.0.0.1' -WindowStyle Hidden -PassThru; \
             Write-Output ('GRANDCHILD=' + $p.Id + ';'); \
             {tail}"
        );
        let mut cmd = Command::new("powershell.exe");
        cmd.args(["-NoProfile", "-Command", &script])
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        prepare(&mut cmd);
        let mut child = cmd.spawn().expect("spawn powershell child");
        let guard = adopt(&mut child).expect("adopt powershell child into job");

        let stdout = child.stdout.take().expect("piped stdout");
        let mut lines = BufReader::new(stdout).lines();
        let mut grandchild_pid = None;
        let deadline = tokio::time::Instant::now() + PATIENCE;
        while grandchild_pid.is_none() {
            let line = tokio::time::timeout_at(deadline, lines.next_line())
                .await
                .expect("timed out waiting for grandchild pid")
                .expect("read stdout line")
                .expect("child printed grandchild pid before EOF");
            if let Some(rest) = line.split("GRANDCHILD=").nth(1)
                && let Some(digits) = rest.split(';').next()
                && let Ok(pid) = digits.trim().parse::<u32>()
            {
                grandchild_pid = Some(pid);
            }
        }
        let grandchild_pid = grandchild_pid.expect("grandchild pid parsed");
        assert!(guard.is_active(), "job should be active while grandchild runs");
        assert!(running(grandchild_pid), "grandchild should be running");
        (child, guard, grandchild_pid)
    }

    #[tokio::test]
    async fn explicit_kill_terminates_grandchild() {
        let (mut child, guard, grandchild_pid) = spawn_grandchild(false).await;
        guard.kill();
        wait_until("grandchild killed explicitly", || !running(grandchild_pid)).await;
        wait_until("job inactive after kill", || !guard.is_active()).await;
        let _ = child.wait().await;
    }

    #[tokio::test]
    async fn dropping_guard_terminates_grandchild() {
        let (mut child, guard, grandchild_pid) = spawn_grandchild(false).await;
        drop(guard);
        wait_until("grandchild killed on drop", || !running(grandchild_pid)).await;
        let _ = child.wait().await;
    }

    #[tokio::test]
    async fn grandchild_survives_direct_child_exit_until_guard_drops() {
        let (mut child, guard, grandchild_pid) = spawn_grandchild(true).await;
        let status = child.wait().await.expect("direct child exits");
        assert!(status.success(), "expected direct child exit 0, got {status:?}");
        assert!(
            guard.is_active(),
            "job should remain active after direct child exits"
        );
        assert!(
            running(grandchild_pid),
            "grandchild should still be running after direct child exits"
        );
        drop(guard);
        wait_until("grandchild killed when guard drops after child exit", || {
            !running(grandchild_pid)
        })
        .await;
    }
}
