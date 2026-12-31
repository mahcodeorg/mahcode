//! The daemon's answers about git.

use mahcode_app::model::git::{parse_status, refusal};

#[test]
fn a_status_reads_as_the_daemon_sends_it() {
    let got = parse_status(
        r#"{"is_git_repo":true,"current_branch":null,"branches":["main"],"is_dirty":true,
            "is_worktree":false,"working_dir":"/srv/a","has_messages":true}"#,
    )
    .unwrap();
    assert_eq!(got.label(), "detached");
    assert!(got.is_dirty && got.has_messages);
}

#[test]
fn refusals_say_what_the_web_says() {
    let words = |code: &str| {
        refusal(
            400,
            &format!("{{\"error\":\"{code}\",\"code\":\"{code}\",\"message\":\"Local changes\"}}"),
        )
    };
    assert_eq!(
        words("git_not_installed"),
        "Git is not installed on this machine."
    );
    assert_eq!(
        words("not_a_git_repo"),
        "This folder is not a Git repository."
    );
    assert_eq!(words("not_git"), "This folder is not a Git repository.");
    assert!(words("checkout_failed").contains("Local changes"));
}
