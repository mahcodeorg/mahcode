//! Not adapted to Windows yet: behaves as on Unix.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use portable_pty::{Child, ChildKiller, CommandBuilder};

use super::TerminalEntry;

/// The user's login shell.
pub(super) fn shell_command() -> CommandBuilder {
    let shell = resolve_shell();
    let mut cmd = CommandBuilder::new(&shell);
    if is_login_flag_shell(&shell) {
        cmd.arg("-l");
    }
    cmd
}

pub(super) fn working_dir(cwd: &str) -> PathBuf {
    PathBuf::from(cwd)
}

pub(super) fn killer(
    child: &mut (dyn Child + Send + Sync),
) -> io::Result<Box<dyn ChildKiller + Send + Sync>> {
    Ok(child.clone_killer())
}

/// The reader sees the end of the output when the shell goes.
pub(super) fn close_pty_on_exit(_entry: &Arc<TerminalEntry>, _child: &(dyn Child + Send + Sync)) {}

pub(super) fn resolve_spawn_cwd(cwd: &str) -> String {
    if Path::new(cwd).is_dir() {
        return cwd.to_string();
    }
    if Path::new("/tmp").is_dir() {
        return "/tmp".to_string();
    }
    "/".to_string()
}

fn is_login_flag_shell(shell: &str) -> bool {
    matches!(
        Path::new(shell).file_name().and_then(|s| s.to_str()),
        Some("zsh" | "bash" | "fish" | "sh")
    )
}

fn resolve_shell() -> String {
    if let Ok(shell) = std::env::var("SHELL") {
        let trimmed = shell.trim();
        if !trimmed.is_empty() && Path::new(trimmed).exists() {
            return trimmed.to_string();
        }
    }
    if Path::new("/bin/zsh").exists() {
        "/bin/zsh".to_string()
    } else {
        "/bin/sh".to_string()
    }
}
