//! How Bot Context reaches the bot: the snapshot frozen on a checkpoint and
//! one-time notes about changes made outside the chat. Text already sent is
//! never altered, and with the feature off nothing here adds a byte.

use mahcode_core::{Message, MessageId, Role, SessionId};

use crate::AppState;
use crate::bot_context::note_block;
use crate::db_bots::{BotCheckpointRecord, BotRecord};

fn enabled_bot(state: &AppState, session_id: &SessionId) -> Option<BotRecord> {
    state
        .db
        .get_bot_by_session_id(session_id)
        .ok()
        .flatten()
        .filter(|bot| bot.context_enabled)
}

/// The `<bot-context>` block that precedes this checkpoint's history.
pub(crate) fn checkpoint_block(state: &AppState, cp: &BotCheckpointRecord) -> Option<String> {
    enabled_bot(state, &cp.session_id)?;
    state.db.checkpoint_context_snapshot(&cp.id).ok().flatten()
}

/// Put `block` in front of `text`, separated by a blank line.
pub(crate) fn prefixed(block: Option<String>, text: String) -> String {
    match block {
        Some(block) => format!("{block}\n\n{text}"),
        None => text,
    }
}

/// Re-attach delivered notes to the messages that carried them, so the native
/// history prefix is byte-stable across turns.
pub(crate) fn apply_delivered_notes(
    state: &AppState,
    session_id: SessionId,
    history: &mut [Message],
) {
    let Some(bot) = enabled_bot(state, &session_id) else {
        return;
    };
    let Ok(notes) = state.db.context_delivered_notes(&bot.id) else {
        return;
    };
    for message in history.iter_mut().filter(|m| m.role == Role::User) {
        let id = message.id.to_string();
        let lines: Vec<String> = notes
            .iter()
            .filter(|(message_id, _)| *message_id == id)
            .map(|(_, line)| line.clone())
            .collect();
        if !lines.is_empty() {
            message.content = format!("{}\n\n{}", note_block(&lines), message.content);
        }
    }
}

/// A note travelling with the current turn, not yet known to be delivered.
pub(crate) struct PendingNote {
    session_id: SessionId,
    anchor: MessageId,
    seqs: Vec<i64>,
    pub text: String,
}

/// The pending note for the turn whose user message is `anchor`.
pub(crate) fn pending_note(
    state: &AppState,
    session_id: SessionId,
    anchor: Option<MessageId>,
) -> Option<PendingNote> {
    let anchor = anchor?;
    let bot = enabled_bot(state, &session_id)?;
    let notes = state.db.context_pending_notes(&bot.id).ok()?;
    if notes.is_empty() {
        return None;
    }
    let (seqs, lines): (Vec<i64>, Vec<String>) = notes.into_iter().unzip();
    Some(PendingNote {
        session_id,
        anchor,
        seqs,
        text: note_block(&lines),
    })
}

/// Native turns: prefix the first new input with the pending note.
pub(crate) fn attach_to_inputs(
    state: &AppState,
    session_id: SessionId,
    anchor: Option<MessageId>,
    inputs: &mut [String],
) -> Option<PendingNote> {
    let first = inputs.first_mut()?;
    let note = pending_note(state, session_id, anchor)?;
    *first = format!("{}\n\n{first}", note.text);
    Some(note)
}

/// External engines: put the note right before the user's prompt in the text
/// written to the engine's stdin.
pub(crate) fn attach_to_external_prompt(
    state: &AppState,
    session_id: SessionId,
    user_prompt: &str,
    prompt: &mut String,
) -> Option<PendingNote> {
    let anchor = state
        .db
        .list_messages(&session_id)
        .ok()?
        .iter()
        .rev()
        .find(|m| m.role == Role::User)
        .map(|m| m.id);
    let note = pending_note(state, session_id, anchor)?;
    let at = if prompt.ends_with(user_prompt) {
        prompt.len() - user_prompt.len()
    } else {
        0
    };
    prompt.insert_str(at, &format!("{}\n\n", note.text));
    Some(note)
}

/// Mark the note delivered when the turn really carried it: it succeeded, or
/// the model answered before it ended. Otherwise it goes with the next turn.
pub(crate) fn settle(state: &AppState, note: Option<PendingNote>, succeeded: bool) {
    let Some(note) = note else { return };
    let answered = || {
        state
            .db
            .list_messages(&note.session_id)
            .is_ok_and(|messages| {
                messages
                    .iter()
                    .skip_while(|m| m.id != note.anchor)
                    .any(|m| m.role == Role::Assistant)
            })
    };
    if (succeeded || answered())
        && let Err(error) = state
            .db
            .context_mark_delivered(&note.seqs, &note.anchor.to_string())
    {
        tracing::warn!(%error, session_id = %note.session_id, "failed to mark bot context note delivered");
    }
}
