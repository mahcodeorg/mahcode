//! Command line of the launcher.

use std::ffi::OsString;
use std::path::PathBuf;

#[derive(Debug, PartialEq, Eq)]
pub enum Command {
    /// Start the server when needed and open the window.
    Open,
    /// Stop the server; with a folder, only one that runs from that folder.
    Stop(Option<PathBuf>),
    /// Close the window of the launcher in this folder and wait for it to end.
    CloseWindow(PathBuf),
    /// Run the server and write its output to the log.
    Supervise,
    /// Exit with [`RUNNING`] when a `mahcode.exe` of this folder runs.
    Running(PathBuf),
    PathAdd(PathBuf),
    PathRemove(PathBuf),
}

/// Exit code of `--running` when it does.
pub const RUNNING: u8 = 10;

#[derive(Debug, PartialEq, Eq)]
pub struct Invocation {
    pub command: Command,
    /// No message boxes: the result is the exit code and the log.
    pub quiet: bool,
}

pub fn parse(args: Vec<OsString>) -> Result<Invocation, String> {
    let mut quiet = false;
    let mut command = Command::Open;
    let mut dir = None;
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        let name = arg.to_string_lossy().into_owned();
        let mut folder = || {
            args.next()
                .map(PathBuf::from)
                .ok_or_else(|| format!("{name} needs a folder"))
        };
        match name.as_str() {
            "--quiet" => quiet = true,
            "--stop" => command = Command::Stop(None),
            "--supervise" => command = Command::Supervise,
            "--close-window" => command = Command::CloseWindow(folder()?),
            "--running" => command = Command::Running(folder()?),
            "--path-add" => command = Command::PathAdd(folder()?),
            "--path-remove" => command = Command::PathRemove(folder()?),
            "--dir" => dir = Some(folder()?),
            _ => return Err(format!("unknown argument {name}")),
        }
    }
    if let Command::Stop(of) = &mut command {
        *of = dir;
    }
    Ok(Invocation { command, quiet })
}

#[cfg(test)]
#[path = "cli_tests.rs"]
mod tests;
