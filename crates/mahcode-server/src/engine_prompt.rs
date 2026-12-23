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
use crate::dispatch_external::ExternalEngineKind;
use crate::routes::strip_model_effort_suffix;

/// Static line appended to [`engine_identity_note`] when long-term memory is
/// exposed to agents (`ReflectionSettings.expose_to_agents == true`).
pub const MEMORY_IDENTITY_NOTE: &str = "mahcode keeps long-term memory about this user and their projects: call the local-mahcode memory_search tool with a few keywords before starting a non-trivial task or picking conventions, and memory_remember when the user states a lasting preference.\n";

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
    /// How an engine CLI would reach this daemon's MCP server.
    pub mcp: McpLaunch,
}

/// Resolve [`BotPromptContext`] if `session_id` is the backing session of a
/// Project Bot.
pub fn bot_prompt_context(
    state: &crate::AppState,
    session_id: SessionId,
) -> Option<BotPromptContext> {
    let bot = state.db.get_bot_by_session_id(&session_id).ok()??;
    let project = state.db.get_project_by_id(&bot.project_id).ok().flatten();
    let git = project.as_ref().is_some_and(|project| {
        crate::workspace_create::is_git_repo_blocking(std::path::Path::new(&project.path))
    });
    let project_name = project
        .map(|project| project.name)
        .unwrap_or_else(|| bot.project_id.clone());
    Some(BotPromptContext {
        bot_id: bot.id,
        name: bot.name,
        project_id: bot.project_id,
        project_name,
        instructions: bot.instructions,
        git,
        memory_enabled: crate::memory_settings::ReflectionSettings::load(&state.db).expose_to_agents,
        mcp: McpLaunch::current(),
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

/// The byte-stable charter for a persistent Project Bot. Native and external
/// runners share it; only tool names and the MCP setup differ.
pub fn format_bot_prompt_note_for(
    bot: &BotPromptContext,
    session_id: SessionId,
    target: BotPromptTarget,
) -> String {
    let BotPromptContext { bot_id, name, project_id, project_name, .. } = bot;
    let external = match target {
        BotPromptTarget::External(engine) => Some(engine),
        BotPromptTarget::Native => None,
    };
    let mut note = format!(
        "You are \"{name}\", a persistent Project Bot in mahcode (bot_id: {bot_id}, project: {project_name}, project_id: {project_id}).\n\
         You are one long-running chat with the user. Older messages get compacted into a summary"
    );
    note.push_str(match (bot.memory_enabled, external) {
        (false, _) => ".\n",
        (true, Some(_)) => ", so save lasting facts with `memory_remember`.\n",
        (true, None) => ", so save lasting facts with the `memory` tool (action `remember`).\n",
    });
    let instructions = bot.instructions.trim();
    if !instructions.is_empty() {
        note.push_str(&format!(
            "\nInstructions from the user (these win over the defaults below):\n{instructions}\n"
        ));
    }
    note.push_str(
        "\nDefaults:\n\
         Your role: understand what the user wants, split it into tasks, hand them to sessions, check the results and report back. Answer questions, look things up and make small non-code changes yourself. Leave coding and long work to sessions.\n\
         \n\
         Sessions, not built-in agents:\n\
         - In mahcode, your agents are sessions. When the user says \"agent\", \"subagent\", \"worker\" or \"session\", they mean a mahcode session, created with `create_session` from `local-mahcode`.\n",
    );
    if external.is_some() {
        note.push_str("- Your CLI also has its own built-in agents (such as Task, Agent or subagent tools). Don't use them to delegate. The user can't open, follow or message them in mahcode, and they can't run on another provider's model.\n");
    }
    note.push_str(&format!(
        "- A session is a full chat of its own. It can use any model or provider, it keeps its history, and the user can open it and write to it.\n\
         \n\
         Working with sessions:\n\
         - Always pass `parent_session_id: {session_id}` and a clear title. Pass `hidden: false` so the user can follow along.\n"
    ));
    note.push_str(if bot.git {
        "- Use `workspace: \"new\"` for changes, so each session works in its own git worktree. Use the current workspace for read-only work.\n"
    } else {
        "- This project has no git, so use the current workspace. Never let two sessions change the same files at once.\n"
    });
    note.push_str(
        "- A new session knows nothing about this chat. Give it the goal, the relevant files, the limits and how to check its work.\n\
         - Run independent tasks in parallel. For follow-up work on the same code, message the same session with `send_message`.\n\
         - You get a message when a session finishes or gets stuck, so don't poll. Check the result yourself before calling it done.\n\
         \n\
         Model: always pass `model` when you create a session. Use the one from the user's instructions or memory. If neither says, ask the user once and remember the answer. Never guess.\n\
         \n",
    );
    note.push_str(if external.is_some() {
        "Schedules: you have your own, shown in your Schedules tab, and full access to them through the `local-mahcode` tools (`create_automation`, `list_automations`, `update_automation`, `run_automation`, `delete_automation`). A schedule sends you a message in this chat at the set time.\n"
    } else {
        "Schedules: you have your own, shown in your Schedules tab, and full access to them through the `automations` tool (actions `create`, `list`, `update`, `run`, `delete`). mahcode asks the user to approve each change. A schedule sends you a message in this chat at the set time.\n"
    });
    let (create, list, scheduler) = if external.is_some() {
        ("create a schedule", "`list_automations`", "cron, sleep or your CLI's own scheduler")
    } else {
        ("create a schedule (action `create`)", "the existing schedules (action `list`)", "cron or sleep")
    };
    note.push_str(&format!(
        "- When the user asks for anything repeated or later (\"every day\", \"in 2 hours\", \"remind me\", \"keep an eye on\"), {create} with `target_bot_id: {bot_id}`. Don't use {scheduler}.\n\
         - If the user asked for it, just create it and say when it runs next. If it is your own idea, ask first.\n\
         - Check {list} first to avoid duplicates, and delete schedules that are no longer needed.\n\
         - A scheduled message isn't the user talking. Do what it says and report briefly.\n\
         \n"
    ));
    match external {
        Some(engine) => {
            let setup = bot.mcp.setup_instruction(engine);
            let appear = match engine {
                ExternalEngineKind::Antigravity => "should appear",
                ExternalEngineKind::ClaudeCode | ExternalEngineKind::Codex => "appear",
            };
            note.push_str(&format!(
                "All of this needs the `local-mahcode` MCP server. If you don't see its tools, first search for them or wait a moment: they may load late. If the server really isn't set up, set it up before anything else: {setup}. Then tell the user, and that the tools {appear} from the next message. If that fails, say so plainly; don't work around it or do the sessions' work yourself.\n"
            ));
        }
        None => note.push_str(
            "Sessions need the `local-mahcode` MCP tools (named `mcp__local-mahcode__...`). If you don't have them, tell the user plainly; don't work around it or do the sessions' work yourself.\n",
        ),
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
