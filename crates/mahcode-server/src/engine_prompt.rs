//! The mahcode identity note handed to external engine CLIs.
//!
//! External engines (Claude Code, Antigravity) carry their own system prompts
//! and tools, so mahcode's manager prompt must never reach them. But an engine
//! launched from mahcode should know it runs inside a mahcode session: these
//! small, byte-stable notes tell it that without conflicting with the engine's
//! own prompt.
//!
//! Prompts are never persisted into mahcode history — they only travel to the
//! engine (a launch flag or the text written to its stdin). The wording must
//! stay byte-identical between launches so Claude Code's prompt cache keeps
//! hitting: no timestamps or anything launch-dependent.

use mahcode_core::SessionId;

use crate::routes::strip_model_effort_suffix;

/// Static line appended to [`engine_identity_note`] when long-term memory is
/// exposed to agents (`ReflectionSettings.expose_to_agents == true`).
pub const MEMORY_IDENTITY_NOTE: &str = "mahcode keeps long-term memory about this user and their projects: call the local-mahcode memory_search tool with a few keywords before starting a non-trivial task or picking conventions, and memory_remember when the user states a lasting preference.\n";

/// Byte-stable identity note for an engine running inside mahcode.
///
/// `engine_display` is the engine's human name ([`ExternalEngineKind::
/// display_name`](crate::dispatch_external::ExternalEngineKind::display_name)).
/// `model` is the human label (`catalog name (id)`, falling back to the bare
/// id with any effort suffix stripped); `None` omits the model line entirely,
/// which Antigravity needs because its first message would bake the value in.
/// `memory_enabled` appends [`MEMORY_IDENTITY_NOTE`] when true.
pub fn engine_identity_note(
    engine_display: &str,
    session_id: SessionId,
    model: Option<&str>,
    memory_enabled: bool,
) -> String {
    let mut note = format!(
        "You are running inside a mahcode session through the {engine_display} CLI.\n\
         mahcode is the client: it relays your messages and shows your output to the user on desktop, web and phone.\n\
         mahcode session id: {session_id} (this is the mahcode session id, not your own conversation id).\n"
    );
    if let Some(model) = model {
        note.push_str(&format!("Model: {model}\n"));
    }
    note.push_str(
        "mahcode exposes an MCP server (local-mahcode) you can use to create, inspect and message mahcode sessions.\n",
    );
    note.push_str(&format!(
        "When you create mahcode sessions with local-mahcode create_session, pass parent_session_id: {session_id} so they are grouped under this session in the user's overview instead of cluttering the session list.\n"
    ));
    if memory_enabled {
        note.push_str(MEMORY_IDENTITY_NOTE);
    }
    note.push_str(mahcode_agent::system_prompts::TEMP_FILES_NOTE);
    note.push_str(mahcode_agent::system_prompts::IMAGE_DISPLAY_NOTE);
    note
}

/// Byte-stable note announcing a mid-conversation model change for an engine
/// that cannot receive launch flags (`agy`), written into the first stdin
/// prompt after a resume whose model differs from the last one it ran with.
pub fn model_change_note(model: &str) -> String {
    format!("[mahcode: the model for this session is now {model}]")
}

/// Human model label for identity notes: the catalog display name and the
/// stable id, e.g. `Opus (claude-code/opus)`; the bare id with any effort
/// suffix stripped when the catalog has no display name.
pub fn model_display_label(
    state: &crate::AppState,
    model_id: &str,
) -> String {
    let base_id = strip_model_effort_suffix(model_id);
    let display = state
        .discovered_model(model_id)
        .or_else(|| state.discovered_model(base_id))
        .map(|model| model.name)
        .or_else(|| {
            state
                .models
                .get(model_id)
                .or_else(|| state.models.get(base_id))
                .and_then(|model| model.name.clone())
        });
    match display {
        Some(name) => format!("{name} ({base_id})"),
        None => base_id.to_string(),
    }
}

#[cfg(test)]
#[path = "engine_prompt_tests.rs"]
mod engine_prompt_tests;
