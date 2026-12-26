//! Moving a chat to a model that runs elsewhere (mahcode, Claude Code,
//! Antigravity, Codex).
//!
//! One measurement ([`assess`]) answers both the preview a client asks before
//! sending and the turn itself, so every client behaves the same. Below
//! [`SWITCH_ASK_TOKENS`] the new model receives everything and nobody is asked.
//! At or above it, the person's one-time choice applies; without one (Telegram,
//! schedules, other sessions) the earlier conversation is summarized when a
//! model is available. Summarizing is a compaction: the transcript stays, and
//! messages sent meanwhile wait in the daemon.

use mahcode_core::{Message, MessageId, MigrationStrategy, Role, SessionId, SystemEvent};

use crate::AppState;
use crate::db::{EngineBinding, SessionRecord};
use crate::dispatch_external::{ExternalEngineKind, detect_external_engine};
use crate::ws_outbox::WsOutbox;

/// What a new model may receive without anyone being asked, in estimated tokens.
pub(crate) const SWITCH_ASK_TOKENS: usize = 50_000;

/// Shown while the earlier conversation is being summarized.
const SUMMARIZING_HEADLINE: &str = "Summarizing the earlier conversation…";

/// The engine key of mahcode's own runner.
const NATIVE: &str = "native";

/// A rough token count that does not undercount other scripts: four ASCII
/// characters, two two-byte characters (Cyrillic, Greek), or one wider
/// character (Chinese, Japanese) per token.
pub(crate) fn estimate_tokens(text: &str) -> usize {
    let quarters: usize = text
        .chars()
        .map(|c| match c.len_utf8() {
            1 => 1,
            2 => 2,
            _ => 4,
        })
        .sum();
    quarters.div_ceil(4)
}

/// The part of `model`'s context window a carried conversation may fill; the
/// rest is for instructions, tools and the reply.
fn window_room(state: &AppState, model: &str) -> usize {
    let (base, _) = crate::dispatch_provider::parse_model_and_effort(model);
    state
        .model_context_window(model)
        .or_else(|| state.model_context_window(&base))
        .map_or(usize::MAX, |window| window.saturating_mul(3) / 5)
}

/// What may be carried to `model` without asking, and at most with "as is".
pub(crate) fn carry_budget(state: &AppState, model: &str) -> usize {
    window_room(state, model).min(SWITCH_ASK_TOKENS)
}

/// `agy` keeps this many bytes of one stdin message and drops the rest from the
/// end, the person's own words with it.
pub(crate) const ANTIGRAVITY_MESSAGE_BYTES: usize = 192_000;
/// Room for the headings and separators around the carried messages.
const FRAMING_BYTES: usize = 4_000;

/// [`carry_budget`] for a CLI turn: what `engine` reads whole, next to the
/// instructions and the `prompt_bytes` of the message itself.
pub(crate) fn external_budget(
    state: &AppState,
    session_id: SessionId,
    engine: ExternalEngineKind,
    model: Option<&str>,
    prompt_bytes: usize,
) -> usize {
    let budget = model.map_or(SWITCH_ASK_TOKENS, |model| carry_budget(state, model));
    if engine != ExternalEngineKind::Antigravity {
        return budget;
    }
    let bot = crate::engine_prompt::bot_prompt_context(state, session_id);
    let note = crate::engine_first_message::with_identity_note(state, session_id, engine, "", bot.as_ref());
    let used = note.len() + prompt_bytes + FRAMING_BYTES;
    // A token is never estimated at less than a quarter of its bytes.
    budget.min(ANTIGRAVITY_MESSAGE_BYTES.saturating_sub(used) / 4)
}

/// The engine key a turn with `model` runs on.
pub(crate) fn engine_key(session: &SessionRecord, model: Option<&str>) -> &'static str {
    detect_external_engine(model, &session.agent, session.selected_model.as_deref())
        .map_or(NATIVE, |engine| engine.key())
}

/// The conversation `engine` may resume for this session, and whether one had
/// to be left behind (locking or unlocking a bot does that).
pub(crate) fn resumable_binding(
    state: &AppState,
    session_id: SessionId,
    engine: ExternalEngineKind,
) -> (Option<EngineBinding>, bool) {
    let locked = crate::personal::policy_for(&state.db, session_id).is_some_and(|p| p.locked());
    let found = state.db.engine_binding(&session_id, engine.key()).ok().flatten();
    let had_conversation = found.is_some();
    let binding = found.filter(|b| {
        crate::personal::engine_home::Home::current(session_id)
            .may_resume(engine, locked, &b.conversation_id)
    });
    let left_behind = had_conversation && binding.is_none();
    (binding, left_behind)
}

/// What a switch would hand over.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Assessment {
    pub from_key: String,
    pub to_key: &'static str,
    /// Estimated tokens the new model would receive with nothing left out.
    pub tokens: usize,
    /// The most it receives without summarizing.
    pub budget: usize,
    /// Messages it would receive with nothing left out.
    pub messages: usize,
    /// Of those, how many "as is" hands over.
    pub carried: usize,
    /// And how many it leaves out.
    pub omitted: usize,
}

impl Assessment {
    /// Whether the person has to choose.
    pub(crate) fn too_large(&self) -> bool {
        self.tokens >= self.budget
    }
}

/// Measure the switch of `session` to `model`; `None` when the turn does not
/// switch, or there is nothing to hand over. `prompt` is the message being sent,
/// when it is already in the transcript.
pub(crate) fn assess(
    state: &AppState,
    session: &SessionRecord,
    model: &str,
    prompt: &str,
    prompt_bytes: usize,
) -> Option<Assessment> {
    let from_key = session.last_engine.clone()?;
    let to_key = engine_key(session, Some(model));
    let engine = detect_external_engine(Some(model), &session.agent, None);
    let (binding, left_behind) = engine
        .map(|engine| resumable_binding(state, session.id, engine))
        .unwrap_or_default();
    if from_key == to_key && !left_behind {
        return None;
    }
    let budget = match engine {
        Some(engine) => external_budget(state, session.id, engine, Some(model), prompt_bytes),
        None => carry_budget(state, model),
    };
    let (tokens, messages, carried) = match (engine, binding) {
        (None, _) => measure_native(state, session.id, model),
        (Some(_), Some(binding)) => {
            let measure = |max| {
                crate::engine_catch_up::resume_catch_up(state, session.id, binding.synced_at, prompt, max)
            };
            let all = measure(usize::MAX)?;
            let fitted = measure(budget)?;
            (estimate_tokens(&all.text), all.included, fitted.included)
        }
        (Some(_), None) => {
            let measure = |max| crate::engine_migration::portable_context(state, session.id, prompt, max);
            let all = measure(usize::MAX)?;
            // A compacted chat that has not reached an engine yet goes as its seed.
            let seed = crate::bot_compactor::build_external_checkpoint_seed(state, session.id, prompt);
            let tokens = seed.map_or_else(|| estimate_tokens(&all.text), |(_, seed)| estimate_tokens(&seed));
            let carried = if tokens < budget { all.included } else { measure(budget)?.included };
            (tokens, all.included, carried)
        }
    };
    (messages > 0).then_some(Assessment {
        from_key,
        to_key,
        tokens,
        budget,
        messages,
        carried,
        omitted: messages - carried,
    })
}

/// `(tokens, messages, messages that fit the window)` of a native hand-over,
/// which sends the history itself, tool calls and results included.
fn measure_native(state: &AppState, session_id: SessionId, model: &str) -> (usize, usize, usize) {
    let history = crate::dispatch::load_session_history(&state.db, &session_id).unwrap_or_default();
    let mut history = crate::bot_compactor::apply_bot_checkpoint_to_native_history(state, session_id, history);
    mahcode_agent::context::ContextAssembler::bound_tool_history(&mut history);
    let tokens = history.iter().map(message_tokens).sum();
    let (lead, start) = fitting_tail(&history, window_room(state, model));
    (tokens, history.len() - lead, history.len() - start)
}

/// `(leading system messages, where the newest run that fits `room` starts)`.
/// The run begins with a user message, so no tool result loses its call.
fn fitting_tail(history: &[Message], room: usize) -> (usize, usize) {
    let lead = history.iter().take_while(|m| m.role == Role::System).count();
    let mut used: usize = history[..lead].iter().map(message_tokens).sum();
    let mut start = history.len();
    while start > lead {
        used = used.saturating_add(message_tokens(&history[start - 1]));
        if used > room {
            break;
        }
        start -= 1;
    }
    if start > lead {
        start += history[start..].iter().take_while(|m| m.role != Role::User).count();
    }
    (lead, start)
}

fn cut_key(session_id: SessionId) -> String {
    format!("switch_cut:{session_id}")
}

/// Keep from `model` what does not fit it: its requests start at the oldest
/// turn that does. The chat itself is untouched. Returns how many were left out.
fn leave_out_older(state: &AppState, session_id: SessionId, model: &str) -> usize {
    let history = crate::dispatch::load_session_history(&state.db, &session_id).unwrap_or_default();
    let history = crate::bot_compactor::apply_bot_checkpoint_to_native_history(state, session_id, history);
    let (lead, start) = fitting_tail(&history, window_room(state, model));
    if start == lead {
        return 0;
    }
    // With nothing old that fits, the cut sits after the last message.
    let last_left_out = history[start - 1].id;
    let base = crate::dispatch_provider::parse_model_and_effort(model).0;
    if let Err(error) = state.db.set_preference(&cut_key(session_id), &format!("{last_left_out} {base}")) {
        tracing::warn!(%session_id, %error, "failed to record the left-out messages");
        return 0;
    }
    start - lead
}

/// `history` as `model` receives it after [`leave_out_older`]. Another model
/// gets everything, and so does this one once a summary has replaced the cut.
pub(crate) fn without_left_out(
    state: &AppState,
    session_id: SessionId,
    model: &str,
    mut history: Vec<Message>,
) -> Vec<Message> {
    let Some(cut) = state.db.get_preference(&cut_key(session_id)).ok().flatten() else {
        return history;
    };
    let base = crate::dispatch_provider::parse_model_and_effort(model).0;
    let Some(id) = cut.split_once(' ').and_then(|(id, of)| (of == base).then_some(id)) else {
        return history;
    };
    let lead = history.iter().take_while(|m| m.role == Role::System).count();
    let Some(at) = history.iter().position(|m| m.id.to_string() == id).filter(|at| *at >= lead) else {
        return history;
    };
    history.splice(
        lead..=at,
        [Message::system(
            session_id,
            "Older messages of this chat were left out when the model was switched.",
        )],
    );
    history
}

fn message_tokens(message: &Message) -> usize {
    let calls: usize = message
        .tool_calls
        .iter()
        .map(|call| estimate_tokens(&call.arguments.to_string()))
        .sum();
    estimate_tokens(&message.content) + calls
}

/// The model a summary is written with: the bot's compaction model, else the
/// utility model from Settings, else the default. `None` when none can.
pub(crate) fn summary_model(state: &AppState, session_id: SessionId) -> Option<String> {
    let bot = state.db.get_bot_by_session_id(&session_id).ok().flatten();
    crate::bot_compactor::resolve_compactor_model(
        state,
        bot.as_ref().and_then(|b| b.compactor_model.as_deref()),
        None,
        Some(session_id),
    )
    .ok()
}

fn choice_key(session_id: SessionId) -> String {
    format!("switch_choice:{session_id}")
}

/// Keep the person's choice for the switch to the engine of `session`'s model.
pub(crate) fn remember_choice(
    state: &AppState,
    session: &SessionRecord,
    strategy: MigrationStrategy,
) -> Result<(), crate::ServerError> {
    let value = format!("{}:{}", engine_key(session, None), strategy.as_str());
    state.db.set_preference(&choice_key(session.id), &value)
}

/// The choice waiting for a switch to `to_key`.
pub(crate) fn pending_choice(state: &AppState, session_id: SessionId, to_key: &str) -> Option<MigrationStrategy> {
    let value = state.db.get_preference(&choice_key(session_id)).ok().flatten()?;
    let (key, strategy) = value.split_once(':')?;
    (key == to_key).then(|| strategy.parse().ok()).flatten()
}

/// A choice is used once: by the switch it was made for.
pub(crate) fn forget_choice(state: &AppState, session_id: SessionId) {
    let _ = state.db.delete_preference(&choice_key(session_id));
}

/// How the turn hands the conversation over.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct SwitchPlan {
    /// The person asked for an empty start.
    pub fresh: bool,
    /// Display label of the model that summarized the earlier conversation.
    pub summarized_by: Option<String>,
    /// A summary was tried and failed.
    pub summary_failed: bool,
    /// Messages an API model does not receive; a CLI hand-over counts its own.
    pub left_out: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Action {
    Carry,
    Summarize,
    Fresh,
}

fn decide(assessment: &Assessment, choice: Option<MigrationStrategy>, can_summarize: bool) -> Action {
    if choice == Some(MigrationStrategy::Fresh) {
        return Action::Fresh;
    }
    if !assessment.too_large() || !can_summarize {
        return Action::Carry;
    }
    match choice {
        Some(MigrationStrategy::Summarize) => Action::Summarize,
        // Nobody chose: summarize rather than drop history.
        None if assessment.omitted > 0 => Action::Summarize,
        _ => Action::Carry,
    }
}

/// The incoming messages of the turn being prepared.
pub(crate) struct Incoming<'a> {
    pub messages: &'a mut Vec<(String, Option<MessageId>)>,
    pub model: Option<&'a str>,
    pub ack_tx: &'a mut Option<WsOutbox>,
    pub batch_id: Option<MessageId>,
}

/// Summarize first when this turn's switch calls for it; the messages wait
/// meanwhile. `None` when the person stopped the summary or took the messages
/// back: nothing runs.
///
/// The caller holds the session's turn lock and has not written the messages.
pub(crate) async fn prepare(
    state: &AppState,
    session: &SessionRecord,
    incoming: Incoming<'_>,
) -> Option<SwitchPlan> {
    let session_id = session.id;
    let mut plan = SwitchPlan::default();
    let requested = incoming.model.or(session.selected_model.as_deref());
    let external = detect_external_engine(incoming.model, &session.agent, session.selected_model.as_deref());
    let model = match external {
        Some(_) => requested.map(str::to_string),
        None => crate::dispatch_provider::resolve_configured_model(state, requested).ok(),
    };
    // A turn that cannot run reports that itself.
    let Some(model) = model.or_else(|| external.map(|engine| format!("{}/", engine.key().replace('_', "-"))))
    else {
        return Some(plan);
    };
    let prompt_bytes = incoming.messages.iter().map(|(content, _)| content.len()).sum();
    let Some(assessment) = assess(state, session, &model, "", prompt_bytes) else {
        return Some(plan);
    };
    let choice = pending_choice(state, session_id, assessment.to_key);
    let summarizer = summary_model(state, session_id);
    let native = external.is_none();
    if native {
        // A cut belongs to the switch that made it.
        let _ = state.db.delete_preference(&cut_key(session_id));
    }
    let too_large_for_window = native && assessment.omitted > 0;
    match decide(&assessment, choice, summarizer.is_some()) {
        Action::Carry => {
            if too_large_for_window {
                plan.left_out = leave_out_older(state, session_id, &model);
            }
            return Some(plan);
        }
        Action::Fresh => {
            plan.fresh = true;
            return Some(plan);
        }
        Action::Summarize => {}
    }
    let Some(summarizer) = summarizer else {
        return Some(plan);
    };

    for (_, id) in incoming.messages.iter_mut() {
        id.get_or_insert_with(MessageId::new);
    }
    let held = crate::held_messages::keep(
        state,
        session_id,
        incoming.messages,
        incoming.model,
        incoming.ack_tx.as_ref(),
        incoming.batch_id,
    )
    .is_some();
    if held {
        // The sender has been answered.
        *incoming.ack_tx = None;
    }
    let label = crate::engine_prompt::model_display_label(state, &summarizer);
    let from = crate::engine_migration::engine_display(&assessment.from_key).to_string();
    let to = crate::engine_migration::engine_display(assessment.to_key).to_string();
    let guard = crate::migration_state::MigrationGuard::start(
        state.clone(),
        session_id,
        crate::migration_state::ActiveMigration {
            from,
            from_key: assessment.from_key.clone(),
            to,
            to_key: assessment.to_key.to_string(),
            model: Some(crate::engine_prompt::model_display_label(state, &model)),
            strategy: MigrationStrategy::Summarize.as_str().to_string(),
            summary_model: Some(label.clone()),
            headline: SUMMARIZING_HEADLINE.to_string(),
        },
    );
    let epoch = state.db.turn_epoch(session_id);
    let result = Box::pin(crate::bot_compactor::compact_session_locked(state, session_id, None)).await;
    let stopped = state.db.turn_epoch(session_id) != epoch;
    guard.finish(0, 0, "direct");
    // A message removed (or taken back to edit) while it waited is not sent.
    if held && !stopped {
        match state.db.held_messages(session_id) {
            Ok(waiting) => incoming.messages.retain(|(_, id)| waiting.iter().any(|m| Some(m.id) == *id)),
            Err(error) => tracing::warn!(%session_id, %error, "failed to read waiting messages"),
        }
    }
    if stopped || incoming.messages.is_empty() {
        forget_choice(state, session_id);
        let status = mahcode_core::SessionStatus::Idle;
        let _ = state
            .db
            .finish_session_run_preserving_read(&session_id, status, "cancelled");
        let _ = state.event_bus.publish(SystemEvent::SessionStatusChanged { session_id, status });
        crate::bot_compactor::publish_session_read_changed(state, session_id);
        return None;
    }
    match result {
        // Too few turns to summarize: carry what fits.
        Ok(outcome) if outcome.noop => {
            if too_large_for_window {
                plan.left_out = leave_out_older(state, session_id, &model);
            }
        }
        Ok(_) => plan.summarized_by = Some(label),
        Err(error) => {
            tracing::warn!(%session_id, %error, "summary for a model switch failed; carrying what fits");
            plan.summary_failed = true;
            if too_large_for_window {
                plan.left_out = leave_out_older(state, session_id, &model);
            }
        }
    }
    Some(plan)
}

#[cfg(test)]
#[path = "engine_switch_tests.rs"]
mod tests;
