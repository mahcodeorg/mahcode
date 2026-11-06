//! Copying text to the system clipboard.
//!
//! [`copy_to_clipboard`] writes `text` to the OS clipboard using small,
//! well-known helper commands — `pbcopy` on macOS, `wl-copy` then `xclip` on
//! Linux, and `clip` on Windows — so no external crate (or network fetch for
//! one) is required. The copy hook on [`crate::app::App`] is injectable, so
//! tests can verify copy behavior without touching the real clipboard.

use std::io::Write;
use std::process::{Command, Output, Stdio};

#[cfg(test)]
#[path = "clipboard_read_tests.rs"]
mod clipboard_read_tests;

/// Error while copying to the clipboard.
#[derive(Debug, thiserror::Error)]
pub enum ClipboardError {
    /// The clipboard helper command is not installed on this system.
    #[error("clipboard command `{0}` is not available on this system")]
    CommandNotFound(String),
    /// The helper command ran but exited with a non-zero status.
    #[error("clipboard command `{0}` failed with exit status {1:?}")]
    CommandFailed(String, Option<i32>),
    /// Writing to the helper command's stdin or waiting on it failed.
    #[error("failed to communicate with clipboard command `{0}`: {1}")]
    Io(String, #[source] std::io::Error),
}

/// Injectable clipboard copy hook: writes `text` to the clipboard and reports
/// success/failure. [`crate::app::App`] defaults this to the OS clipboard
/// (`pbcopy`/`xclip`/`wl-copy` via [`crate::clipboard`]); tests inject a stub.
pub type ClipboardCopier = Box<dyn Fn(&str) -> Result<(), ClipboardError> + Send + Sync>;

/// Injectable clipboard read hook used by the TUI paste shortcut.
pub type ClipboardReader = Box<dyn Fn() -> Result<String, ClipboardError> + Send + Sync>;

/// Copy `text` to the system clipboard.
///
/// On macOS this uses `pbcopy`; on Linux it tries `wl-copy` (Wayland) and
/// falls back to `xclip -selection clipboard` (X11); on other platforms it
/// tries `clip`. Returns [`ClipboardError::CommandNotFound`] when no helper
/// command exists on `PATH`.
pub fn copy_to_clipboard(text: &str) -> Result<(), ClipboardError> {
    match std::env::consts::OS {
        "macos" => copy_via_command("pbcopy", &[], text),
        "linux" => copy_via_command("wl-copy", &[], text)
            .or_else(|_| copy_via_command("xclip", &["-selection", "clipboard"], text)),
        _ => copy_via_command("clip", &[], text),
    }
}

/// Reads plain text from the system clipboard using the platform helper.
pub fn read_from_clipboard() -> Result<String, ClipboardError> {
    match std::env::consts::OS {
        "macos" => read_via_command("pbpaste", &[]),
        "linux" => read_via_command("wl-paste", &["--no-newline"])
            .or_else(|_| read_via_command("xclip", &["-selection", "clipboard", "-o"])),
        "windows" => read_via_command(
            "powershell.exe",
            &[
                "-NoProfile",
                "-Command",
                "[Console]::OutputEncoding=[System.Text.UTF8Encoding]::new(); [Console]::Out.Write((Get-Clipboard -Raw))",
            ],
        ),
        _ => read_via_command("xclip", &["-selection", "clipboard", "-o"]),
    }
}

fn read_via_command(command: &str, args: &[&str]) -> Result<String, ClipboardError> {
    let output = Command::new(command).args(args).output().map_err(|error| {
        if error.kind() == std::io::ErrorKind::NotFound {
            ClipboardError::CommandNotFound(command.to_string())
        } else {
            ClipboardError::Io(command.to_string(), error)
        }
    })?;
    output_text(command, output)
}

fn output_text(command: &str, output: Output) -> Result<String, ClipboardError> {
    if !output.status.success() {
        return Err(ClipboardError::CommandFailed(
            command.to_string(),
            output.status.code(),
        ));
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

/// Spawns `command` with `args`, pipes `text` into its stdin, and waits for
/// it to exit successfully.
fn copy_via_command(command: &str, args: &[&str], text: &str) -> Result<(), ClipboardError> {
    let mut child = match Command::new(command)
        .args(args)
        .stdin(Stdio::piped())
        .spawn()
    {
        Ok(child) => child,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Err(ClipboardError::CommandNotFound(command.to_string()));
        }
        Err(error) => return Err(ClipboardError::Io(command.to_string(), error)),
    };

    {
        let stdin = child.stdin.as_mut().ok_or_else(|| {
            ClipboardError::Io(command.to_string(), std::io::ErrorKind::BrokenPipe.into())
        })?;
        stdin
            .write_all(text.as_bytes())
            .map_err(|error| ClipboardError::Io(command.to_string(), error))?;
    }

    let status = child
        .wait()
        .map_err(|error| ClipboardError::Io(command.to_string(), error))?;
    if status.success() {
        Ok(())
    } else {
        Err(ClipboardError::CommandFailed(
            command.to_string(),
            status.code(),
        ))
    }
}

/// The text to copy for a transcript item: the body of the first fenced code
/// block when the message contains one, otherwise the full message content.
pub(crate) fn item_copy_text(item: &crate::widgets::transcript::TranscriptItem) -> String {
    let content: &str = match item {
        crate::widgets::transcript::TranscriptItem::User(content) => content.as_str(),
        crate::widgets::transcript::TranscriptItem::QueuedUser { text, .. } => text.as_str(),
        crate::widgets::transcript::TranscriptItem::SteeringUser { text, .. } => text.as_str(),
        crate::widgets::transcript::TranscriptItem::Assistant { content, .. } => content.as_str(),
        crate::widgets::transcript::TranscriptItem::System(hint) => hint.as_str(),
        crate::widgets::transcript::TranscriptItem::Watchdog { message, thinking, .. } => {
            if let Some(msg) = message.as_deref().filter(|m| !m.is_empty()) {
                msg
            } else if let Some(t) = thinking {
                t.thinking.as_str()
            } else {
                ""
            }
        }
    };
    if let Some(block) = first_fenced_code_block(content) {
        return block;
    }
    content.to_string()
}

/// Returns the body of the first fenced code block in `text`, if one is
/// closed before the end of the text. The opening fence may carry a language
/// tag (e.g. ` ```rust `); the body excludes both fences and keeps its
/// internal newlines.
fn first_fenced_code_block(text: &str) -> Option<String> {
    let mut lines = text.lines();
    while let Some(line) = lines.next() {
        let fence = line.trim_start();
        if !fence.starts_with("```") {
            continue;
        }
        let mut body = Vec::new();
        for line in lines.by_ref() {
            if line.trim_start().starts_with("```") {
                return Some(body.join("\n") + "\n");
            }
            body.push(line);
        }
        // Never-closed fence: fall back to the full content below.
        return None;
    }
    None
}

#[cfg(test)]
mod clipboard_tests {
    use super::*;

    #[test]
    fn nonexistent_command_reports_command_not_found() {
        let error = copy_via_command("__mahcode_clipboard_does_not_exist__", &[], "hello")
            .expect_err("a missing command must yield CommandNotFound");
        assert!(
            matches!(error, ClipboardError::CommandNotFound(cmd) if cmd == "__mahcode_clipboard_does_not_exist__")
        );
    }

    #[test]
    fn copy_via_command_pipes_text_into_the_command() {
        // `tee` is available on every POSIX host the TUI targets: copy text
        // through it and verify the text arrived on disk — this exercises
        // `copy_via_command`'s stdin piping without touching a real clipboard.
        let path =
            std::env::temp_dir().join(format!("mahcode-clipboard-test-{}.txt", std::process::id()));
        assert!(
            copy_via_command(
                "tee",
                &[path.to_str().expect("temp path is valid")],
                "clipboard contents"
            )
            .is_ok()
        );
        let contents = std::fs::read_to_string(&path).expect("tee wrote the file");
        assert_eq!(contents, "clipboard contents");
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn item_copy_text_prefers_the_first_code_block() {
        use crate::widgets::transcript::TranscriptItem;

        let with_block =
            TranscriptItem::User("intro\n```rust\nfn main() {}\n```\noutro".to_string());
        assert_eq!(item_copy_text(&with_block), "fn main() {}\n");

        let with_lang_and_fence =
            TranscriptItem::User("see below:\n```\nselect 1;\n```".to_string());
        assert_eq!(item_copy_text(&with_lang_and_fence), "select 1;\n");

        let no_block = TranscriptItem::User("plain message, no fence".to_string());
        assert_eq!(item_copy_text(&no_block), "plain message, no fence");

        let assistant = TranscriptItem::Assistant {
            content: "done\n```sh\ncargo test\n```".to_string(),
            thinking: None,
            tools: Vec::new(),
            duration: None,
        };
        assert_eq!(item_copy_text(&assistant), "cargo test\n");

        let system = TranscriptItem::System("Error: boom".to_string());
        assert_eq!(item_copy_text(&system), "Error: boom");

        let legacy_action = TranscriptItem::System("Action taken: nudge".to_string());
        assert_eq!(item_copy_text(&legacy_action), "Action taken: nudge");

        // A fenced block that is never closed falls back to the full content.
        let unclosed = TranscriptItem::User("```\nnever ends".to_string());
        assert_eq!(item_copy_text(&unclosed), "```\nnever ends");
    }
}
