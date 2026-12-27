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
