//! Windows shell tests. They start real processes.

use super::*;

use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle, RawHandle};
use std::time::Duration;

use serde_json::json;
use windows_sys::Win32::Foundation::WAIT_TIMEOUT;
use windows_sys::Win32::System::Threading::{
    OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject,
};

use mahcode_core::tool::AsyncTool;
use mahcode_core::{MessageId, SessionId};

use crate::ShellTool;

fn context(dir: &Path) -> ToolContext {
    ToolContext::new(SessionId::new(), MessageId::new(), dir.to_path_buf())
}

fn search_without_git() -> Search {
    Search {
        git: None,
        git_roots: Vec::new(),
        ..Search::from_environment()
    }
}

async fn wait_for_pid(dir: &Path) -> u32 {
    for _ in 0..1000 {
        if let Ok(text) = std::fs::read_to_string(dir.join("pid"))
            && let Ok(pid) = text.trim_start_matches('\u{feff}').trim().parse()
        {
            return pid;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("the pid file was never written");
}

fn running(pid: u32) -> bool {
    // SAFETY: opening by id; a null result means there is no such process.
    let raw = unsafe { OpenProcess(PROCESS_SYNCHRONIZE, 0, pid) };
    if raw.is_null() {
        return false;
    }
    // SAFETY: `raw` is a handle this call just opened.
    let handle = unsafe { OwnedHandle::from_raw_handle(raw as RawHandle) };
    // SAFETY: the handle is open and was opened for synchronisation.
    let state = unsafe { WaitForSingleObject(handle.as_raw_handle(), 0) };
    state == WAIT_TIMEOUT
}

async fn assert_gone(pid: u32) {
    for _ in 0..500 {
        if !running(pid) {
            return;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("process {pid} survived");
}

/// Starts a native grandchild on a console of its own, the hardest kind to
/// reach, then waits.
fn grandchild_command() -> &'static str {
    match shell() {
        Some(Shell::GitBash(_)) => {
            "sleep 60 & cat /proc/$!/winpid > pid.tmp && mv pid.tmp pid; wait"
        }
        _ => {
            "$p = Start-Process ping.exe -ArgumentList '-n','60','127.0.0.1' -WindowStyle Hidden -PassThru; Set-Content pid $p.Id; Start-Sleep 60"
        }
    }
}

async fn run(dir: &Path, command: &str) -> mahcode_core::ToolResult {
    ShellTool
        .execute(&context(dir), "call", json!({ "command": command }))
        .await
        .expect("the command runs")
}

#[tokio::test]
async fn cancel_ends_the_grandchild() {
    let dir = tempfile::tempdir().unwrap();
    let ctx = context(dir.path());
    let call = ShellTool.execute(&ctx, "call", json!({ "command": grandchild_command() }));
    let cancel = async {
        let pid = wait_for_pid(dir.path()).await;
        assert!(running(pid));
        ctx.cancel();
        pid
    };
    let (result, pid) = tokio::join!(call, cancel);
    assert_eq!(result.unwrap_err(), ToolError::Cancelled);
    assert_gone(pid).await;
}

#[tokio::test]
async fn timeout_ends_the_grandchild() {
    let dir = tempfile::tempdir().unwrap();
    let result = ShellTool
        .execute(
            &context(dir.path()),
            "call",
            json!({ "command": grandchild_command(), "timeout_ms": 15000 }),
        )
        .await
        .unwrap();
    assert!(result.is_error);
    assert_eq!(result.output, "Command timed out after 15000ms");
    assert_gone(wait_for_pid(dir.path()).await).await;
}

#[tokio::test]
async fn dropping_the_call_ends_the_grandchild() {
    let dir = tempfile::tempdir().unwrap();
    let ctx = context(dir.path());
    let pid = {
        let call = ShellTool.execute(&ctx, "call", json!({ "command": grandchild_command() }));
        tokio::select! {
            result = call => panic!("returned early: {result:?}"),
            pid = wait_for_pid(dir.path()) => pid,
        }
    };
    assert_gone(pid).await;
}

#[tokio::test]
async fn non_ascii_output_arrives_as_utf8() {
    let dir = tempfile::tempdir().unwrap();
    let command = match shell() {
        Some(Shell::GitBash(_)) => "printf '%s\\n' 'héllo — Привет 世界'",
        _ => "Write-Output 'héllo — Привет 世界'",
    };
    let result = run(dir.path(), command).await;
    assert!(!result.is_error, "{}", result.output);
    assert_eq!(result.output.trim_end(), "héllo — Привет 世界");
}

#[tokio::test]
async fn quotes_and_metacharacters_reach_the_shell_unchanged() {
    let dir = tempfile::tempdir().unwrap();
    let text = r#"a "b" %PATH% & | ^ ! \ \" *"#;
    let command = match shell() {
        Some(Shell::GitBash(_)) => format!("printf '%s\\n' '{text}'"),
        _ => format!("Write-Output '{text}'"),
    };
    let result = run(dir.path(), &command).await;
    assert_eq!(result.output.trim_end(), text);
}

#[tokio::test]
async fn exit_codes_are_reported() {
    let dir = tempfile::tempdir().unwrap();
    let ok = run(dir.path(), "exit 0").await;
    assert!(!ok.is_error, "{}", ok.output);
    let failed = run(dir.path(), "exit 42").await;
    assert!(failed.is_error);
    assert!(failed.output.contains("code 42"), "{}", failed.output);
    let last = run(dir.path(), "cmd.exe //c exit 7").await;
    if matches!(shell(), Some(Shell::GitBash(_))) {
        assert!(last.output.contains("code 7"), "{}", last.output);
    }
}

#[tokio::test]
async fn the_command_variable_is_not_visible_to_the_command() {
    let dir = tempfile::tempdir().unwrap();
    let command = match shell() {
        Some(Shell::GitBash(_)) => "printf '[%s]' \"$MAHCODE_SHELL_COMMAND\"",
        _ => "Write-Output \"[$env:MAHCODE_SHELL_COMMAND]\"",
    };
    assert_eq!(run(dir.path(), command).await.output.trim_end(), "[]");
}

#[tokio::test]
async fn a_canonical_working_directory_works() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("marker.txt"), "found").unwrap();
    let canonical = dir.path().canonicalize().unwrap();
    let result = run(&canonical, "cat marker.txt").await;
    assert_eq!(result.output.trim_end(), "found");
}

#[tokio::test]
async fn a_command_prefix_is_refused_rather_than_run_unsandboxed() {
    let dir = tempfile::tempdir().unwrap();
    let mut ctx = context(dir.path());
    ctx.command_prefix = Some(vec!["sandbox".to_string()].into());
    let error = ShellTool
        .execute(&ctx, "call", json!({ "command": "echo ran > ran" }))
        .await
        .unwrap_err();
    assert!(matches!(error, ToolError::ExecutionFailed(why) if why.contains("Windows")));
    assert!(!dir.path().join("ran").exists());
}

/// Both PowerShells, whatever the installed default is.
#[tokio::test]
async fn powershell_script_keeps_sh_exit_and_encoding_rules() {
    let search = search_without_git();
    let programs: Vec<&PathBuf> = search
        .pwsh
        .iter()
        .chain(&search.powershell)
        .filter(|p| p.is_file())
        .collect();
    assert!(!programs.is_empty());
    for program in programs {
        for (command, code, output) in [
            ("Write-Output 'é Привет'", 0, "é Привет"),
            ("exit 42", 42, ""),
            ("cmd.exe /c exit 7", 7, ""),
            ("cmd.exe /c exit 7; Write-Output done", 0, "done"),
            ("Get-Item does-not-exist 2>$null", 1, ""),
            ("throw 'boom' 2>$null", 1, ""),
            ("Write-Output \"a`tb\" # comment", 0, "a\tb"),
        ] {
            let done = std::process::Command::new(program)
                .args([
                    "-NoLogo",
                    "-NoProfile",
                    "-NonInteractive",
                    "-Command",
                    POWERSHELL_SCRIPT,
                ])
                .env(COMMAND_VAR, format!("{command}{POWERSHELL_EXIT}"))
                .output()
                .unwrap();
            assert_eq!(
                done.status.code(),
                Some(code),
                "{program:?} {command} {done:?}"
            );
            if !output.is_empty() {
                assert_eq!(String::from_utf8_lossy(&done.stdout).trim_end(), output);
            }
        }
    }
}

#[test]
fn without_git_bash_powershell_is_chosen() {
    let shell = search_without_git()
        .shell()
        .expect("Windows has PowerShell");
    assert!(
        matches!(shell, Shell::Pwsh(_) | Shell::PowerShell5(_)),
        "{shell:?}"
    );
    let without_pwsh = Search {
        pwsh: Vec::new(),
        ..search_without_git()
    };
    assert!(matches!(without_pwsh.shell(), Some(Shell::PowerShell5(_))));
    assert_eq!(Search::default().shell(), None);
}

#[test]
fn git_bash_is_found_from_git_and_bash_on_path_is_ignored() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("Git");
    std::fs::create_dir_all(root.join("bin")).unwrap();
    std::fs::write(root.join("bin").join("bash.exe"), "").unwrap();
    for git in [r"cmd\git.exe", r"bin\git.exe", r"mingw64\bin\git.exe"] {
        let search = Search {
            git: Some(root.join(git)),
            ..Search::default()
        };
        assert_eq!(
            search.shell(),
            Some(Shell::GitBash(root.join("bin").join("bash.exe")))
        );
    }
    let real = Search::from_environment()
        .git_bash()
        .expect("the runner has Git");
    assert!(
        !real
            .to_string_lossy()
            .to_ascii_lowercase()
            .contains("system32")
    );
}

#[test]
fn the_model_is_told_which_shell_it_has() {
    for (shell, needle) in [
        (Shell::GitBash("b".into()), "Git Bash (`bash -c`)"),
        (Shell::Pwsh("p".into()), "PowerShell 7 (`pwsh`)"),
        (Shell::PowerShell5("w".into()), "5.1 (`powershell.exe`)"),
    ] {
        let text = describe(Some(&shell), super::super::DESCRIPTION);
        assert!(text.contains(needle), "{text}");
        assert!(
            !text.contains("`sh -c`") && !text.contains("process group"),
            "{text}"
        );
    }
}

/// Nothing may linger after a command: not the console host, and not a
/// process that is still going away.
#[tokio::test]
async fn a_finished_command_leaves_nothing_running() {
    let dir = tempfile::tempdir().unwrap();
    for _ in 0..20 {
        let mut command = command(&context(dir.path()), "echo ok").unwrap();
        command.stdout(std::process::Stdio::null());
        let mut child = started(command.spawn().unwrap()).unwrap();
        let pid = child.id().unwrap();
        child.wait().await.unwrap();
        assert_eq!(process_tree::running_names(pid), Vec::<String>::new());
    }
}
