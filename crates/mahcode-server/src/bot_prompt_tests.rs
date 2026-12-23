//! Unit tests for Project Bot prompt injection across external CLIs and
//! native sessions.

use std::path::Path;

use chrono::Utc;
use mahcode_core::{PermissionMode, Session, SessionId};

use crate::automation_test_support::{PROJECT, harness};
use crate::bot_mcp_setup::McpLaunch;
use crate::db_bots::{BotRecord, DEFAULT_AUTO_COMPACT_TOKENS, DEFAULT_KEEP_RECENT_TURNS};
use crate::dispatch_external::{ExternalEngineKind, first_message_with_note};
use crate::engine_prompt::{
    BotPromptContext, BotPromptTarget, bot_instructions_catch_up_note, bot_instructions_hash,
    bot_prompt_context, engine_identity_note, engine_identity_note_with_bot,
    format_bot_prompt_note, format_bot_prompt_note_for,
};
use crate::external_turn::{
    bot_prompt_hash_key, build_command_with_permissions_and_bot, resume_bot_catch_up,
    sync_bot_prompt_hash,
};

fn sample_bot(instructions: &str) -> BotPromptContext {
    BotPromptContext {
        bot_id: "bot-123".into(),
        name: "Release Lead".into(),
        project_id: PROJECT.into(),
        project_name: "auto".into(),
        instructions: instructions.into(),
        git: true,
        memory_enabled: true,
        mcp: McpLaunch {
            bin: "/opt/bin/mahcode".into(),
            port: None,
            data_dir: None,
        },
    }
}

fn insert_bot(state: &crate::AppState, name: &str, instructions: &str) -> BotRecord {
    let mut session = Session::new("Code", PROJECT, None);
    session.title = Some(name.to_string());
    state.db.insert_session(&session).unwrap();
    let now = Utc::now().timestamp_millis();
    let bot = BotRecord {
        id: uuid::Uuid::new_v4().to_string(),
        project_id: PROJECT.into(),
        session_id: session.id,
        name: name.into(),
        description: String::new(),
        icon: "bot".into(),
        color: "purple".into(),
        instructions: instructions.into(),
        compactor_model: None,
        compactor_prompt: None,
        auto_compact_tokens: Some(DEFAULT_AUTO_COMPACT_TOKENS),
        auto_compact_on_idle: false,
        keep_recent_turns: DEFAULT_KEEP_RECENT_TURNS,
        context_enabled: false,
        created_at: now,
        updated_at: now,
    };
    state.db.insert_bot(&bot).unwrap();
    bot
}

const SID: &str = "00000000-0000-4000-8000-000000000001";

fn sid() -> SessionId {
    SID.parse().unwrap()
}

const CLAUDE_CHARTER: &str = r#"You are "Release Lead", a persistent Project Bot in mahcode (bot_id: bot-123, project: auto, project_id: auto-project).
You are one long-running chat with the user. Older messages get compacted into a summary, so save lasting facts with `memory_remember`.

Instructions from the user (these win over the defaults below):
Keep releases green.

Defaults:
Your role: understand what the user wants, split it into tasks, hand them to sessions, check the results and report back. Answer questions, look things up and make small non-code changes yourself. Leave coding and long work to sessions.

Sessions, not built-in agents:
- In mahcode, your agents are sessions. When the user says "agent", "subagent", "worker" or "session", they mean a mahcode session, created with `create_session` from `local-mahcode`.
- Your CLI also has its own built-in agents (such as Task, Agent or subagent tools). Don't use them to delegate. The user can't open, follow or message them in mahcode, and they can't run on another provider's model.
- A session is a full chat of its own. It can use any model or provider, it keeps its history, and the user can open it and write to it.

Working with sessions:
- Always pass `parent_session_id: 00000000-0000-4000-8000-000000000001` and a clear title. Pass `hidden: false` so the user can follow along.
- Use `workspace: "new"` for changes, so each session works in its own git worktree. Use the current workspace for read-only work.
- A new session knows nothing about this chat. Give it the goal, the relevant files, the limits and how to check its work.
- Run independent tasks in parallel. For follow-up work on the same code, message the same session with `send_message`.
- You get a message when a session finishes or gets stuck, so don't poll. Check the result yourself before calling it done.

Model: always pass `model` when you create a session. Use the one from the user's instructions or memory. If neither says, ask the user once and remember the answer. Never guess.

Schedules: you have your own, shown in your Schedules tab, and full access to them through the `local-mahcode` tools (`create_automation`, `list_automations`, `update_automation`, `run_automation`, `delete_automation`). A schedule sends you a message in this chat at the set time.
- When the user asks for anything repeated or later ("every day", "in 2 hours", "remind me", "keep an eye on"), create a schedule with `target_bot_id: bot-123`. Don't use cron, sleep or your CLI's own scheduler.
- If the user asked for it, just create it and say when it runs next. If it is your own idea, ask first.
- Check `list_automations` first to avoid duplicates, and delete schedules that are no longer needed.
- A scheduled message isn't the user talking. Do what it says and report briefly.

All of this needs the `local-mahcode` MCP server. If you don't see its tools, first search for them or wait a moment: they may load late. If the server really isn't set up, set it up before anything else: run `claude mcp add --scope user local-mahcode -- /opt/bin/mahcode mcp serve` (it adds only this entry; leave other servers as they are). Then tell the user, and that the tools appear from the next message. If that fails, say so plainly; don't work around it or do the sessions' work yourself.
"#;

fn external(bot: &BotPromptContext, engine: ExternalEngineKind) -> String {
    format_bot_prompt_note_for(bot, sid(), BotPromptTarget::External(engine))
}

#[test]
fn claude_code_charter_matches_the_agreed_text() {
    let bot = sample_bot("  Keep releases green.  ");
    assert_eq!(external(&bot, ExternalEngineKind::ClaudeCode), CLAUDE_CHARTER);
}

#[test]
fn charter_omits_empty_instructions_and_unexposed_memory() {
    let mut bot = sample_bot("   ");
    bot.memory_enabled = false;
    for note in [external(&bot, ExternalEngineKind::Codex), format_bot_prompt_note(&bot, sid())] {
        assert!(!note.contains("Instructions from the user"));
        assert!(!note.contains("save lasting facts"));
        assert!(note.contains("compacted into a summary.\n\nDefaults:\n"));
    }
}

#[test]
fn charter_without_git_never_asks_for_new_workspaces() {
    let mut bot = sample_bot("");
    bot.git = false;
    for note in [external(&bot, ExternalEngineKind::ClaudeCode), format_bot_prompt_note(&bot, sid())] {
        assert!(note.contains("- This project has no git, so use the current workspace. Never let two sessions change the same files at once.\n"));
        assert!(!note.contains("workspace: \"new\""));
    }
}

#[test]
fn native_charter_names_native_tools() {
    let bot = sample_bot("Keep releases green.");
    let native = format_bot_prompt_note(&bot, sid());
    for expected in [
        "`memory` tool (action `remember`)",
        "`automations` tool",
        "target_bot_id: bot-123",
        "`create_session` from `local-mahcode`",
        "mcp__local-mahcode__",
    ] {
        assert!(native.contains(expected), "missing {expected}");
    }
    for absent in ["create_automation", "list_automations", "memory_remember", "Your CLI", "mcp add"] {
        assert!(!native.contains(absent), "unexpected {absent}");
    }
    assert_eq!(native.matches("parent_session_id").count(), 1);
}

#[test]
fn each_engine_gets_its_setup_line_and_one_parent_id() {
    let bot = sample_bot("Keep releases green.");
    for (engine, command) in [
        (ExternalEngineKind::ClaudeCode, "claude mcp add"),
        (ExternalEngineKind::Codex, "codex mcp add"),
        (ExternalEngineKind::Antigravity, "agy mcp add"),
    ] {
        let note = engine_identity_note_with_bot(engine, sid(), None, true, Some(&bot));
        assert!(note.contains(command), "{command}");
        assert_eq!(note.matches("parent_session_id").count(), 1);
        assert!(note.contains(&format!("parent_session_id: {SID}")));
    }
}

#[test]
fn bot_git_flag_follows_the_project_directory() {
    let h = harness();
    let bot = insert_bot(&h.state, "Ops Bot", "");
    let git = |h: &crate::automation_test_support::Harness| {
        bot_prompt_context(&h.state, bot.session_id).expect("bot context").git
    };
    let path = h.state.db.get_project_by_id(PROJECT).unwrap().unwrap().path;
    let expected = crate::workspace_create::is_git_repo_blocking(Path::new(&path));
    assert_eq!(git(&h), expected);
    let repo = tempfile::tempdir().unwrap();
    assert!(!crate::workspace_create::is_git_repo_blocking(repo.path()));
    let init = std::process::Command::new("git").arg("init").arg(repo.path()).output().unwrap();
    assert!(init.status.success());
    assert!(crate::workspace_create::is_git_repo_blocking(repo.path()));
}

#[test]
fn engine_identity_note_with_bot_appends_note_and_stays_byte_stable() {
    let session_id = SessionId::new();
    let h = harness();
    let bot = insert_bot(&h.state, "Ops Bot", "Triage CI failures");
    let build = || {
        let ctx = bot_prompt_context(&h.state, bot.session_id).expect("bot context");
        engine_identity_note_with_bot(
            ExternalEngineKind::ClaudeCode,
            session_id,
            Some("Opus (claude-code/opus)"),
            false,
            Some(&ctx),
        )
    };
    let a = build();
    assert_eq!(a, build());
    let base = engine_identity_note("Claude Code", session_id, Some("Opus (claude-code/opus)"), false);
    assert!(!base.contains("persistent Project Bot"));
    let ctx = bot_prompt_context(&h.state, bot.session_id).expect("bot context");
    assert!(a.contains(&format_bot_prompt_note_for(
        &ctx,
        session_id,
        BotPromptTarget::External(ExternalEngineKind::ClaudeCode),
    )));
}

#[test]
fn bot_instructions_hash_detects_name_and_instruction_changes() {
    let base = sample_bot("Coordinate work");
    let trimmed = sample_bot("  Coordinate work  ");
    assert_eq!(bot_instructions_hash(&base), bot_instructions_hash(&trimmed));

    let changed_instructions = sample_bot("Coordinate work and review PRs");
    assert_ne!(
        bot_instructions_hash(&base),
        bot_instructions_hash(&changed_instructions)
    );

    let mut changed_name = base.clone();
    changed_name.name = "QA Lead".into();
    assert_ne!(bot_instructions_hash(&base), bot_instructions_hash(&changed_name));
}

#[test]
fn claude_code_command_appends_bot_prompt_to_system_prompt_flag() {
    let session_id = SessionId::new();
    let bot = sample_bot("Watch deployments");
    let cmd = build_command_with_permissions_and_bot(
        ExternalEngineKind::ClaudeCode,
        Path::new("claude"),
        Path::new("/tmp"),
        None,
        Some("claude-code/opus"),
        session_id,
        Some("Opus (claude-code/opus)"),
        false,
        PermissionMode::FullAccess,
        None,
        Some(&bot),
    );
    let args: Vec<String> = cmd
        .as_std()
        .get_args()
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    let idx = args
        .iter()
        .position(|arg| arg == "--append-system-prompt")
        .expect("Claude Code must include --append-system-prompt");
    let system_prompt = &args[idx + 1];
    assert!(system_prompt.contains("Release Lead"));
    assert!(system_prompt.contains("(these win over the defaults below):\nWatch deployments"));
    assert!(system_prompt.contains(&format!("parent_session_id: {session_id}")));
}

#[tokio::test]
async fn stdin_engines_include_bot_note_on_first_message_and_catch_up_on_edit() {
    let h = harness();
    let bot = insert_bot(&h.state, "Ops Bot", "Monitor deploys");
    let ctx = bot_prompt_context(&h.state, bot.session_id).expect("bot context");
    assert_eq!(ctx.project_name, "auto");

    for engine in [ExternalEngineKind::Antigravity, ExternalEngineKind::Codex] {
        let first = first_message_with_note(
            &h.state,
            bot.session_id,
            engine,
            "Status?",
            false,
            mahcode_core::MigrationStrategy::Fresh,
        )
        .await;
        assert!(first.prompt.contains("Ops Bot"));
        assert!(first.prompt.contains("(these win over the defaults below):\nMonitor deploys"));
        assert!(first.prompt.contains("Status?"));

        // Before sync, a resumed turn emits a catch-up note.
        let before = resume_bot_catch_up(&h.state, bot.session_id, engine, Some(&ctx));
        assert_eq!(before, Some(bot_instructions_catch_up_note(&ctx)));

        // After sync, unchanged instructions emit no catch-up note.
        sync_bot_prompt_hash(&h.state, bot.session_id, engine, Some(&ctx));
        assert_eq!(
            h.state
                .db
                .get_preference(&bot_prompt_hash_key(bot.session_id, engine))
                .unwrap()
                .as_deref(),
            Some(bot_instructions_hash(&ctx).as_str())
        );
        assert_eq!(
            resume_bot_catch_up(&h.state, bot.session_id, engine, Some(&ctx)),
            None
        );

        // Editing instructions triggers a one-time catch-up note.
        let mut updated = ctx.clone();
        updated.instructions = "Monitor deploys and roll back failures".into();
        let catch_up = resume_bot_catch_up(&h.state, bot.session_id, engine, Some(&updated));
        assert_eq!(
            catch_up.as_deref(),
            Some("[mahcode: updated bot instructions for \"Ops Bot\": Monitor deploys and roll back failures]")
        );
        sync_bot_prompt_hash(&h.state, bot.session_id, engine, Some(&updated));
        assert_eq!(
            resume_bot_catch_up(&h.state, bot.session_id, engine, Some(&updated)),
            None
        );
    }

    // Non-stdin engines (Claude Code) never emit stdin catch-up or persist hashes.
    assert_eq!(
        resume_bot_catch_up(
            &h.state,
            bot.session_id,
            ExternalEngineKind::ClaudeCode,
            Some(&ctx),
        ),
        None
    );

    // No stored hash + empty instructions emits no catch-up note.
    let empty_bot = insert_bot(&h.state, "Empty Bot", "   ");
    let empty_ctx = bot_prompt_context(&h.state, empty_bot.session_id).expect("empty bot context");
    assert_eq!(
        resume_bot_catch_up(
            &h.state,
            empty_bot.session_id,
            ExternalEngineKind::Antigravity,
            Some(&empty_ctx),
        ),
        None
    );
}
