//! The environment a program gets, its limits, and that nothing is left behind.

use mahcode_agent::CancellationToken;
use tempfile::TempDir;

use super::run::{self, MAX_STDOUT, Ran, Stopped};
use super::test_support::{ECHO, PATIENT, QUICK, gone, pids, script, sleeper};

async fn ran(body: &str, args: &[&str], profile: Option<&str>) -> Ran {
    let dir = TempDir::new().unwrap();
    let program = script(dir.path(), "fake", body);
    run::run(&program, args, profile, PATIENT, &CancellationToken::new()).await.unwrap()
}

fn text(ran: &Ran) -> String {
    String::from_utf8_lossy(&ran.stdout).into_owned()
}

#[tokio::test]
async fn the_environment_is_cleared_stdin_closed_and_the_folder_is_home() {
    let out = text(&ran("/usr/bin/env; echo \"cwd=$(pwd -P)\"; cat; echo end", &[], Some("p1")).await);
    let mut names: Vec<&str> = out
        .lines()
        .filter_map(|line| line.split_once('='))
        .map(|(name, _)| name)
        // Set by the shell running the script.
        .filter(|name| !["PWD", "SHLVL", "_", "OLDPWD", "cwd"].contains(name))
        .collect();
    names.sort_unstable();
    assert_eq!(names, ["HOME", "MAHCODE_SKILL_PROFILE", "PATH"], "{out}");
    assert!(out.contains("MAHCODE_SKILL_PROFILE=p1"));
    let home = std::fs::canonicalize(std::env::var("HOME").unwrap()).unwrap();
    assert!(out.contains(&format!("cwd={}\n", home.display())), "{out}");
    assert!(out.ends_with("end\n"));
}

#[tokio::test]
async fn an_argument_is_one_argument_whatever_is_in_it() {
    let dir = TempDir::new().unwrap();
    let mark = dir.path().join("mark");
    let nasty = format!("--child=x; touch {m} $(touch {m}) `touch {m}`\n--other=1 \"'", m = mark.display());
    let out = text(&ran(ECHO, &["week", &nasty], None).await);
    assert_eq!(out, format!("profile=\narg=[week]\narg=[{nasty}]\n"));
    assert!(!mark.exists());
}

#[tokio::test]
async fn exit_codes_and_signals_are_told_apart() {
    for code in [0, 1, 2, 3, 7] {
        let ran = ran(&format!("echo why >&2; exit {code}"), &[], None).await;
        assert_eq!((ran.code, ran.stopped), (Some(code), None));
        assert_eq!(run::error_line(&ran.stderr), "why");
    }
    assert_eq!(ran("kill -9 $$", &[], None).await.code, None);
}

#[test]
fn an_error_line_is_one_bounded_line() {
    let long = format!("\n  one\u{1b}[31m {}\nsecond", "x".repeat(1000));
    let line = run::error_line(long.as_bytes());
    assert_eq!(line.chars().count(), 300);
    assert!(line.starts_with("one [31m x") && !line.contains("second"));
}

#[tokio::test]
async fn output_is_bounded_while_it_is_read() {
    let full = ran(&format!("head -c {MAX_STDOUT} /dev/zero"), &[], None).await;
    assert_eq!((full.code, full.stopped, full.stdout.len()), (Some(0), None, MAX_STDOUT));
    for body in [format!("head -c {} /dev/zero", MAX_STDOUT + 1), "cat /dev/zero".into()] {
        let over = ran(&body, &[], None).await;
        assert_eq!(over.stopped, Some(Stopped::TooMuchOutput), "{body}");
        assert!(over.stdout.len() <= MAX_STDOUT);
    }
    // A flood on stderr neither blocks nor grows.
    let noisy = ran("head -c 500000 /dev/zero >&2; echo ok", &[], None).await;
    assert_eq!((noisy.code, text(&noisy).as_str()), (Some(0), "ok\n"));
    assert!(noisy.stderr.len() <= 4096);
}

#[tokio::test]
async fn a_timeout_ends_the_whole_group_even_when_sigterm_is_ignored() {
    for trap in [false, true] {
        let dir = TempDir::new().unwrap();
        let file = dir.path().join("pids");
        let program = script(dir.path(), "slow", &sleeper(&file, trap));
        let ran = run::run(&program, &[""; 0], None, QUICK, &CancellationToken::new()).await.unwrap();
        assert_eq!(ran.stopped, Some(Stopped::Timeout), "trap {trap}");
        assert!(gone(&pids(&file, 2).await).await, "trap {trap}");
    }
}

#[tokio::test]
async fn cancelling_or_dropping_the_call_leaves_no_process() {
    for drop_it in [false, true] {
        let dir = TempDir::new().unwrap();
        let file = dir.path().join("pids");
        let program = script(dir.path(), "slow", &sleeper(&file, false));
        let cancel = CancellationToken::new();
        let token = cancel.clone();
        let task = tokio::spawn(async move {
            run::run(&program, &[""; 0], None, PATIENT, &token).await.unwrap()
        });
        let started = pids(&file, 2).await;
        if drop_it {
            task.abort();
        } else {
            cancel.cancel();
            assert_eq!(task.await.unwrap().stopped, Some(Stopped::Cancelled));
        }
        assert!(gone(&started).await, "drop {drop_it}");
    }
}

#[tokio::test]
async fn what_a_program_leaves_running_is_ended_with_it() {
    let dir = TempDir::new().unwrap();
    let file = dir.path().join("pids");
    let body = format!("sleep 30 &\necho $! > '{}'\necho done", file.display());
    let program = script(dir.path(), "leaver", &body);
    let ran = run::run(&program, &[""; 0], None, PATIENT, &CancellationToken::new()).await.unwrap();
    assert_eq!((ran.code, ran.stopped, text(&ran).as_str()), (Some(0), None, "done\n"));
    assert!(gone(&pids(&file, 1).await).await);
}
