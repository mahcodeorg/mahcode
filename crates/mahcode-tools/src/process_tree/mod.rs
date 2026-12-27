//! What the operating system does to the processes of one command: the process
//! group on Unix, a job object on Windows.

#[cfg_attr(unix, path = "unix.rs")]
#[cfg_attr(windows, path = "windows.rs")]
mod os;

pub(crate) use os::{group_alive, signal_group};
#[cfg(windows)]
pub use os::{
    Job, adopt, adopt_job, is_alive, kill, pid_is_running, prepare, runs_this_program,
    wait_for_exit,
};
#[cfg(all(test, windows))]
pub(crate) use os::running_names;
