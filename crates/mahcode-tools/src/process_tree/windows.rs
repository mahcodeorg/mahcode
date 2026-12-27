//! Process trees are not handled yet.

use crate::process_group::Signal;

pub(crate) fn group_alive(_pgid: i32) -> bool {
    false
}

pub(crate) fn signal_group(_pgid: i32, _signal: Signal) {}
