//! What the operating system does to the processes of one command: the process
//! group on Unix.

#[cfg_attr(unix, path = "unix.rs")]
#[cfg_attr(windows, path = "windows.rs")]
mod os;

pub(crate) use os::{group_alive, signal_group};
