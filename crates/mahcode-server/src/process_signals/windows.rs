//! Not handled yet: liveness reads as `false` and termination is unsupported.

use std::time::Duration;

pub(crate) fn pid_alive(_pid: u32) -> bool {
    false
}

pub(super) fn group_alive(_pgid: i32) -> bool {
    false
}

pub(crate) fn terminate_group(_pid: u32, _grace: Duration) -> Result<(), String> {
    Err("killing background processes is not supported on this platform".into())
}
