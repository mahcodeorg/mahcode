//! The daemon's mailbox checker: every ten minutes it looks for commits by
//! others that touched each enabled mailbox file and sends their text to the
//! mailbox's bot. No model is involved unless there is something new.
//!
//! The last handled commit moves only once the message is in the bot's
//! transcript, so a restart or a failed delivery neither loses a change nor
//! sends it twice. A busy, stopped or asking bot gets it later.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};

use chrono::Utc;
use mahcode_core::{MessageId, SessionId, SessionStatus, SystemEvent};
use tokio::sync::OwnedMutexGuard;
use tokio::task::{JoinHandle, JoinSet};
use uuid::Uuid;

use crate::AppState;
use crate::db_bots::BotRecord;
use crate::db_mailboxes::Mailbox;
use crate::git_watch::{self, CommitInfo};
use crate::mailbox;
use crate::mailbox_message::{self, Incoming, MAX_COMMITS};

/// Milliseconds between checks of one mailbox.
pub(crate) const CHECK_EVERY_MS: i64 = 10 * 60 * 1000;
/// How often waiting messages are retried and due mailboxes picked up.
const TICK: Duration = Duration::from_secs(5);
/// Failed checks in a row (about an hour) before the user is told. A count of
/// checks, so a computer that slept does not trigger it.
pub(crate) const NOTIFY_AFTER: i64 = 6;
/// How long a check waits to see its message in the transcript.
const ACCEPT_WAIT: Duration = Duration::from_secs(3);
pub(crate) const NO_EMAIL: &str = "git user.email is not set in the project";
/// `messages.via` of a mailbox message.
pub(crate) const VIA: &str = "mailbox";

/// What one check did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Report {
    Off,
    NothingNew,
    /// First successful fetch: watching from here.
    Started,
    OwnOnly,
    Sent(usize),
    /// New entries the bot cannot take yet.
    Waiting(usize),
    /// An earlier message is still on its way.
    Sending,
    Rewritten,
    Failed(String),
}

impl Report {
    pub(crate) fn summary(&self) -> String {
        match self {
            Self::Off => "The mailbox is off.".into(),
            Self::NothingNew => "Nothing new.".into(),
            Self::Started => "Watching from the latest commit.".into(),
            Self::OwnOnly => "Only your own commits are new.".into(),
            Self::Sent(n) => format!("Sent {n} new commit(s) to the chat."),
            Self::Waiting(n) => format!("{n} new commit(s); they are sent when the bot is free."),
            Self::Sending => "An earlier message is still on its way to the chat.".into(),
            Self::Rewritten => {
                "The branch history was rewritten; the bot is told to check the file.".into()
            }
            Self::Failed(error) => format!("Check failed: {error}"),
        }
    }
}

/// Where a check gets the branch tip from.
#[derive(Clone, Copy)]
pub(crate) enum Source {
    /// Fetch; checks passing the same `since` share the fetch. Only
    /// `scheduled` ones count towards the failure notice.
    Fetch { since: Instant, scheduled: bool },
    /// The last fetch, to deliver what waited.
    Local,
}

static LOCKS: LazyLock<Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>> =
    LazyLock::new(Mutex::default);

/// Mailboxes whose remote is being looked at right now.
static CHECKING: LazyLock<Mutex<HashSet<String>>> = LazyLock::new(Mutex::default);

pub(crate) fn is_checking(id: &str) -> bool {
    CHECKING
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .contains(id)
}

/// Marks a mailbox as being checked until dropped.
struct Checking(String);

impl Checking {
    fn start(id: &str) -> Self {
        let mut set = CHECKING.lock().unwrap_or_else(|e| e.into_inner());
        set.insert(id.to_string());
        Self(id.to_string())
    }
}

impl Drop for Checking {
    fn drop(&mut self) {
        CHECKING
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&self.0);
    }
}

fn lock_of(id: &str) -> Arc<tokio::sync::Mutex<()>> {
    LOCKS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .entry(id.to_string())
        .or_default()
        .clone()
}

/// Start the daemon's checker.
pub(crate) fn spawn_mailbox_checker(state: AppState) -> JoinHandle<()> {
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(TICK);
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        let mut running = JoinSet::new();
        loop {
            tick.tick().await;
            while running.try_join_next().is_some() {}
            start_due(&state, Utc::now().timestamp_millis(), &mut running);
        }
    })
}

/// Start a check for every mailbox that needs one and is not being checked.
pub(crate) fn start_due(state: &AppState, now_ms: i64, running: &mut JoinSet<Report>) {
    let mailboxes = state.db.enabled_mailboxes().unwrap_or_else(|error| {
        tracing::warn!(%error, "mailbox: could not list mailboxes");
        Vec::new()
    });
    let since = Instant::now();
    for m in mailboxes {
        let due = m
            .last_checked_at
            .is_none_or(|at| now_ms - at >= CHECK_EVERY_MS || now_ms < at);
        let source = if due {
            Source::Fetch {
                since,
                scheduled: true,
            }
        } else if m.pending_message_id.is_some()
            || m.waiting && bot_session(state, &m).is_some_and(|id| is_free(state, id))
        {
            Source::Local
        } else {
            continue;
        };
        // Still being checked: leave it.
        let Ok(guard) = lock_of(&m.id).try_lock_owned() else {
            continue;
        };
        let state = state.clone();
        running.spawn(async move { check_locked(&state, &m.id, source, guard).await });
    }
}

/// Check one mailbox now, after any check already running on it.
pub(crate) async fn check(state: &AppState, id: &str, source: Source) -> Report {
    let guard = lock_of(id).lock_owned().await;
    check_locked(state, id, source, guard).await
}

fn bot_session(state: &AppState, m: &Mailbox) -> Option<SessionId> {
    state
        .db
        .get_bot(&m.bot_id)
        .ok()
        .flatten()
        .map(|b| b.session_id)
}

/// Whether a message can be handed over now: the bot is not stopped or asking,
/// and is either idle or compacting, which keeps the message for afterwards
/// (`held_messages`). A running turn is left alone.
fn is_free(state: &AppState, session: SessionId) -> bool {
    !state.db.has_stop_latch(&session).unwrap_or(true)
        && matches!(state.db.pending_question_call(&session), Ok(None))
        && (crate::held_messages::should_hold(state, session) || !is_working(state, session))
}

fn is_working(state: &AppState, session: SessionId) -> bool {
    state.db.turn_queue_depth(session) > 0
        || state.db.turn_lock(session).try_lock().is_err()
        || matches!(state.db.get_session(&session), Ok(Some(s)) if s.status == SessionStatus::Running)
}

fn save(state: &AppState, m: &Mailbox) -> bool {
    state.db.save_mailbox_progress(m).unwrap_or_else(|error| {
        tracing::warn!(%error, mailbox = %m.id, "mailbox: could not save progress");
        false
    })
}

/// Advance past the pending message once it is accepted: in the transcript, or
/// kept until a compaction ends.
fn settle(state: &AppState, m: &mut Mailbox) -> bool {
    let arrived = m
        .pending_message_id
        .as_deref()
        .and_then(|id| Uuid::parse_str(id).ok())
        .map(MessageId)
        .is_some_and(|id| {
            // Held first: it moves from there into the transcript.
            matches!(state.db.held_group(id), Ok(Some(_)))
                || state.db.message_exists(id).unwrap_or(false)
        });
    if arrived {
        m.last_commit = m.pending_commit.take();
        m.pending_message_id = None;
        m.waiting = false;
    }
    arrived
}

/// Run one check and tell clients what it changed. Looking at the remote is
/// announced from start to end; a delivery retry only when it changed what is
/// shown, so the tick stays silent while nothing happens.
async fn check_locked(
    state: &AppState,
    id: &str,
    source: Source,
    _guard: OwnedMutexGuard<()>,
) -> Report {
    let Some(m) = state.db.mailbox(id).ok().flatten().filter(|m| m.enabled) else {
        return Report::Off;
    };
    let (bot_id, before) = (m.bot_id.clone(), mailbox::view(&m));
    let fetching = matches!(source, Source::Fetch { .. });
    let checking = fetching.then(|| Checking::start(id));
    if fetching {
        mailbox::changed(state, &bot_id);
    }
    let report = run_check(state, m, source).await;
    drop(checking);
    let after = state.db.mailbox(id).ok().flatten();
    // A mailbox removed or moved meanwhile was announced by that change.
    if fetching || after.is_some_and(|m| mailbox::view(&m) != before) {
        mailbox::changed(state, &bot_id);
    }
    report
}

async fn run_check(state: &AppState, mut m: Mailbox, source: Source) -> Report {
    let Some(bot) = state.db.get_bot(&m.bot_id).ok().flatten() else {
        return fail(state, m, None, source, "the bot is gone".into()).await;
    };
    if matches!(source, Source::Fetch { .. }) {
        m.last_checked_at = Some(Utc::now().timestamp_millis());
    }
    if m.pending_message_id.is_some() {
        // Sample before looking for the message, so a turn that ends in
        // between is not taken for a dropped one.
        let working = is_working(state, bot.session_id);
        if !settle(state, &mut m) {
            if working {
                save(state, &m);
                return Report::Sending;
            }
            // Dropped before it was written (stop, restart): the next full
            // check sends it again.
            m.pending_message_id = None;
            m.pending_commit = None;
            if matches!(source, Source::Local) {
                save(state, &m);
                return Report::Sending;
            }
        }
    }
    match look(state, &m, source).await {
        Ok(found) => {
            if matches!(source, Source::Fetch { .. }) {
                recovered(state, &bot, &mut m).await;
            }
            act(state, &bot, m, found).await
        }
        Err(error) => fail(state, m, Some(&bot), source, error).await,
    }
}

/// What the branch holds compared with the last handled commit.
enum Found {
    Nothing,
    Start(String),
    OwnOnly(String),
    Rewritten(String),
    New {
        tip: String,
        shown: Vec<Incoming>,
        total: usize,
    },
}

async fn look(state: &AppState, m: &Mailbox, source: Source) -> Result<Found, String> {
    let dir: PathBuf = state
        .db
        .get_project_by_id(&m.project_id)
        .map_err(|e| e.to_string())?
        .ok_or("the project is gone")?
        .path
        .into();
    let root = git_watch::repo_root(&dir).await?;
    let ours = git_watch::user_email(&dir)
        .await
        .ok_or(NO_EMAIL)?
        .to_lowercase();
    let tip = match source {
        Source::Fetch { since, .. } => git_watch::fetch(&root, &m.remote, &m.branch, since).await?,
        Source::Local => git_watch::tip(&root, &m.remote, &m.branch)
            .await
            .ok_or("the branch has not been fetched yet")?,
    };
    if !git_watch::is_file(&root, &tip, &m.file_path).await? {
        return Err(format!(
            "{} is not a file on {}/{}",
            m.file_path, m.remote, m.branch
        ));
    }
    let Some(last) = m.last_commit.as_deref() else {
        return Ok(Found::Start(tip));
    };
    if last == tip {
        return Ok(Found::Nothing);
    }
    if !git_watch::is_ancestor(&root, last, &tip).await? {
        return Ok(Found::Rewritten(tip));
    }
    let commits = git_watch::commits_touching(&root, last, &tip, &m.file_path).await?;
    let any = !commits.is_empty();
    let others: Vec<CommitInfo> = commits
        .into_iter()
        .filter(|c| c.email.to_lowercase() != ours)
        .collect();
    let (mut shown, mut total) = (Vec::new(), 0);
    for commit in others {
        if shown.len() >= MAX_COMMITS {
            total += 1;
            continue;
        }
        let change = git_watch::file_change(&root, &commit, &m.file_path).await?;
        if !change.added.is_empty() || change.rewrote {
            total += 1;
            shown.push((commit, change));
        }
    }
    Ok(match (total, any) {
        (0, false) => Found::Start(tip),
        (0, true) => Found::OwnOnly(tip),
        _ => Found::New { tip, shown, total },
    })
}

async fn act(state: &AppState, bot: &BotRecord, mut m: Mailbox, found: Found) -> Report {
    let (tip, report) = match found {
        Found::Nothing => {
            m.waiting = false;
            save(state, &m);
            return Report::NothingNew;
        }
        Found::Start(tip) => {
            // Also a branch that moved without touching the file.
            let report = if m.last_commit.is_none() {
                Report::Started
            } else {
                Report::NothingNew
            };
            (tip, report)
        }
        Found::OwnOnly(tip) => (tip, Report::OwnOnly),
        Found::Rewritten(tip) => {
            let text = mailbox_message::history_rewritten(&m);
            return deliver(state, bot, m, tip, text, None).await;
        }
        Found::New { tip, shown, total } => {
            if let Some((newest, _)) = shown.last() {
                m.last_change_author = Some(mailbox_message::one_line(&newest.author, 80));
                m.last_change_at = Some(newest.time.saturating_mul(1000));
            }
            let text = mailbox_message::new_entries(&m, &shown, total);
            return deliver(state, bot, m, tip, text, Some(total)).await;
        }
    };
    m.last_commit = Some(tip);
    m.waiting = false;
    save(state, &m);
    report
}

/// Hand `text` to the bot; `commits` is `None` for the rewritten notice.
async fn deliver(
    state: &AppState,
    bot: &BotRecord,
    mut m: Mailbox,
    tip: String,
    text: String,
    commits: Option<usize>,
) -> Report {
    let session = bot.session_id;
    if !is_free(state, session) {
        m.waiting = true;
        save(state, &m);
        return commits.map_or(Report::Rewritten, Report::Waiting);
    }
    let message_id = MessageId::new();
    m.pending_message_id = Some(message_id.0.to_string());
    m.pending_commit = Some(tip);
    m.waiting = false;
    // Recorded first: a restart from here on finds what was on its way.
    if !save(state, &m) {
        return Report::NothingNew;
    }
    // The ticket comes before the latch check, so a later stop discards it.
    let mut ticket = crate::turn_queue::QueuedTurn::enter(&state.db, session);
    if state.db.has_stop_latch(&session).unwrap_or(true) {
        m.pending_message_id = None;
        m.pending_commit = None;
        m.waiting = true;
        save(state, &m);
        return commits.map_or(Report::Rewritten, Report::Waiting);
    }
    crate::message_origin::register_pending_via(message_id, VIA);
    let messages = [(text.clone(), Some(message_id))];
    ticket.hold(state, &messages, None, None, None);
    crate::session_launch::spawn_user_turn_with_ticket(
        state, session, message_id, text, None, ticket,
    );
    let started = Instant::now();
    while started.elapsed() < ACCEPT_WAIT {
        if settle(state, &mut m) {
            save(state, &m);
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    commits.map_or(Report::Rewritten, Report::Sent)
}

async fn fail(
    state: &AppState,
    mut m: Mailbox,
    bot: Option<&BotRecord>,
    source: Source,
    error: String,
) -> Report {
    let error = git_watch::scrub(&error);
    tracing::info!(mailbox = %m.id, %error, "mailbox check failed");
    m.last_error = Some(error.clone());
    m.waiting = false;
    if matches!(
        source,
        Source::Fetch {
            scheduled: true,
            ..
        }
    ) {
        m.failures += 1;
        if m.failures >= NOTIFY_AFTER
            && !m.notified
            && let Some(bot) = bot
        {
            m.notified = true;
            let text = format!(
                "The agent mailbox ({}) has been failing for about an hour: {error}",
                m.file_path
            );
            tell_user(state, bot, text).await;
        }
    }
    save(state, &m);
    Report::Failed(error)
}

async fn recovered(state: &AppState, bot: &BotRecord, m: &mut Mailbox) {
    if m.notified {
        let text = format!("The agent mailbox ({}) works again.", m.file_path);
        tell_user(state, bot, text).await;
    }
    m.last_error = None;
    m.failures = 0;
    m.notified = false;
}

/// Through Telegram when the bot has it, and in the bot's open chat.
async fn tell_user(state: &AppState, bot: &BotRecord, text: String) {
    // An error event ends the running look of a chat: only for an idle one.
    if !is_working(state, bot.session_id) {
        let _ = state.event_bus.publish(SystemEvent::ErrorOccurred {
            session_id: Some(bot.session_id),
            message: text.clone(),
        });
    }
    if let Some(telegram) = crate::telegram::TelegramHandle::for_state(state) {
        let bot = bot.clone();
        tokio::spawn(async move {
            if let Err(error) = telegram.send_as_bot(&bot, None, &text).await {
                tracing::debug!(%error, "mailbox notice not sent to Telegram");
            }
        });
    }
}

#[cfg(test)]
#[path = "mailbox_check_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "mailbox_events_tests.rs"]
mod events_tests;
