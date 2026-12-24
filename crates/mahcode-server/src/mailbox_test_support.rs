//! A project repository with a bare remote and a second clone that plays the
//! other side.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use mahcode_core::{SessionId, SessionStatus};
use tempfile::TempDir;

use crate::bot_context_test_support::{Fixture, PROJECT, fixture};
use crate::db_bots::BotRecord;
use crate::db_mailboxes::Mailbox;
use crate::mailbox::{self, MailboxError, MailboxInput};
use crate::mailbox_check::{self, Report, Source};

pub(crate) const FILE: &str = "docs/MAILBOX.md";
pub(crate) const US: &str = "us@example.com";
pub(crate) const THEM: &str = "them@example.com";

pub(crate) fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args([
            "-c",
            "commit.gpgsign=false",
            "-c",
            "core.hooksPath=/dev/null",
        ])
        .args(args)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .output()
        .expect("git runs");
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

fn identity(dir: &Path, name: &str, email: &str) {
    git(dir, &["config", "user.name", name]);
    git(dir, &["config", "user.email", email]);
}

pub(crate) struct World {
    pub fx: Fixture,
    pub bot: BotRecord,
    pub ours: PathBuf,
    pub theirs: PathBuf,
    pub remote: PathBuf,
    _dir: TempDir,
}

impl World {
    pub fn new() -> Self {
        let fx = fixture();
        let dir = TempDir::new().unwrap();
        let remote = dir.path().join("remote.git");
        let theirs = dir.path().join("theirs");
        let ours = PathBuf::from(
            fx.state
                .db
                .get_project_by_id(PROJECT)
                .unwrap()
                .unwrap()
                .path,
        );
        git(
            dir.path(),
            &["init", "-q", "--bare", "-b", "main", "remote.git"],
        );
        git(dir.path(), &["clone", "-q", "remote.git", "theirs"]);
        identity(&theirs, "Them", THEM);
        git(&theirs, &["checkout", "-q", "-B", "main"]);
        std::fs::create_dir_all(theirs.join("docs")).unwrap();
        std::fs::write(theirs.join(FILE), "# Mailbox\n\nAppend only.\n").unwrap();
        std::fs::write(theirs.join("other.txt"), "one\n").unwrap();
        git(&theirs, &["add", "-A"]);
        git(&theirs, &["commit", "-qm", "start"]);
        git(&theirs, &["push", "-q", "origin", "main"]);
        git(&ours, &["init", "-q", "-b", "main"]);
        identity(&ours, "Us", US);
        git(
            &ours,
            &["remote", "add", "origin", remote.to_str().unwrap()],
        );
        git(&ours, &["pull", "-q", "origin", "main"]);
        let bot = fx.bot("b1", false);
        Self {
            fx,
            bot,
            ours,
            theirs,
            remote,
            _dir: dir,
        }
    }

    pub async fn save(&self, bot: &BotRecord, input: MailboxInput) -> Result<(), MailboxError> {
        mailbox::save(&self.fx.state, bot, input).await
    }

    pub async fn enable(&self) {
        self.save(&self.bot, on(FILE)).await.unwrap();
    }

    pub fn record(&self) -> Mailbox {
        self.fx
            .state
            .db
            .mailbox_of_bot(&self.bot.id)
            .unwrap()
            .unwrap()
    }

    pub async fn check(&self) -> Report {
        self.settled(self.bot.session_id).await;
        let source = Source::Fetch {
            since: Instant::now(),
            scheduled: true,
        };
        mailbox_check::check(&self.fx.state, &self.record().id, source).await
    }

    /// Wait for the bot's turn to end.
    pub async fn settled(&self, session: SessionId) {
        let db = &self.fx.state.db;
        for _ in 0..1000 {
            let running =
                db.get_session(&session).unwrap().unwrap().status == SessionStatus::Running;
            if db.turn_queue_depth(session) == 0
                && db.turn_lock(session).try_lock().is_ok()
                && !running
            {
                return;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    }

    /// Append `text` to the mailbox in their clone and push it.
    pub fn they_write(&self, text: &str) -> String {
        push_entry(&self.theirs, text)
    }

    pub fn we_write(&self, text: &str) -> String {
        push_entry(&self.ours, text)
    }

    /// The mailbox messages in the bot's transcript.
    pub fn received(&self) -> Vec<String> {
        self.fx
            .state
            .db
            .list_messages(&self.bot.session_id)
            .unwrap()
            .into_iter()
            .map(|m| m.content)
            .filter(|c| c.starts_with("[Agent mailbox — "))
            .collect()
    }
}

pub(crate) fn push_entry(clone: &Path, text: &str) -> String {
    git(
        clone,
        &["pull", "-q", "--rebase", "--autostash", "origin", "main"],
    );
    let path = clone.join(FILE);
    let mut body = std::fs::read_to_string(&path).unwrap();
    body.push_str(&format!("\n{text}\n"));
    std::fs::write(&path, body).unwrap();
    git(clone, &["add", FILE]);
    git(
        clone,
        &[
            "commit",
            "-qm",
            &format!("mailbox: {}", text.lines().next().unwrap_or_default()),
        ],
    );
    git(clone, &["push", "-q", "origin", "HEAD:main"]);
    git(clone, &["rev-parse", "HEAD"])
}

pub(crate) fn on(file: &str) -> MailboxInput {
    MailboxInput {
        enabled: Some(true),
        file: Some(file.into()),
        ..MailboxInput::default()
    }
}
