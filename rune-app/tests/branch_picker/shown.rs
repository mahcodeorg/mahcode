//! Where the picker shows and what it says.

use mahcode_app::model::actions::GitDone;
use mahcode_app::model::git::GitStatus;
use mahcode_app::ui::Reply;

use super::support::*;

fn shown(size: (f32, f32), status: GitStatus) -> Screen {
    let mut screen = Screen::new(size);
    screen.update(|s| {
        s.chats.get_mut("s1").unwrap().git = Some(status);
    });
    screen
}

const WIDE: (f32, f32) = (1200.0, 800.0);

#[test]
fn a_folder_without_git_and_an_old_daemon_show_nothing() {
    let screen = shown(WIDE, GitStatus::default());
    assert!(!screen.shows("branch"));
    let mut screen = Screen::new(WIDE);
    screen.update(|s| {
        s.apply(Reply::Branch {
            session_id: "s1".into(),
            seq: 1,
            status: Err("404".into()),
        })
    });
    assert!(!screen.shows("branch"));
}

#[test]
fn a_personal_bot_has_no_picker() {
    let mut screen = shown(WIDE, status("main"));
    assert!(screen.shows("branch"));
    screen.update(|s| s.bots[0].kind = "personal".into());
    assert!(!screen.shows("branch"));
}

#[test]
fn a_detached_head_says_so() {
    let screen = shown(
        WIDE,
        GitStatus {
            current_branch: None,
            ..status("main")
        },
    );
    assert!(screen.words().contains("Branch detached"));
}

#[test]
fn the_list_has_the_webs_words() {
    let mut screen = shown(
        WIDE,
        GitStatus {
            is_dirty: true,
            ..status("main")
        },
    );
    screen.click("branch");
    let words = screen.words();
    for expected in [
        "Checkout branch",
        "uncommitted",
        "feature/shed",
        "Work in a New Worktree",
        "Keeps your checkout untouched",
    ] {
        assert!(words.contains(expected), "{expected} in {words}");
    }
    screen.update(|s| {
        let chat = s.chats.get_mut("s1").unwrap();
        let git = chat.git.as_mut().unwrap();
        git.has_messages = true;
        git.is_worktree = true;
    });
    let words = screen.words();
    assert!(words.contains("Isolated worktree"));
    assert!(words.contains("Opens a new session in an isolated worktree"));
}

#[test]
fn an_error_shows_above_the_branches() {
    let mut screen = shown(WIDE, status("main"));
    screen.click("branch");
    screen.click("branch-option-1");
    let seq = match screen.commands.try_recv().unwrap() {
        mahcode_app::model::actions::Command::Checkout { seq, .. } => seq,
        other => panic!("not a checkout: {other:?}"),
    };
    screen.update(|s| {
        done(
            s,
            seq,
            Err((false, "Git is not installed on this machine.".into())),
        )
    });
    assert!(screen.shows("branch-error"));
    screen.update(|s| done(s, seq, Ok(GitDone::Switched(status("feature/shed")))));
    assert!(!screen.shows("branch-list"));
}

#[test]
fn a_narrow_pane_reaches_the_list_through_more_options() {
    let mut screen = shown((390.0, 844.0), status("main"));
    assert!(!screen.shows("branch"));
    screen.click("composer-more");
    screen.click("composer-more-branch");
    assert!(screen.shows("branch-list"));
}
