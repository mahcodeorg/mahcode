//! What an external engine reads first on a turn: the carried conversation for
//! a new one, or what it missed for a resumed one.

use chrono::{DateTime, Utc};
use mahcode_core::SessionId;

use crate::AppState;
use crate::db::SessionRecord;
use crate::dispatch_external::ExternalEngineKind;
use crate::engine_prompt::{BotPromptContext, bot_prompt_context, engine_identity_note_with_bot};
use crate::engine_switch::{SwitchPlan, carry_budget, estimate_tokens};

/// The turn a first prompt is composed for.
pub(crate) struct Turn<'a> {
    /// The session as it was before this turn.
    pub session: &'a SessionRecord,
    pub engine: ExternalEngineKind,
    pub user_prompt: &'a str,
    pub model: Option<&'a str>,
    pub model_label: Option<String>,
    pub bot: Option<&'a BotPromptContext>,
    pub switch: SwitchPlan,
    /// A conversation could not be resumed: the bot was locked or unlocked.
    pub left_behind: bool,
}

pub(crate) struct FirstPrompt {
    pub prompt: String,
    /// The compaction whose seed this prompt carries.
    pub seed_checkpoint: Option<String>,
    /// A resumed conversation was told that its bot changed.
    pub charter_changed: bool,
}

/// What a new conversation receives.
pub(crate) struct FirstMessageResult {
    pub prompt: String,
    pub carried: usize,
    pub omitted: usize,
    pub has_prior_context: bool,
}

/// The carried conversation, within `budget` tokens, and the user's message.
/// With `fresh`, only the message.
pub(crate) fn first_message_with_note(
    state: &AppState,
    session_id: SessionId,
    engine: ExternalEngineKind,
    user_prompt: &str,
    fresh: bool,
    budget: usize,
) -> FirstMessageResult {
    let context = (!fresh)
        .then(|| crate::engine_migration::portable_context(state, session_id, user_prompt, budget))
        .flatten();
    let body = match &context {
        Some(ctx) => format!("{}\n\nUser: {user_prompt}", ctx.text),
        None => user_prompt.to_string(),
    };
    let prompt = with_identity_note(state, session_id, engine, &body, bot_prompt_context(state, session_id).as_ref());
    FirstMessageResult {
        prompt,
        carried: context.as_ref().map_or(0, |ctx| ctx.included),
        omitted: context.as_ref().map_or(0, |ctx| ctx.omitted),
        has_prior_context: context.is_some()
            || (fresh && state.db.session_has_messages(&session_id).unwrap_or(false)),
    }
}

pub(crate) fn new_conversation(state: &AppState, turn: Turn<'_>) -> FirstPrompt {
    let session_id = turn.session.id;
    let from = turn.session.last_engine.as_deref();
    let switched = from.is_some_and(|from| from != turn.engine.key());
    let budget = turn.model.map_or(crate::engine_switch::SWITCH_ASK_TOKENS, |model| carry_budget(state, model));
    let seed = (!turn.switch.fresh)
        .then(|| crate::bot_compactor::build_external_checkpoint_seed(state, session_id, turn.user_prompt))
        .flatten()
        // A switch hands over no more than its budget.
        .filter(|(_, seed)| !(switched || turn.left_behind) || estimate_tokens(seed) <= budget);
    let (prompt, seed_checkpoint, carried, omitted, has_prior) = match seed {
        Some((id, block)) => {
            let body = format!("{block}\n\n{}", turn.user_prompt);
            let prompt = with_identity_note(state, session_id, turn.engine, &body, turn.bot);
            let carried = crate::engine_migration::portable_context(state, session_id, turn.user_prompt, budget)
                .map_or(0, |ctx| ctx.included);
            (prompt, Some(id), carried, 0, true)
        }
        None => {
            let first = first_message_with_note(
                state,
                session_id,
                turn.engine,
                turn.user_prompt,
                turn.switch.fresh,
                budget,
            );
            (first.prompt, None, first.carried, first.omitted, first.has_prior_context)
        }
    };
    announce(state, &turn, carried, omitted, has_prior);
    FirstPrompt { prompt, seed_checkpoint, charter_changed: false }
}

/// Messages exchanged while another model was active come first, then any
/// model-change and bot-instruction markers, then the prompt.
pub(crate) fn resumed_conversation(
    state: &AppState,
    turn: Turn<'_>,
    synced_at: Option<DateTime<Utc>>,
) -> FirstPrompt {
    let session_id = turn.session.id;
    let budget = turn.model.map_or(crate::engine_switch::SWITCH_ASK_TOKENS, |model| carry_budget(state, model));
    let catch_up = (!turn.switch.fresh)
        .then(|| {
            crate::engine_catch_up::resume_catch_up(state, session_id, synced_at, turn.user_prompt, budget)
        })
        .flatten();
    let mut prefixes = Vec::new();
    if let Some(marker) = crate::external_turn::resume_model_catch_up(state, session_id, turn.engine, turn.model) {
        prefixes.push(marker);
    }
    let mut charter_changed = false;
    if let Some(marker) = crate::external_turn::resume_bot_catch_up(state, session_id, turn.engine, turn.bot) {
        charter_changed = true;
        prefixes.push(marker);
    }
    let prompt = if prefixes.is_empty() {
        turn.user_prompt.to_string()
    } else {
        format!("{}\n\n{}", prefixes.join("\n"), turn.user_prompt)
    };
    let (carried, omitted) = catch_up.as_ref().map_or((0, 0), |c| (c.included, c.omitted));
    announce(state, &turn, carried, omitted, catch_up.is_some() || turn.switch.fresh);
    let missed = catch_up.map(|c| c.text).unwrap_or_default();
    FirstPrompt {
        prompt: format!("{missed}{prompt}"),
        seed_checkpoint: None,
        charter_changed,
    }
}

/// Note a switch in the transcript. The target engine is recorded at once, so a
/// message sent while this turn starts is not asked about the switch again.
fn announce(state: &AppState, turn: &Turn<'_>, carried: usize, omitted: usize, has_prior: bool) {
    let session_id = turn.session.id;
    if turn.left_behind {
        crate::engine_switch::forget_choice(state, session_id);
    }
    let Some(notice) = crate::engine_migration::migration_notice(
        turn.session.last_engine.as_deref(),
        turn.engine.key(),
        turn.model_label.clone(),
        carried,
        omitted,
        has_prior,
        turn.switch.clone(),
    ) else {
        return;
    };
    crate::engine_migration::emit_migration_card(state, session_id, &notice);
    crate::engine_migration::record_last_engine(state, session_id, turn.engine.key());
}

fn with_identity_note(
    state: &AppState,
    session_id: SessionId,
    engine: ExternalEngineKind,
    body: &str,
    bot: Option<&BotPromptContext>,
) -> String {
    if !crate::external_turn::identity_note_in_stdin(engine) {
        return body.to_string();
    }
    let memory_enabled =
        crate::memory_settings::ReflectionSettings::load(&state.db).expose_to_agents;
    let mut composed = engine_identity_note_with_bot(engine, session_id, None, memory_enabled, bot);
    composed.push_str("\n\n---\n\n");
    composed.push_str(body);
    composed
}
