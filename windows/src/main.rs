//! The Start menu entry of mahcode on Windows.
//!
//! It has no console. Without arguments it starts `mahcode serve` in the
//! background when needed and opens mahcode in a window; `--stop` ends the
//! server the way Ctrl+C does. The installer uses it for the user's `PATH` and
//! to find a running mahcode.

#![windows_subsystem = "windows"]
// The parts that do not need Windows are also built and tested elsewhere.
#![cfg_attr(not(windows), allow(dead_code))]

mod cli;
mod health;
mod logfile;
mod origin;
mod pathvar;
#[cfg(windows)]
mod win;

#[cfg(windows)]
fn main() -> std::process::ExitCode {
    win::run(std::env::args_os().skip(1).collect())
}

#[cfg(not(windows))]
fn main() -> std::process::ExitCode {
    eprintln!("mahcode-launcher is only for Windows.");
    std::process::ExitCode::FAILURE
}
