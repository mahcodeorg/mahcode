//! Windows: `mahcode serve` stops cleanly on Ctrl+Break, and everything it
//! started ends with it.
//!
//! Ctrl+C cannot be sent to a single process group, so it is not covered; it
//! takes the same path in the daemon.
#![cfg(windows)]

use std::net::{TcpListener, TcpStream};
use std::os::windows::process::CommandExt;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use windows_sys::Win32::System::Console::{CTRL_BREAK_EVENT, GenerateConsoleCtrlEvent};
use windows_sys::Win32::System::Threading::CREATE_NEW_PROCESS_GROUP;

const PATIENCE: Duration = Duration::from_secs(60);

#[test]
fn ctrl_break_shuts_the_server_down_cleanly() {
    let dir = tempfile::tempdir().unwrap();
    let port = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let log = dir.path().join("serve.log");
    let out = std::fs::File::create(&log).unwrap();
    let mut server = Command::new(env!("CARGO_BIN_EXE_mahcode"))
        .args(["serve", "--port", &port.to_string()])
        .current_dir(dir.path())
        .env_remove("HOME")
        .env("USERPROFILE", dir.path())
        .env("MAHCODE_DATA_DIR", dir.path().join("data"))
        .stdin(Stdio::null())
        .stdout(out.try_clone().unwrap())
        .stderr(out)
        .creation_flags(CREATE_NEW_PROCESS_GROUP)
        .spawn()
        .unwrap();
    let logged = || std::fs::read_to_string(&log).unwrap_or_default();

    let deadline = Instant::now() + PATIENCE;
    while TcpStream::connect(("127.0.0.1", port)).is_err() {
        assert!(server.try_wait().unwrap().is_none(), "{}", logged());
        assert!(Instant::now() < deadline, "not listening: {}", logged());
        std::thread::sleep(Duration::from_millis(100));
    }
    // The signal handlers are installed by the serving future just after bind.
    std::thread::sleep(Duration::from_secs(2));

    // SAFETY: signals only the process group this test just created.
    assert_ne!(
        unsafe { GenerateConsoleCtrlEvent(CTRL_BREAK_EVENT, server.id()) },
        0,
        "{}",
        std::io::Error::last_os_error()
    );
    let deadline = Instant::now() + PATIENCE;
    let status = loop {
        if let Some(status) = server.try_wait().unwrap() {
            break status;
        }
        if Instant::now() >= deadline {
            let _ = server.kill();
            panic!("still running: {}", logged());
        }
        std::thread::sleep(Duration::from_millis(100));
    };
    // Without a handler the exit code is STATUS_CONTROL_C_EXIT.
    assert_eq!(status.code(), Some(0), "{}", logged());
    assert!(
        !dir.path().join("data").join("mahcode-daemon.pid").exists(),
        "the pid file was not removed"
    );
}
