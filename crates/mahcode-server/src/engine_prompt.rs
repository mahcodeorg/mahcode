//! The mahcode identity note handed to external engine CLIs.
//!
//! External engines (Claude Code, Codex, Antigravity) carry their own system
//! prompts and tools, so mahcode's manager prompt must never reach them. But an
//! engine launched from mahcode should know it runs inside a mahcode session:
//! these small, byte-stable notes tell it that without conflicting with the
//! engine's own prompt.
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

/// Project bot metadata injected as a concise, byte-stable note into bot
/// sessions across native and external CLI engines.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BotPromptContext {
    pub bot_id: String,
    pub name: String,
    pub project_id: String,
    pub project_name: String,
    pub instructions: String,
}

/// Resolve [`BotPromptContext`] if `session_id` is the backing session of a
/// Project Bot.
pub fn bot_prompt_context(
    state: &crate::AppState,
    session_id: SessionId,
) -> Option<BotPromptContext> {
    let bot = state.db.get_bot_by_session_id(&session_id).ok()??;
    let project_name = state
        .db
        .get_project_by_id(&bot.project_id)
        .ok()
        .flatten()
        .map(|project| project.name)
        .unwrap_or_else(|| bot.project_id.clone());
    Some(BotPromptContext {
        bot_id: bot.id,
        name: bot.name,
        project_id: bot.project_id,
        project_name,
        instructions: bot.instructions,
    })
}

/// Where a Project Bot prompt note is being injected.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BotPromptTarget {
    /// Native mahcode agent runner.
    Native,
    /// External engine CLI (Claude Code, Codex, Antigravity) using `local-mahcode` MCP.
    External,
}

/// Concise, byte-stable identity note for a persistent Project Bot on the
/// native runner. Omits the `Purpose:` line when `instructions` is empty or
/// whitespace.
pub fn format_bot_prompt_note(bot: &BotPromptContext, session_id: SessionId) -> String {
    format_bot_prompt_note_for(bot, session_id, BotPromptTarget::Native)
}

/// Shared, concise, byte-stable charter for a persistent Project Bot across
/// native and external CLI engines. External engines get one extra line
/// asking them to verify the `local-mahcode` MCP server is available.
pub fn format_bot_prompt_note_for(
    bot: &BotPromptContext,
    session_id: SessionId,
    target: BotPromptTarget,
) -> String {
    let mut note = format!(
        "You are \"{}\", a persistent Project Bot in mahcode (bot_id: {}, project: {}, project_id: {}).\n",
        bot.name, bot.bot_id, bot.project_name, bot.project_id
    );
    let instructions = bot.instructions.trim();
    if !instructions.is_empty() {
        note.push_str(&format!("Purpose: {instructions}\n"));
    }
    note.push_str(&format!(
        "Role: You are a manager bot, not a coder. Do not edit code or do repo implementation work directly — delegate coding and repo work to worker sessions.\n\
         How you operate:\n\
         - Delegate via `local-mahcode` `create_session` (pass `parent_session_id: {session_id}`, `workspace: \"new\"` for isolated worktree edits, `hidden: false` to show or `hidden: true` to hide, and `ttl_seconds: 86400` by default).\n\
         - Inspect work with `list_workspaces`, `list_projects`, and `search_sessions`; workers send automatic wake-up notifications when finished or blocked, so avoid blocking polls.\n\
         - Manage your own pings (`target_bot_id: {}`), settings/compaction (`bot_get`, `bot_update`, `bot_compact`), and durable notes (`memory_search` / `memory_remember`).\n",
        bot.bot_id
    ));
    if target == BotPromptTarget::External {
        note.push_str(
            "- Verify `local-mahcode` MCP is available and working; if it isn't, say so plainly instead of trying to bypass it or coding directly.\n",
        );
    }
    note
}

/// One-time catch-up line prepended to the first resumed stdin message of a
/// stdin-note external engine when a bot's name or instructions changed.
pub fn bot_instructions_catch_up_note(bot: &BotPromptContext) -> String {
    let instructions = bot.instructions.trim();
    if instructions.is_empty() {
        format!(
            "[mahcode: updated bot instructions for \"{}\": (cleared)]",
            bot.name
        )
    } else {
        format!(
            "[mahcode: updated bot instructions for \"{}\": {instructions}]",
            bot.name
        )
    }
}

/// Stable deterministic FNV-1a 64-bit hash covering a bot's `name` and
/// trimmed `instructions` (used to detect mid-session instruction edits for
/// stdin-note external engines).
pub fn bot_instructions_hash(bot: &BotPromptContext) -> String {
    const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
    const FNV_PRIME: u64 = 0x0100_0000_01b3;
    let mut hash = FNV_OFFSET;
    for byte in bot
        .name
        .as_bytes()
        .iter()
        .chain([0u8].iter())
        .chain(bot.instructions.trim().as_bytes().iter())
    {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(FNV_PRIME);
    }
    format!("{hash:016x}")
}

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
    engine_identity_note_with_bot(engine_display, session_id, model, memory_enabled, None)
}

/// Same as [`engine_identity_note`], appending the external Project Bot
/// charter via [`format_bot_prompt_note_for`] when `bot` is `Some`.
/// Omits the duplicate `create_session` / `parent_session_id` line from the
/// base identity note when a bot charter is appended.
pub fn engine_identity_note_with_bot(
    engine_display: &str,
    session_id: SessionId,
    model: Option<&str>,
    memory_enabled: bool,
    bot: Option<&BotPromptContext>,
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
    if bot.is_none() {
        note.push_str(&format!(
            "When you create mahcode sessions with local-mahcode create_session, pass parent_session_id: {session_id} so they are grouped under this session in the user's overview instead of cluttering the session list.\n"
        ));
    }
    if memory_enabled {
        note.push_str(MEMORY_IDENTITY_NOTE);
    }
    note.push_str(mahcode_agent::system_prompts::TEMP_FILES_NOTE);
    note.push_str(mahcode_agent::system_prompts::IMAGE_DISPLAY_NOTE);
    if let Some(bot) = bot {
        note.push('\n');
        note.push_str(&format_bot_prompt_note_for(
            bot,
            session_id,
            BotPromptTarget::External,
        ));
    }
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
