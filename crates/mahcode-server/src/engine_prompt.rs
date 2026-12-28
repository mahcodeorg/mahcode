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

use crate::bot_mcp_setup::McpLaunch;
use crate::personal::prompt::PersonalPrompt;
use crate::dispatch_external::ExternalEngineKind;
use crate::routes::strip_model_effort_suffix;

/// Static line appended to [`engine_identity_note`] when long-term memory is
/// exposed to agents (`ReflectionSettings.expose_to_agents == true`).
pub const MEMORY_IDENTITY_NOTE: &str = "mahcode keeps long-term memory about this user and their projects: call the local-mahcode memory_search tool with a few keywords before starting a non-trivial task or picking conventions, and memory_remember when the user states a lasting preference.\n";

/// Static line appended to a bot's prompt when it has a `3d:*` avatar.
pub const AVATAR_ANIMATE_LINE: &str = "Your 3D avatar is visible; you can call avatar_animate(animation) naturally when it fits (jump, clapping, goodbye, relax, thinking, look_around, blush, sleepy, surprised, sad, angry).";

/// Project bot metadata injected as a byte-stable charter into bot sessions
/// across native and external CLI engines.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BotPromptContext {
    pub bot_id: String,
    pub name: String,
    pub project_id: String,
    pub project_name: String,
    pub instructions: String,
    /// Whether the project can create `workspace: "new"` worktrees.
    pub git: bool,
    /// Whether long-term memory is exposed to agents.
    pub memory_enabled: bool,
    /// Whether the bot keeps a Bot Context, and so has older facts to search.
    pub context_enabled: bool,
    /// `Some(report_important_events)` when the bot can message over Telegram.
    pub telegram: Option<bool>,
    /// Whether the bot uses a `3d:*` avatar and can call `avatar_animate`.
    pub has_3d_avatar: bool,
    /// How an engine CLI would reach this daemon's MCP server.
    pub mcp: McpLaunch,
    /// Set for a personal bot, which has its own charter.
    pub personal: Option<PersonalPrompt>,
}

/// Resolve [`BotPromptContext`] if `session_id` is the backing session of a
/// Project Bot.
pub fn bot_prompt_context(
    state: &crate::AppState,
    session_id: SessionId,
) -> Option<BotPromptContext> {
    let bot = state.db.get_bot_by_session_id(&session_id).ok()??;
    let project = state.db.get_project_by_id(&bot.project_id).ok().flatten();
    let personal = (bot.kind == crate::personal::BotKind::Personal).then(|| PersonalPrompt {
        folder: project.as_ref().map(|p| p.path.clone()).unwrap_or_default().into(),
        permissions: bot.permissions.unwrap_or_default().effective(),
        owner: state.db.bot_owner(&bot.id).unwrap_or_default(),
        folders: crate::personal::access::folders::usable(state, &bot.id)
            .into_iter()
            .map(|folder| (folder.path, folder.write))
            .collect(),
        others: crate::personal::messages::tool::others(state, &bot.id)
            .into_iter()
            .map(|(other, owner)| (crate::personal::messages::plain(&other.name), owner))
            .collect(),
        has_3d_avatar: crate::avatar3d::model_id_of_icon(&bot.icon).is_some(),
        context_enabled: bot.context_enabled,
    });
    let git = personal.is_none() && project.as_ref().is_some_and(|project| {
        crate::workspace_create::is_git_repo_blocking(std::path::Path::new(&project.path))
    });
    let project_name = project
        .map(|project| project.name)
        .unwrap_or_else(|| bot.project_id.clone());
    let telegram = crate::telegram::TelegramHandle::charter(state, &bot.id);
    Some(BotPromptContext {
        bot_id: bot.id,
        name: bot.name,
        project_id: bot.project_id,
        project_name,
        instructions: bot.instructions,
        git,
        memory_enabled: crate::memory_settings::ReflectionSettings::load(&state.db).expose_to_agents,
        telegram,
        context_enabled: bot.context_enabled,
        has_3d_avatar: crate::avatar3d::model_id_of_icon(&bot.icon).is_some(),
        mcp: McpLaunch::current(),
        personal,
    })
}

/// Where a Project Bot prompt note is being injected.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BotPromptTarget {
    /// Native mahcode agent runner.
    Native,
    /// External engine CLI using the `local-mahcode` MCP server.
    External(ExternalEngineKind),
}

/// The Project Bot charter for the native runner.
pub fn format_bot_prompt_note(bot: &BotPromptContext, session_id: SessionId) -> String {
    format_bot_prompt_note_for(bot, session_id, BotPromptTarget::Native)
}

/// The byte-stable charter for a persistent Project Bot. Every runner gets the
/// same text; external CLIs add one line saying how to set up `local-mahcode`
/// (native sessions have its tools built in).
pub fn format_bot_prompt_note_for(
    bot: &BotPromptContext,
    session_id: SessionId,
    target: BotPromptTarget,
) -> String {
    let BotPromptContext { bot_id, name, project_id, project_name, .. } = bot;
    if let Some(personal) = &bot.personal {
        return crate::personal::prompt::charter(
            personal,
            bot_id,
            name,
            &bot.instructions,
            bot.memory_enabled,
            matches!(target, BotPromptTarget::External(_)),
            bot.telegram.is_some(),
        );
    }
    let memory = if bot.memory_enabled {
        ", so save lasting facts with `memory_remember`"
    } else {
        ""
    };
    let mut note = format!(
        "You are \"{name}\", a persistent Project Bot in mahcode (bot_id: {bot_id}, project: {project_name}, project_id: {project_id}).\n\
         This is one long-running chat that gets compacted{memory}.\n\
         \n"
    );
    let instructions = bot.instructions.trim();
    if !instructions.is_empty() {
        note.push_str(&format!(
            "Instructions from the user (these win over the defaults below):\n{instructions}\n\n"
        ));
    }
    let workspace = if bot.git {
        "Use `workspace: \"new\"` (own git worktree) for changes."
    } else {
        "No git here: use the current workspace, and don't let two sessions edit the same files."
    };
    note.push_str(&format!(
        "Defaults:\n\
         - Role: plan, delegate, check the results and report back. Do lookups and small non-code changes yourself; leave coding and long work to sessions.\n\
         - Sessions are your agents: \"agent\", \"subagent\" or \"worker\" means a mahcode session made with `create_session`. Don't delegate to built-in agents or subagent tools; the user can't message them.\n\
         - For each session, pass `parent_session_id: {session_id}`, `hidden: false`, a title and a self-contained brief. {workspace} You get a message here when a session finishes or needs input, so end your turn, don't wait or poll.\n\
         - Always pass `model`, with any effort after `#`, like `provider/model#medium`; `get_models` lists the ids. If neither the user nor memory names a model, ask once and remember it.\n\
         - Schedules: you have your own, separate from other bots' and project automations. For anything repeated or later, use `create_automation` with `target_bot_id: {bot_id}`, not cron or any other scheduler. It messages you in this chat; that message isn't the user talking. Ask first only if the schedule is your own idea.\n"
    ));
    if let Some(important) = bot.telegram {
        note.push_str(&format!("- {}\n", telegram_line(important)));
    }
    if bot.has_3d_avatar {
        note.push_str(&format!("- {AVATAR_ANIMATE_LINE}\n"));
    }
    if let Some(recall) = recall_line(bot.context_enabled, true, bot.memory_enabled) {
        note.push_str(&format!("- {recall}\n"));
    }
    if let BotPromptTarget::External(engine) = target {
        let setup = bot.mcp.setup_instruction(engine);
        let appear = match engine {
            ExternalEngineKind::Antigravity => "should appear",
            ExternalEngineKind::ClaudeCode | ExternalEngineKind::Codex => "appear",
        };
        note.push_str(&format!(
            "- These tools come from the `local-mahcode` MCP server and may load late, so search before assuming they're missing. If it isn't set up, {setup} and tell the user; the tools {appear} from the next message. If that fails, say so instead of working around it.\n"
        ));
    }
    note
}

/// Where a bot looks before saying it doesn't remember, naming only the
/// searches it has: its own older facts, its chat, long-term memory.
pub(crate) fn recall_line(facts: bool, chat: bool, memory: bool) -> Option<String> {
    let tools: Vec<&str> = [
        (facts, "`bot_context_search`"),
        (chat, "`get_session_logs`"),
        (memory, "`memory_search`"),
    ]
    .into_iter()
    .filter_map(|(has, name)| has.then_some(name))
    .collect();
    let (first, rest) = tools.split_first()?;
    let then = if rest.is_empty() {
        String::new()
    } else {
        format!(" (then {})", rest.join(", "))
    };
    Some(format!(
        "If the user refers to something that isn't in your context, look it up with {first}{then} before saying you don't remember."
    ))
}

/// What a bot with Telegram on is told about it.
fn telegram_line(important: bool) -> String {
    let when = if important {
        ", or when long work finishes or something needs the user"
    } else {
        ""
    };
    format!(
        "Telegram: messages the user sends from there are answered there automatically, so just reply. Use `send_telegram` only when asked{when}."
    )
}

/// The Telegram state a conversation was told about, stored next to
/// [`bot_instructions_hash`].
pub fn bot_telegram_state(bot: &BotPromptContext) -> &'static str {
    match bot.telegram {
        None => "off",
        Some(false) => "on",
        Some(true) => "important",
    }
}

/// [`bot_instructions_catch_up_note`] for a change of the Telegram switches.
pub fn bot_telegram_catch_up_note(bot: &BotPromptContext) -> String {
    match bot.telegram {
        Some(_) if bot.personal.is_some() => {
            format!("[mahcode: {}]", crate::personal::prompt::TELEGRAM_LINE)
        }
        Some(important) => format!("[mahcode: {}]", telegram_line(important)),
        None => "[mahcode: Telegram is now off for you]".to_string(),
    }
}

/// One-time catch-up line prepended to the first resumed stdin message of a
/// stdin-note external engine when a bot's name or instructions changed.
pub fn bot_instructions_catch_up_note(bot: &BotPromptContext) -> String {
    if bot.personal.is_some() {
        // Switches changed too: repeat the whole charter.
        let charter = format_bot_prompt_note(bot, SessionId::new());
        return format!("[mahcode: your settings changed. From now on:\n{charter}]");
    }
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
    if let Some(personal) = &bot.personal {
        let seen = (&personal.permissions, &personal.owner, &personal.others);
        for byte in serde_json::to_string(&seen).unwrap_or_default().bytes() {
            hash ^= u64::from(byte);
            hash = hash.wrapping_mul(FNV_PRIME);
        }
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
    identity_note(engine_display, session_id, model, memory_enabled, true)
}

/// Same as [`engine_identity_note`], appending the external Project Bot
/// charter via [`format_bot_prompt_note_for`] when `bot` is `Some`.
/// Omits the duplicate `create_session` / `parent_session_id` line from the
/// base identity note when a bot charter is appended.
pub fn engine_identity_note_with_bot(
    engine: ExternalEngineKind,
    session_id: SessionId,
    model: Option<&str>,
    memory_enabled: bool,
    bot: Option<&BotPromptContext>,
) -> String {
    // A personal assistant is told nothing about projects, sessions or the
    // shared memory; its charter stands alone.
    if let Some(bot) = bot.filter(|bot| bot.personal.is_some()) {
        let mut note = format_bot_prompt_note_for(bot, session_id, BotPromptTarget::External(engine));
        note.push_str(mahcode_agent::system_prompts::TEMP_FILES_NOTE);
        note.push_str(mahcode_agent::system_prompts::IMAGE_DISPLAY_NOTE);
        return note;
    }
    let mut note = identity_note(
        engine.display_name(),
        session_id,
        model,
        memory_enabled,
        bot.is_none(),
    );
    if let Some(bot) = bot {
        note.push('\n');
        note.push_str(&format_bot_prompt_note_for(
            bot,
            session_id,
            BotPromptTarget::External(engine),
        ));
    }
    note
}

fn identity_note(
    engine_display: &str,
    session_id: SessionId,
    model: Option<&str>,
    memory_enabled: bool,
    with_parent_line: bool,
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
    if with_parent_line {
        note.push_str(&format!(
            "When you create mahcode sessions with local-mahcode create_session, pass parent_session_id: {session_id} so they are grouped under this session in the user's overview instead of cluttering the session list.\n"
        ));
    }
    if memory_enabled {
        note.push_str(MEMORY_IDENTITY_NOTE);
    }
    note.push_str(mahcode_agent::system_prompts::WORK_NOTES);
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
