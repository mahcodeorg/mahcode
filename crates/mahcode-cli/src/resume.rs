//! The command that reopens a session in the TUI, shared by the exit hint
//! and the herdr resume registration.

use std::path::Path;

use mahcode_core::SessionId;

/// Fallback program name when the invoked binary name is unavailable.
const DEFAULT_PROGRAM: &str = "mahcode";

/// Argv that reopens `session` in the TUI, against `address` when the TUI is
/// attached to a remote daemon. The bearer token is never included.
pub fn resume_command(program: &str, address: Option<&str>, session: SessionId) -> Vec<String> {
    let mut argv = vec![program.to_owned(), "tui".to_owned()];
    if let Some(address) = address {
        argv.extend(["--address".to_owned(), address.to_owned()]);
    }
    argv.extend(["--session".to_owned(), session.to_string()]);
    argv
}

/// One-line hint telling the user how to return to `session`.
pub(crate) fn resume_hint(program: &str, address: Option<&str>, session: SessionId) -> String {
    format!(
        "Resume this session with: {}",
        resume_command(program, address, session).join(" ")
    )
}

/// Print the resume hint after the TUI has restored the terminal. Uses the
/// name the binary was invoked as, so a shortcut such as `mac` is echoed back.
pub fn print_resume_hint(address: Option<&str>, session: Option<SessionId>) {
    let Some(session) = session else { return };
    let program = std::env::args_os()
        .next()
        .and_then(|arg0| Path::new(&arg0).file_name()?.to_str().map(str::to_owned))
        .unwrap_or_else(|| DEFAULT_PROGRAM.to_owned());
    println!("{}", resume_hint(&program, address, session));
}

#[cfg(test)]
#[path = "resume_tests.rs"]
mod tests;
