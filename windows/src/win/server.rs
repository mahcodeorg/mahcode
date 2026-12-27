//! Starting, opening and stopping the server.

use std::io::Read;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitCode, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use super::{data_dir, log_dir, note, system};
use crate::health::{self, PORT, Probe, URL};
use crate::logfile::{LIMIT, RotatingLog};

const START_TIMEOUT: Duration = Duration::from_secs(60);
const STOP_TIMEOUT: Duration = Duration::from_secs(30);

fn own_exe() -> Result<PathBuf, String> {
    std::env::current_exe().map_err(|e| format!("Cannot find this program: {e}"))
}

fn server_log() -> PathBuf {
    log_dir().join("server.log")
}

fn with_log(why: impl std::fmt::Display) -> String {
    format!("{why}\n\nLog: {}", server_log().display())
}

fn foreign() -> String {
    with_log(format!(
        "mahcode could not start: port {PORT} is already used by another program. \
         Close that program and try again."
    ))
}

pub fn open() -> Result<(), String> {
    {
        // A second click waits here until the first has started the server.
        let _lock = system::Lock::take("Local\\mahcode-launcher", START_TIMEOUT * 2)?;
        match health::probe(PORT) {
            Probe::Healthy => {}
            Probe::Foreign => return Err(foreign()),
            Probe::Silent => wait_until_healthy(None)?,
            Probe::Free => {
                note("starting the server");
                let supervisor = Command::new(own_exe()?)
                    .arg("--supervise")
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .spawn()
                    .map_err(|e| format!("mahcode could not start: {e}"))?;
                wait_until_healthy(Some(supervisor))?;
            }
        }
    }
    if let Err(err) = super::webview::open(URL) {
        note(&format!("WebView2 window unavailable ({err}); falling back to browser"));
        return system::open_window(URL);
    }
    Ok(())
}

fn wait_until_healthy(mut supervisor: Option<Child>) -> Result<(), String> {
    let started = Instant::now();
    while started.elapsed() < START_TIMEOUT {
        match health::probe(PORT) {
            Probe::Healthy => return Ok(()),
            Probe::Foreign => return Err(foreign()),
            Probe::Silent | Probe::Free => {}
        }
        if let Some(child) = &mut supervisor
            && let Ok(Some(status)) = child.try_wait()
        {
            return Err(with_log(format!(
                "mahcode could not start: the server ended at once ({status}).{}",
                last_lines()
            )));
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    Err(with_log(format!(
        "mahcode did not answer on port {PORT} within {} seconds.",
        START_TIMEOUT.as_secs()
    )))
}

fn last_lines() -> String {
    let Ok(log) = std::fs::read(server_log()) else {
        return String::new();
    };
    let text = String::from_utf8_lossy(&log[log.len().saturating_sub(600)..]).into_owned();
    let lines: Vec<&str> = text.lines().rev().take(3).collect();
    let tail: Vec<&str> = lines.into_iter().rev().collect();
    format!("\n\n{}", tail.join("\n"))
}

/// Run the server and copy its output into the log until it ends.
pub fn supervise() -> Result<ExitCode, String> {
    let program = own_exe()?.with_file_name("mahcode.exe");
    let log = RotatingLog::open(&server_log(), LIMIT)
        .map_err(|e| format!("Cannot write {}: {e}", server_log().display()))?;
    let log = Arc::new(Mutex::new(log));
    // The server inherits this, and must not ignore the Ctrl+C that stops it.
    system::accept_ctrl_c();
    let mut command = Command::new(&program);
    command
        .args(["serve", "--host", "127.0.0.1", "--port", &PORT.to_string()])
        .env("NO_COLOR", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        // A console of its own that is never shown.
        .creation_flags(system::CREATE_NO_WINDOW);
    // Not the program folder: it would be locked, and taken for a project.
    if let Some(home) = std::env::var_os("USERPROFILE") {
        command.current_dir(home);
    }
    let mut child = command.spawn().map_err(|e| {
        let why = format!("Cannot run {}: {e}", program.display());
        if let Ok(mut log) = log.lock() {
            let _ = log.write(format!("{why}\n").as_bytes());
        }
        why
    })?;
    let outputs: [Option<Box<dyn Read + Send>>; 2] = [
        child.stdout.take().map(|out| Box::new(out) as _),
        child.stderr.take().map(|err| Box::new(err) as _),
    ];
    for mut output in outputs.into_iter().flatten() {
        let log = Arc::clone(&log);
        std::thread::spawn(move || {
            let mut chunk = [0u8; 4096];
            while let Ok(read @ 1..) = output.read(&mut chunk) {
                if let Ok(mut log) = log.lock() {
                    let _ = log.write(&chunk[..read]);
                }
            }
        });
    }
    let status = child.wait().map_err(|e| e.to_string())?;
    // A program the server started may still hold the pipes, so the copying
    // threads are not waited for.
    std::thread::sleep(Duration::from_millis(500));
    note(&format!("the server ended: {status}"));
    Ok(if status.success() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}

/// Stop the server as Ctrl+C would. `false` when none was running. With `of`,
/// only a server that runs from that folder.
pub fn stop(of: Option<&Path>) -> Result<bool, String> {
    let recorded = std::fs::read_to_string(data_dir().join("mahcode-daemon.pid"))
        .ok()
        .and_then(|text| text.trim().parse::<u32>().ok());
    let running = recorded.filter(|pid| {
        system::image_of(*pid).is_some_and(|image| match of {
            Some(dir) => system::same_file(&image, &dir.join("mahcode.exe")),
            None => image
                .file_name()
                .is_some_and(|name| name.eq_ignore_ascii_case("mahcode.exe")),
        })
    });
    let Some(pid) = running else {
        if of.is_none() && health::probe(PORT) == Probe::Healthy {
            return Err("A mahcode server is running, but it was not started from here. \
                        Stop it where you started it."
                .into());
        }
        return Ok(false);
    };
    note(&format!("stopping the server, process {pid}"));
    system::interrupt_and_wait(pid, STOP_TIMEOUT)?;
    // The process that wrote its log ends right after it.
    let supervisor = own_exe()?.with_file_name("mahcode-launcher.exe");
    let windows = super::webview::window_processes();
    let started = Instant::now();
    while system::processes_of(&supervisor).iter().any(|pid| !windows.contains(pid))
        && started.elapsed() < Duration::from_secs(5)
    {
        std::thread::sleep(Duration::from_millis(100));
    }
    Ok(true)
}
