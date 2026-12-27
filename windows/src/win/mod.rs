//! The Windows side of the launcher.

mod registry;
mod server;
mod system;
mod webview;

use std::ffi::OsString;
use std::path::PathBuf;
use std::process::ExitCode;

use crate::cli::{self, Command};
use crate::logfile::{LIMIT, RotatingLog};

/// mahcode's data folder, resolved like the server resolves it.
pub fn data_dir() -> PathBuf {
    let set = |name: &str| std::env::var_os(name).filter(|v| !v.is_empty());
    set("MAHCODE_DATA_DIR").map(PathBuf::from).unwrap_or_else(|| {
        set("LOCALAPPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir)
            .join("mahcode")
    })
}

pub fn log_dir() -> PathBuf {
    data_dir().join("logs")
}

fn note(text: &str) {
    if let Ok(mut log) = RotatingLog::open(&log_dir().join("launcher.log"), LIMIT) {
        let seconds = std::time::UNIX_EPOCH
            .elapsed()
            .map_or(0, |since| since.as_secs());
        let _ = log.write(format!("{seconds} {text}\n").as_bytes());
    }
}

fn own_folder() -> Result<PathBuf, String> {
    let exe = std::env::current_exe().map_err(|e| format!("Cannot find this program: {e}"))?;
    exe.parent()
        .map(PathBuf::from)
        .ok_or_else(|| "Cannot find this program's folder.".to_string())
}

pub fn run(args: Vec<OsString>) -> ExitCode {
    let invocation = match cli::parse(args) {
        Ok(invocation) => invocation,
        Err(why) => {
            note(&why);
            return ExitCode::from(2);
        }
    };
    let quiet = invocation.quiet;
    let result = match invocation.command {
        Command::Open => server::open().map(|()| ExitCode::SUCCESS),
        Command::Stop(dir) => server::stop(dir.as_deref()).and_then(|stopped| {
            // Its window would only show a dead page.
            let folder = match dir {
                Some(dir) => dir,
                None => own_folder()?,
            };
            webview::close(&folder)?;
            if !quiet {
                system::message(
                    if stopped { "mahcode has stopped." } else { "mahcode is not running." },
                    false,
                );
            }
            Ok(ExitCode::SUCCESS)
        }),
        Command::CloseWindow(dir) => webview::close(&dir).map(|()| ExitCode::SUCCESS),
        Command::Supervise => server::supervise(),
        Command::Running(dir) => Ok(if system::processes_of(&dir.join("mahcode.exe")).is_empty() {
            ExitCode::SUCCESS
        } else {
            ExitCode::from(cli::RUNNING)
        }),
        Command::PathAdd(dir) => registry::edit_path(&dir, true).map(|()| ExitCode::SUCCESS),
        Command::PathRemove(dir) => registry::edit_path(&dir, false).map(|()| ExitCode::SUCCESS),
    };
    result.unwrap_or_else(|why| {
        note(&why);
        if !quiet {
            system::message(&why, true);
        }
        ExitCode::FAILURE
    })
}
