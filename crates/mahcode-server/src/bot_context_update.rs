//! The Bot Context update job: one per bot at a time, never holding the
//! session turn lock or touching session status. Each committed chunk advances
//! the bookmark, so a failure resumes where it stopped.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::Duration;

use chrono::Utc;
use mahcode_agent::utility::UtilityEvent;
use mahcode_agent::utility_queue::Urgency;
use mahcode_core::{Message, ModelRetry, Role, SessionId, SessionStatus, SystemEvent};
use tokio::sync::OwnedMutexGuard;
use tokio::task::JoinHandle;

use crate::AppState;
use crate::bot_context_age as dates;
use crate::bot_context_extract as extract;
use crate::bot_context_review as review;
use crate::db_bot_context::{ContextState, WriteMeta};
use crate::db_bots::BotRecord;
use crate::dispatch::load_full_history;
use crate::error::ServerError;
use crate::utility_model;

const STREAM_IDLE_TIMEOUT: Duration = Duration::from_secs(90);
/// The clean-up reads the whole page at once, and a reasoning model may stay
/// silent for minutes before its first token.
const REVIEW_IDLE_TIMEOUT: Duration = Duration::from_secs(300);
/// Upper bound on one attempt of a model request. Reasoning models stream for
/// minutes, so only silence (the idle timeout) means a call is stuck.
const CALL_TIMEOUT: Duration = Duration::from_secs(600);

type Key = (usize, String);
type Locks = Mutex<HashMap<Key, Arc<tokio::sync::Mutex<()>>>>;

static LOCKS: LazyLock<Locks> = LazyLock::new(Mutex::default);
/// Bots with a run between its start and its `finished` event.
static UPDATING: LazyLock<Mutex<HashMap<Key, Run>>> = LazyLock::new(Mutex::default);

struct Run {
    urgency: Urgency,
    progress: Option<Progress>,
}

/// Where a running update is, for a client that opens midway.
#[derive(Clone, Debug, serde::Serialize)]
pub(crate) struct Progress {
    stage: String,
    chunk: usize,
    chunks: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    retry: Option<ModelRetry>,
    queued: bool,
}

fn key(state: &AppState, bot_id: &str) -> Key {
    (Arc::as_ptr(&state.db) as usize, bot_id.to_string())
}

fn lock_for(state: &AppState, bot_id: &str) -> Arc<tokio::sync::Mutex<()>> {
    LOCKS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .entry(key(state, bot_id))
        .or_default()
        .clone()
}

/// Whether an update is running for the bot.
pub(crate) fn is_updating(state: &AppState, bot_id: &str) -> bool {
    UPDATING
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .contains_key(&key(state, bot_id))
}

/// The right to update one bot: holds its lock and marks it updating.
struct Slot {
    key: Key,
    _lock: OwnedMutexGuard<()>,
}

impl Slot {
    fn claim(state: &AppState, bot_id: &str, lock: OwnedMutexGuard<()>, urgency: &Urgency) -> Self {
        let key = key(state, bot_id);
        UPDATING.lock().unwrap_or_else(|e| e.into_inner()).insert(
            key.clone(),
            Run {
                urgency: urgency.clone(),
                progress: None,
            },
        );
        Self { key, _lock: lock }
    }

    fn record(&self, progress: Progress) {
        let mut runs = UPDATING.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(run) = runs.get_mut(&self.key) {
            run.progress = Some(progress);
        }
    }

    /// Clear the `updating` mark while still holding the lock.
    fn release_mark(&self) {
        UPDATING
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&self.key);
    }
}

impl Drop for Slot {
    fn drop(&mut self) {
        // Runs before the lock is released, so a waiter's mark is never removed.
        self.release_mark();
    }
}

/// The urgency of the bot's run that is going.
fn running(state: &AppState, bot_id: &str) -> Option<Urgency> {
    UPDATING
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(&key(state, bot_id))
        .map(|run| run.urgency.clone())
}

/// The latest progress of the bot's running update.
pub(crate) fn progress_of(state: &AppState, bot_id: &str) -> Option<Progress> {
    UPDATING
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(&key(state, bot_id))
        .and_then(|run| run.progress.clone())
}

/// Only a person pressing the button waits for a run of its own. A stop leaves
/// the update going, so it outlives one.
fn urgency_of(trigger: &str) -> Urgency {
    if trigger == "manual" {
        Urgency::waiting()
    } else {
        Urgency::background()
    }
    .outliving_stop()
}

/// Start an update in the background, without holding the chat, unless one is
/// running; `None` when it is.
pub(crate) fn try_spawn_update(
    state: &AppState,
    bot_id: &str,
    trigger: &'static str,
) -> Option<JoinHandle<()>> {
    let urgency = urgency_of(trigger);
    let Ok(lock) = lock_for(state, bot_id).try_lock_owned() else {
        if urgency.is_waiting()
            && let Some(current) = running(state, bot_id)
        {
            current.raise();
        }
        return None;
    };
    // Marked before returning, so a client that reads right away sees it.
    let slot = Slot::claim(state, bot_id, lock, &urgency);
    let (state, bot_id) = (state.clone(), bot_id.to_string());
    Some(tokio::spawn(async move {
        urgency.scope(run(&state, &bot_id, trigger, slot)).await;
    }))
}

/// Rows after the bookmark, limited to completed turns when `running`.
fn unprocessed(rows: &[(String, Role, bool, i64)], at: &ContextState) -> (usize, usize) {
    // `(id, role, has_tool_calls, created_at µs)`
    let start = at
        .bookmark_message_id
        .as_ref()
        .and_then(|id| rows.iter().position(|r| r.0 == *id))
        .map(|i| i + 1)
        .or_else(|| {
            let after = at.bookmark_at?;
            Some(rows.iter().position(|r| r.3 > after).unwrap_or(rows.len()))
        })
        .unwrap_or(0);
    (start, rows.len())
}

/// Where the turn still in progress begins: the last user message and any
/// steers before it, back to the previous final answer.
fn running_turn_start(rows: &[(String, Role, bool, i64)]) -> usize {
    let Some(mut start) = rows.iter().rposition(|r| r.1 == Role::User) else {
        return rows.len();
    };
    let mut index = start;
    while index > 0 {
        index -= 1;
        match rows[index] {
            (_, Role::User, ..) => start = index,
            (_, Role::Assistant, false, _) => break,
            _ => {}
        }
    }
    start
}

fn history_rows(history: &[Message]) -> Vec<(String, Role, bool, i64)> {
    history
        .iter()
        .filter(|m| m.role != Role::Tool && extract::is_conversation(m.role, &m.content))
        .map(|m| {
            (
                m.id.to_string(),
                m.role,
                !m.tool_calls.is_empty(),
                m.created_at.timestamp_micros(),
            )
        })
        .collect()
}

fn is_running(state: &AppState, session_id: &SessionId) -> bool {
    state
        .db
        .get_session(session_id)
        .ok()
        .flatten()
        .is_some_and(|s| s.status == SessionStatus::Running)
}

pub(crate) fn is_turn_busy(state: &AppState, session_id: &SessionId) -> bool {
    is_running(state, session_id) || state.db.turn_lock(*session_id).try_lock().is_err()
}

type Row = (String, Role, bool, i64);

/// The stored conversation as rows, with the current bookmark.
fn stored_rows(state: &AppState, bot: &BotRecord) -> Option<(Vec<Row>, ContextState)> {
    let (Ok(records), Ok(at)) = (
        state.db.list_messages(&bot.session_id),
        state.db.context_state(&bot.id),
    ) else {
        return None;
    };
    let rows = records
        .iter()
        .filter(|m| m.role != Role::Tool && extract::is_conversation(m.role, &m.content))
        .map(|m| {
            // Stored rows carry no tool calls; an empty answer is a tool step.
            let step = m.content.trim().is_empty();
            (
                m.id.to_string(),
                m.role,
                step,
                m.created_at.timestamp_micros(),
            )
        })
        .collect();
    Some((rows, at))
}

fn count_messages(rows: &[Row]) -> usize {
    rows.iter()
        .filter(|r| matches!(r.1, Role::User | Role::Assistant))
        .count()
}

/// User and assistant messages of completed turns not yet processed.
pub(crate) fn pending_messages(state: &AppState, bot: &BotRecord) -> usize {
    let Some((rows, at)) = stored_rows(state, bot) else {
        return 0;
    };
    let (start, mut end) = unprocessed(&rows, &at);
    if is_turn_busy(state, &bot.session_id) {
        end = running_turn_start(&rows);
    }
    count_messages(rows.get(start..end.max(start)).unwrap_or_default())
}

/// `(read, total)` messages of the history, from the bookmark.
pub(crate) fn history_read(state: &AppState, bot: &BotRecord) -> (usize, usize) {
    let Some((rows, at)) = stored_rows(state, bot) else {
        return (0, 0);
    };
    let (start, _) = unprocessed(&rows, &at);
    let read = rows.get(..start).unwrap_or_default();
    (count_messages(read), count_messages(&rows))
}

#[derive(Debug, Default, Clone, Copy)]
struct Stats {
    added: usize,
    updated: usize,
    archived: usize,
}

/// What a stage's model request is doing.
enum Notice {
    Working,
    /// Waiting for a free slot.
    Queued,
    Retry(ModelRetry),
}

/// Emits `started` on creation and `finished` on every exit, including panic
/// and cancellation.
struct RunGuard {
    state: AppState,
    bot_id: String,
    session_id: SessionId,
    trigger: &'static str,
    slot: Slot,
    stats: Stats,
    finished: bool,
}

impl RunGuard {
    fn start(state: &AppState, bot: &BotRecord, trigger: &'static str, slot: Slot) -> Self {
        let _ = state
            .db
            .context_attempt_started(&bot.id, Utc::now().timestamp_millis());
        let _ = state
            .event_bus
            .publish(SystemEvent::BotContextUpdateStarted {
                session_id: bot.session_id,
                bot_id: bot.id.clone(),
                trigger: trigger.to_string(),
            });
        Self {
            state: state.clone(),
            bot_id: bot.id.clone(),
            session_id: bot.session_id,
            trigger,
            slot,
            stats: Stats::default(),
            finished: false,
        }
    }

    fn progress(&self, stage: &str, chunk: usize, chunks: usize) {
        self.publish_progress(stage, chunk, chunks, Notice::Working);
    }

    fn publish_progress(&self, stage: &str, chunk: usize, chunks: usize, notice: Notice) {
        let (retry, queued) = match notice {
            Notice::Working => (None, false),
            Notice::Queued => (None, true),
            Notice::Retry(retry) => (Some(retry), false),
        };
        self.slot.record(Progress {
            stage: stage.to_string(),
            chunk,
            chunks,
            retry: retry.clone(),
            queued,
        });
        let _ = self
            .state
            .event_bus
            .publish(SystemEvent::BotContextProgress {
                session_id: self.session_id,
                bot_id: self.bot_id.clone(),
                trigger: self.trigger.to_string(),
                stage: stage.to_string(),
                chunk,
                chunks,
                retry,
                queued,
            });
    }

    fn count(&mut self, applied: &[crate::bot_context::Mutation]) {
        for mutation in applied {
            match mutation.action {
                "add" => self.stats.added += 1,
                "archive" => self.stats.archived += 1,
                "update" | "done" | "outdated" => self.stats.updated += 1,
                _ => {}
            }
        }
    }

    fn finish(&mut self, error: Option<String>) {
        self.finished = true;
        let now = Utc::now().timestamp_millis();
        let _ = self
            .state
            .db
            .context_attempt_finished(&self.bot_id, now, error.as_deref());
        let version = self
            .state
            .db
            .context_state(&self.bot_id)
            .map_or(0, |s| s.version);
        // Clients re-read on this event: `updating` must already be false.
        self.slot.release_mark();
        let _ = self
            .state
            .event_bus
            .publish(SystemEvent::BotContextUpdateFinished {
                session_id: self.session_id,
                bot_id: self.bot_id.clone(),
                trigger: self.trigger.to_string(),
                ok: error.is_none(),
                added: self.stats.added,
                updated: self.stats.updated,
                archived: self.stats.archived,
                version,
                error,
            });
    }
}

impl Drop for RunGuard {
    fn drop(&mut self) {
        if !self.finished {
            self.finish(Some("Context update was interrupted.".into()));
        }
    }
}

async fn run(state: &AppState, bot_id: &str, trigger: &'static str, slot: Slot) {
    let Ok(Some(bot)) = state.db.get_bot(bot_id) else {
        return;
    };
    if !bot.context_enabled {
        return;
    }
    let mut guard = RunGuard::start(state, &bot, trigger, slot);
    let result = update(state, &bot, &mut guard).await;
    if let Err(error) = &result {
        tracing::warn!(bot_id, %error, "bot context update failed");
    }
    guard.finish(result.err().map(|e| e.to_string()));
}

fn upto_row(history: &[Message], rows: &[Row], end: usize) -> usize {
    if end == 0 {
        return 0;
    }
    let last = &rows[end - 1];
    let mut upto = history
        .iter()
        .position(|m| m.id.to_string() == last.0)
        .map_or(history.len(), |i| i + 1);
    while history.get(upto).is_some_and(|m| m.role == Role::Tool) {
        upto += 1;
    }
    upto
}

async fn update(
    state: &AppState,
    bot: &BotRecord,
    guard: &mut RunGuard,
) -> Result<(), ServerError> {
    let history = load_full_history(&state.db, &bot.session_id)?;
    let rows = history_rows(&history);
    let at = state.db.context_state(&bot.id)?;
    let (start, mut end) = unprocessed(&rows, &at);
    // Check after loading history so an incoming turn that already inserted its
    // user message (even before marking the session Running) is excluded.
    if !crate::bot_compactor::is_compacting(&bot.session_id) && is_turn_busy(state, &bot.session_id)
    {
        end = running_turn_start(&rows);
    }
    if start >= end {
        if !at.built {
            commit(state, bot, None, Vec::new(), true, false, guard)?;
            return Ok(());
        }
        let items = state.db.context_items(&bot.id)?;
        let chars = crate::bot_context::render(&items).chars().count();
        if chars <= review::SOFT_TARGET_CHARS {
            return Ok(());
        }
        let origins: HashSet<String> = state
            .db
            .list_message_origins_for_session(bot.session_id)?
            .keys()
            .map(ToString::to_string)
            .collect();
        let upto = upto_row(&history, &rows, end);
        let recent = review::recent_sources(&history[..upto], &origins);
        let said = dates::said_times(&history);
        let model = crate::bot_compactor::resolve_compactor_model(
            state,
            bot.compactor_model.as_deref(),
            None,
            Some(bot.session_id),
        )?;
        run_clean_up_and_backstop(state, bot, &model, (&recent, &said), 1, guard).await?;
        return Ok(());
    }
    let origins: HashSet<String> = state
        .db
        .list_message_origins_for_session(bot.session_id)?
        .keys()
        .map(ToString::to_string)
        .collect();
    let last = &rows[end - 1];
    let upto = upto_row(&history, &rows, end);
    let recent = review::recent_sources(&history[..upto], &origins);
    let said = dates::said_times(&history);
    let wanted: HashSet<&str> = rows[start..end].iter().map(|r| r.0.as_str()).collect();
    let mut include = false;
    let selected: Vec<Message> = history
        .into_iter()
        .filter(|m| {
            if m.role != Role::Tool {
                include = wanted.contains(m.id.to_string().as_str());
            }
            include
        })
        .collect();
    let sources = extract::sources(selected, &origins);
    let size = if at.built {
        extract::CHUNK_CHARS
    } else {
        extract::BUILD_CHUNK_CHARS
    };
    let chunks = extract::chunks(&sources, size);
    if chunks.is_empty() {
        commit(
            state,
            bot,
            Some((&last.0, last.3)),
            Vec::new(),
            true,
            false,
            guard,
        )?;
        return Ok(());
    }
    let model = crate::bot_compactor::resolve_compactor_model(
        state,
        bot.compactor_model.as_deref(),
        None,
        Some(bot.session_id),
    )?;
    let total = chunks.len();
    let mut committed_any = false;
    let loop_result: Result<bool, ServerError> = async {
        for (index, chunk) in chunks.into_iter().enumerate() {
            let number = index + 1;
            // Stop promptly if the feature was switched off or the bot deleted.
            if !state
                .db
                .get_bot(&bot.id)?
                .is_some_and(|b| b.context_enabled)
            {
                return Ok(false);
            }
            guard.progress("reading", number, total);
            let items = state.db.context_items(&bot.id)?;
            let (input, aliases) = extract::extract_input(&items, chunk);

            guard.progress("extracting", number, total);
            let raw = ask(
                state,
                bot.session_id,
                &model,
                (extract::EXTRACT_PROMPT, STREAM_IDLE_TIMEOUT),
                &input,
                extract::parse_edits,
                |notice| guard.publish_progress("extracting", number, total, notice),
            )
            .await?;
            let mut edits =
                extract::validate(&raw, &items, &aliases, chunk, Utc::now().timestamp_millis());
            if !edits.is_empty() {
                guard.progress("verifying", number, total);
                let supported = ask(
                    state,
                    bot.session_id,
                    &model,
                    (extract::VERIFY_PROMPT, STREAM_IDLE_TIMEOUT),
                    &extract::verify_input(&edits),
                    extract::parse_supported,
                    |notice| guard.publish_progress("verifying", number, total, notice),
                )
                .await?;
                let mut n = 0;
                edits.retain(|edit| {
                    n += 1;
                    let keep = supported.contains(&n);
                    if !keep {
                        tracing::debug!(edit = ?edit.mutation.after, "bot context edit unsupported");
                    }
                    keep
                });
            }

            guard.progress("saving", number, total);
            let bookmark = if number == total {
                (last.0.clone(), last.3)
            } else {
                let tail = &chunk[chunk.len() - 1];
                (tail.id.clone(), tail.created_at)
            };
            let mutations = edits.into_iter().map(|e| e.mutation).collect();
            commit(
                state,
                bot,
                Some((&bookmark.0, bookmark.1)),
                mutations,
                number == total,
                true,
                guard,
            )?;
            committed_any = true;
        }
        Ok(true)
    }
    .await;
    match loop_result {
        Ok(true) => {
            run_clean_up_and_backstop(state, bot, &model, (&recent, &said), total, guard).await?;
            Ok(())
        }
        Ok(false) => {
            if committed_any {
                enforce_budget_backstop(state, bot, guard)?;
            }
            Ok(())
        }
        Err(error) => {
            if committed_any
                && let Err(backstop_err) = enforce_budget_backstop(state, bot, guard)
            {
                tracing::warn!(
                    bot_id = %bot.id,
                    error = %backstop_err,
                    "bot context budget backstop failed after chunk error"
                );
            }
            Err(error)
        }
    }
}

/// Run mechanical `budget_archive()` as a hard safety net if still over `BUDGET_CHARS`.
fn enforce_budget_backstop(
    state: &AppState,
    bot: &BotRecord,
    guard: &mut RunGuard,
) -> Result<(), ServerError> {
    let chars = crate::bot_context::render(&state.db.context_items(&bot.id)?)
        .chars()
        .count();
    if chars > crate::bot_context::BUDGET_CHARS {
        let meta = WriteMeta {
            actor: "bot",
            trigger: guard.trigger,
            bookmark: None,
            completes_build: false,
            skip_budget_archive: false,
            note: false,
            undoes: None,
        };
        let written = state.db.context_write(&bot.id, meta, |_| Ok(Vec::new()))?;
        guard.count(&written.applied);
    }
    Ok(())
}

/// Run LLM clean-up (with one follow-up pass if pass 1 reduced the page and
/// it is still over `BUDGET_CHARS`), then invoke mechanical `budget_archive()`
/// only as a final safety net.
async fn run_clean_up_and_backstop(
    state: &AppState,
    bot: &BotRecord,
    model: &str,
    (recent, said): (&[extract::Source], &dates::SaidTimes),
    chunks: usize,
    guard: &mut RunGuard,
) -> Result<(), ServerError> {
    // The page is saved; a failed clean-up only waits for the next update.
    match clean_up(state, bot, model, (recent, said), chunks, guard).await {
        Ok(reduced) => {
            if reduced {
                let chars = crate::bot_context::render(&state.db.context_items(&bot.id)?)
                    .chars()
                    .count();
                if chars > crate::bot_context::BUDGET_CHARS
                    && let Err(error) =
                        clean_up(state, bot, model, (recent, said), chunks, guard).await
                {
                    tracing::warn!(
                        bot_id = %bot.id,
                        %error,
                        "bot context follow-up clean-up failed"
                    );
                }
            }
        }
        Err(error) => {
            tracing::warn!(bot_id = %bot.id, %error, "bot context clean-up failed");
        }
    }
    enforce_budget_backstop(state, bot, guard)
}

/// Look over the whole page and take off what no longer holds or helps.
/// Returns whether the rendered page length strictly decreased.
async fn clean_up(
    state: &AppState,
    bot: &BotRecord,
    model: &str,
    (recent, said): (&[extract::Source], &dates::SaidTimes),
    chunks: usize,
    guard: &mut RunGuard,
) -> Result<bool, ServerError> {
    let items = state.db.context_items(&bot.id)?;
    let before_chars = crate::bot_context::render(&items).chars().count();
    let restored = state.db.context_restored_items(&bot.id)?;
    let now = Utc::now().timestamp_millis();
    let (input, aliases) = review::input(&items, &restored, recent, said, now);
    let enabled = state
        .db
        .get_bot(&bot.id)?
        .is_some_and(|b| b.context_enabled);
    if aliases.is_empty() || !enabled {
        return Ok(false);
    }
    guard.progress("cleaning", chunks, chunks);
    let raw = ask(
        state,
        bot.session_id,
        model,
        (review::REVIEW_PROMPT, REVIEW_IDLE_TIMEOUT),
        &input,
        review::parse_changes,
        |notice| guard.publish_progress("cleaning", chunks, chunks, notice),
    )
    .await?;
    let mut changes = review::validate(&raw, &items, &aliases, &restored, recent, said, now);
    if changes.is_empty() {
        return Ok(false);
    }
    let supported = ask(
        state,
        bot.session_id,
        model,
        (review::REVIEW_VERIFY_PROMPT, REVIEW_IDLE_TIMEOUT),
        &review::verify_input(&changes, recent, before_chars),
        extract::parse_supported,
        |notice| guard.publish_progress("cleaning", chunks, chunks, notice),
    )
    .await?;
    let mut n = 0;
    changes.retain(|_| {
        n += 1;
        supported.contains(&n)
    });
    let changes = review::cap(changes, aliases.len(), before_chars);
    let meta = WriteMeta {
        actor: "bot",
        trigger: guard.trigger,
        bookmark: None,
        completes_build: false,
        skip_budget_archive: true,
        note: false,
        undoes: None,
    };
    let written = state.db.context_write(&bot.id, meta, |current| {
        // What the user touched while the model was thinking stays.
        Ok(changes
            .into_iter()
            .filter(|c| {
                c.relies_on.iter().all(|i| current.contains(i))
                    && c.mutations
                        .iter()
                        .all(|m| m.before.as_ref().is_some_and(|i| current.contains(i)))
            })
            .flat_map(|c| c.mutations)
            .collect())
    })?;
    guard.count(&written.applied);
    let after_chars = crate::bot_context::render(&state.db.context_items(&bot.id)?)
        .chars()
        .count();
    Ok(after_chars < before_chars)
}

fn commit(
    state: &AppState,
    bot: &BotRecord,
    bookmark: Option<(&str, i64)>,
    mutations: Vec<crate::bot_context::Mutation>,
    completes_build: bool,
    skip_budget_archive: bool,
    guard: &mut RunGuard,
) -> Result<(), ServerError> {
    let meta = WriteMeta {
        actor: "bot",
        trigger: guard.trigger,
        bookmark,
        completes_build,
        skip_budget_archive,
        note: false,
        undoes: None,
    };
    let written = state.db.context_write(&bot.id, meta, |current| {
        // Items the user pinned or removed while the model was thinking stay
        // as the user left them.
        Ok(mutations
            .into_iter()
            .filter(|m| match &m.before {
                None => true,
                Some(before) => current.contains(before),
            })
            .collect())
    })?;
    guard.count(&written.applied);
    Ok(())
}

/// One narrow model request, asked once more when the reply does not parse.
/// A request whose transport retries are used up is not asked again.
/// `on_notice` gets each wait, then [`Notice::Working`] once it is over.
async fn ask<T>(
    state: &AppState,
    session_id: SessionId,
    model: &str,
    (system, idle): (&str, Duration),
    input: &str,
    parse: impl Fn(&str) -> Option<T>,
    mut on_notice: impl FnMut(Notice) + Send,
) -> Result<T, ServerError> {
    for attempt in 0..2 {
        let input = if attempt == 0 {
            input.to_string()
        } else {
            format!(
                "{input}\n\nYour previous reply was not valid JSON. Reply with the JSON object only."
            )
        };
        let reply = complete(
            state,
            session_id,
            model,
            system,
            input,
            idle,
            &mut on_notice,
        )
        .await?;
        if let Some(parsed) = parse(&reply) {
            return Ok(parsed);
        }
    }
    Err(ServerError::BadRequest(
        "context model returned invalid JSON twice".into(),
    ))
}

async fn complete(
    state: &AppState,
    session_id: SessionId,
    model: &str,
    system: &str,
    input: String,
    idle: Duration,
    on_notice: &mut (impl FnMut(Notice) + Send),
) -> Result<String, ServerError> {
    let messages = vec![
        Message::system(session_id, system),
        Message::user(session_id, input),
    ];
    let call = utility_model::utility_call(state, model, messages)?
        .output_limit(utility_model::base_model_id(state, model))
        .idle_timeout(idle)
        .attempt_timeout(CALL_TIMEOUT);
    let mut waiting = false;
    let reply = call
        .run(|event| match event {
            UtilityEvent::Retrying(notice) => {
                waiting = true;
                on_notice(Notice::Retry(ModelRetry {
                    attempt: notice.attempt,
                    max_retries: notice.max_retries,
                    retry_in_seconds: notice.retry_in_seconds,
                    error: notice.error.clone(),
                }));
            }
            UtilityEvent::Queued => {
                waiting = false;
                on_notice(Notice::Queued);
            }
            UtilityEvent::Dequeued => on_notice(Notice::Working),
            _ if waiting => {
                waiting = false;
                on_notice(Notice::Working);
            }
            _ => {}
        })
        .await
        .map_err(|error| utility_model::failure("context model", error))?;
    if reply.truncated {
        return Err(ServerError::UtilityModel(
            "context model error: reply was truncated".into(),
        ));
    }
    Ok(reply.message.content)
}
