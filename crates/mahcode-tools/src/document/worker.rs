//! Running the parser in a child process of our own binary.
//!
//! The child gets the document on its standard input and opens no file. It is
//! started by a thread that exists from the beginning of the program: a
//! locked bot's tools run on threads that are not allowed to start programs.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::OnceLock;
use std::sync::mpsc::{Sender, channel};
use std::time::{Duration, Instant};

use mahcode_core::ScrubSensitiveEnv;

use super::{Kind, MAX_INPUT_BYTES, MAX_TEXT_BYTES};

/// First argument that makes the binary a parser.
pub const ARG: &str = "__extract-text";
const TIMEOUT: Duration = Duration::from_secs(40);
/// Address space the parser may use.
#[cfg(target_os = "linux")]
const MAX_MEMORY: u64 = 1536 * 1024 * 1024;

struct Job {
    bytes: Vec<u8>,
    kind: Kind,
    reply: Sender<Result<String, String>>,
}

static SPAWNER: OnceLock<Sender<Job>> = OnceLock::new();

/// Parse in `program` from now on. It must call [`serve`] for [`ARG`]. Call
/// this before any thread is restricted.
pub fn set_program(program: PathBuf) {
    SPAWNER.get_or_init(|| {
        let (jobs, received) = channel::<Job>();
        std::thread::spawn(move || {
            for job in received {
                let program = program.clone();
                std::thread::spawn(move || {
                    let _ = job.reply.send(execute(&program, job.bytes, job.kind));
                });
            }
        });
        jobs
    });
}

pub(super) fn enabled() -> bool {
    SPAWNER.get().is_some()
}

pub(super) fn run(bytes: Vec<u8>, kind: Kind) -> Result<String, String> {
    let unavailable = || "the reader could not be started".to_string();
    let (reply, answer) = channel();
    let spawner = SPAWNER.get().ok_or_else(unavailable)?;
    spawner.send(Job { bytes, kind, reply }).map_err(|_| unavailable())?;
    answer.recv().map_err(|_| unavailable())?
}

/// The child's whole life: `__extract-text <extension>`. Returns the exit code.
pub fn serve(extension: &Path) -> i32 {
    #[cfg(unix)]
    limit();
    let mut bytes = Vec::new();
    let result = extension
        .to_str()
        .and_then(Kind::from_extension)
        .ok_or_else(|| "this kind of file is not supported".to_string())
        .and_then(|kind| {
            std::io::stdin()
                .take(MAX_INPUT_BYTES)
                .read_to_end(&mut bytes)
                .map_err(|_| "the file could not be read".to_string())?;
            super::parse(bytes, kind)
        });
    match result {
        Ok(text) => match std::io::stdout().write_all(text.as_bytes()) {
            Ok(()) => 0,
            Err(_) => 1,
        },
        Err(why) => {
            let _ = std::io::stderr().write_all(why.as_bytes());
            2
        }
    }
}

#[cfg(unix)]
fn limit() {
    let set = |resource, value: u64| {
        let limit = libc::rlimit { rlim_cur: value as libc::rlim_t, rlim_max: value as libc::rlim_t };
        // SAFETY: `limit` is a valid struct for the duration of the call.
        unsafe { libc::setrlimit(resource, &limit) };
    };
    set(libc::RLIMIT_CPU, TIMEOUT.as_secs());
    set(libc::RLIMIT_CORE, 0);
    #[cfg(target_os = "linux")]
    set(libc::RLIMIT_AS, MAX_MEMORY);
}

fn execute(program: &Path, bytes: Vec<u8>, kind: Kind) -> Result<String, String> {
    let mut child = Command::new(program)
        .arg(ARG)
        .arg(kind.extension())
        .scrub_sensitive_env()
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|_| "the reader could not be started".to_string())?;
    let stdin = child.stdin.take();
    // A child that stops reading must not hold this thread.
    std::thread::spawn(move || stdin.map(|mut pipe| pipe.write_all(&bytes)));
    let read = |pipe: Option<Box<dyn Read + Send>>| {
        std::thread::spawn(move || {
            let mut bytes = Vec::new();
            if let Some(pipe) = pipe {
                let _ = pipe.take(MAX_TEXT_BYTES as u64 * 2).read_to_end(&mut bytes);
            }
            String::from_utf8_lossy(&bytes).into_owned()
        })
    };
    let out = read(child.stdout.take().map(|p| Box::new(p) as Box<dyn Read + Send>));
    let err = read(child.stderr.take().map(|p| Box::new(p) as Box<dyn Read + Send>));
    let deadline = Instant::now() + TIMEOUT;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(10)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err("reading it took too long".into());
            }
        }
    };
    let (out, err) = (out.join().unwrap_or_default(), err.join().unwrap_or_default());
    match status.code() {
        Some(0) => Ok(out),
        Some(2) => Err(err),
        _ => Err("it is damaged or too complex to read".into()),
    }
}
