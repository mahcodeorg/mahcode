//! Unit tests for Project Bot prompt injection across external CLIs and
//! native sessions.

use std::path::Path;

use chrono::Utc;
use mahcode_core::{PermissionMode, Session, SessionId};

use crate::automation_test_support::{PROJECT, harness};
use crate::bot_mcp_setup::McpLaunch;
use crate::db_bots::{BotRecord, DEFAULT_AUTO_COMPACT_TOKENS, DEFAULT_KEEP_RECENT_TURNS};
use crate::dispatch_external::ExternalEngineKind;
use crate::engine_first_message::first_message_with_note;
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
        personal: None,
        telegram: None,
        has_3d_avatar: false,
        bot_id: "bot-123".into(),
        name: "Release Lead".into(),
        project_id: PROJECT.into(),
        project_name: "auto".into(),
        instructions: instructions.into(),
        git: true,
        memory_enabled: true,
        context_enabled: true,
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
        quota_resume_enabled: false,
        kind: Default::default(),
        permissions: None,
        folder_created: false,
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
This is one long-running chat that gets compacted, so save lasting facts with `memory_remember`.

Instructions from the user (these win over the defaults below):
Keep releases green.

Defaults:
- Role: plan, delegate, check the results and report back. Do lookups and small non-code changes yourself; leave coding and long work to sessions.
- Sessions are your agents: "agent", "subagent" or "worker" means a mahcode session made with `create_session`. Don't delegate to built-in agents or subagent tools; the user can't message them.
- For each session, pass `parent_session_id: 00000000-0000-4000-8000-000000000001`, `hidden: false`, a title and a self-contained brief. Use `workspace: "new"` (own git worktree) for changes. You get a message here when a session finishes or needs input, so end your turn, don't wait or poll.
- Always pass `model`, with any effort after `#`, like `provider/model#medium`; `get_models` lists the ids. If neither the user nor memory names a model, ask once and remember it.
- Schedules: you have your own, separate from other bots' and project automations. For anything repeated or later, use `create_automation` with `target_bot_id: bot-123`, not cron or any other scheduler. It messages you in this chat; that message isn't the user talking. Ask first only if the schedule is your own idea.
- If the user refers to something that isn't in your context, look it up with `bot_context_search` (then `get_session_logs`, `memory_search`) before saying you don't remember.
- These tools come from the `local-mahcode` MCP server and may load late, so search before assuming they're missing. If it isn't set up, run `claude mcp add --scope user local-mahcode -- /opt/bin/mahcode mcp serve` (keep the other servers) and tell the user; the tools appear from the next message. If that fails, say so instead of working around it.
"#;

fn external(bot: &BotPromptContext, engine: ExternalEngineKind) -> String {
    format_bot_prompt_note_for(bot, sid(), BotPromptTarget::External(engine))
}

const ENGINES: [(ExternalEngineKind, &str); 3] = [
    (ExternalEngineKind::ClaudeCode, "claude mcp add"),
    (ExternalEngineKind::Codex, "codex mcp add"),
    (ExternalEngineKind::Antigravity, "agy mcp add"),
];

/// Every variant of the charter for `bot`: native first, then each CLI.
fn variants(bot: &BotPromptContext) -> Vec<String> {
    let mut all = vec![format_bot_prompt_note(bot, sid())];
    all.extend(ENGINES.iter().map(|(engine, _)| external(bot, *engine)));
    all
}

#[test]
fn claude_code_charter_matches_the_agreed_text() {
    let bot = sample_bot("  Keep releases green.  ");
    assert_eq!(external(&bot, ExternalEngineKind::ClaudeCode), CLAUDE_CHARTER);
}

#[test]
fn native_charter_is_the_shared_text_without_a_setup_line() {
    let bot = sample_bot("Keep releases green.");
    let shared = &CLAUDE_CHARTER[..CLAUDE_CHARTER.find("- These tools come from").unwrap()];
    assert_eq!(format_bot_prompt_note(&bot, sid()), shared);
    for (engine, command) in ENGINES {
        let note = external(&bot, engine);
        assert!(note.starts_with(shared), "{command}");
        for (other, other_command) in ENGINES {
            assert_eq!(note.contains(other_command), other == engine, "{command} vs {other_command}");
        }
        let appear = if engine == ExternalEngineKind::Antigravity { "should appear" } else { "appear" };
        assert!(note.contains(&format!("the tools {appear} from the next message")));
    }
}

#[test]
fn every_tool_the_charter_names_exists_for_native_bots() {
    let h = harness();
    let names: Vec<String> = crate::native_mcp::tools(&h.state).iter().map(|t| t.name().to_string()).collect();
    for tool in ["create_session", "memory_remember", "get_models", "create_automation"] {
        assert!(names.contains(&format!("mcp__local-mahcode__{tool}")), "{tool}");
    }
}

#[test]
fn charter_omits_empty_instructions_and_unexposed_memory() {
    let mut bot = sample_bot("   ");
    bot.memory_enabled = false;
    for note in variants(&bot) {
        assert!(!note.contains("Instructions from the user"));
        assert!(!note.contains("memory_remember"));
        assert!(note.contains("gets compacted.\n\nDefaults:\n"));
    }
}

#[test]
fn charter_without_git_never_asks_for_new_workspaces() {
    let mut bot = sample_bot("");
    bot.git = false;
    for note in variants(&bot) {
        assert!(note.contains(" No git here: use the current workspace, and don't let two sessions edit the same files. You get"));
        assert!(!note.contains("workspace: \"new\""));
    }
}

#[test]
fn each_engine_identity_note_has_one_parent_id() {
    let bot = sample_bot("Keep releases green.");
    for (engine, command) in ENGINES {
        let note = engine_identity_note_with_bot(engine, sid(), None, true, Some(&bot));
        assert!(note.contains(command), "{command}");
        assert_eq!(note.matches("parent_session_id").count(), 1);
        assert!(note.contains(&format!("parent_session_id: {SID}")));
    }
}

#[test]
fn an_effort_after_hash_reaches_each_engine() {
    use crate::external_turn::engine_model_args;
    let args = |engine, model: &str| engine_model_args(engine, Some(model)).join(" ");
    for model in ["claude-code/sonnet#medium", "codex/gpt-5.6#medium", "antigravity/gemini-helium#medium"] {
        assert!(crate::dispatch_external::detect_external_engine(Some(model), "", None).is_some(), "{model}");
    }
    assert_eq!(args(ExternalEngineKind::ClaudeCode, "claude-code/sonnet#medium"), "--model sonnet --effort medium");
    assert_eq!(args(ExternalEngineKind::Codex, "codex/gpt-5.6#medium"), "-m gpt-5.6 -c model_reasoning_effort=\"medium\"");
    let agy = ExternalEngineKind::Antigravity;
    assert_eq!(args(agy, "antigravity/gemini-helium-medium"), "--model gemini-helium-medium");
    assert_eq!(args(agy, "antigravity/gemini-helium-medium#medium"), "--model gemini-helium-medium");
    assert_eq!(args(agy, "antigravity/gemini-helium-medium#high"), "--model gemini-helium-high");
    assert_eq!(args(agy, "antigravity/gemini-helium#low"), "--model gemini-helium-low");
    assert_eq!(
        crate::dispatch_provider::parse_model_and_effort("provider/model#medium"),
        ("provider/model".to_string(), Some("medium".to_string()))
    );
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
        None,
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
            true,
            50_000,
        );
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
            Some(format!("{}:off", bot_instructions_hash(&ctx)).as_str())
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

#[test]
fn telegram_changes_reach_running_conversations_once() {
    let h = harness();
    let bot = insert_bot(&h.state, "Ops Bot", "Monitor deploys");
    let off = bot_prompt_context(&h.state, bot.session_id).expect("bot context");
    let engine = ExternalEngineKind::Codex;
    let with = |telegram| BotPromptContext { telegram, ..off.clone() };
    let catch_up = |ctx: &BotPromptContext| {
        resume_bot_catch_up(&h.state, bot.session_id, engine, Some(ctx))
    };
    let sync = |ctx: &BotPromptContext| {
        sync_bot_prompt_hash(&h.state, bot.session_id, engine, Some(ctx));
    };
    let asked = "[mahcode: Telegram: messages the user sends from there are answered there automatically, so just reply. Use `send_telegram` only when asked.]";
    let important = "[mahcode: Telegram: messages the user sends from there are answered there automatically, so just reply. Use `send_telegram` only when asked, or when long work finishes or something needs the user.]";
    let gone = "[mahcode: Telegram is now off for you]";

    sync(&off);
    for (telegram, expected) in [
        (Some(false), asked),
        (Some(true), important),
        (Some(false), asked),
        (None, gone),
    ] {
        let ctx = with(telegram);
        assert_eq!(catch_up(&ctx).as_deref(), Some(expected));
        sync(&ctx);
        assert_eq!(catch_up(&ctx), None);
    }

    // Only the instructions changed: no Telegram line.
    sync(&with(Some(true)));
    let mut edited = with(Some(true));
    edited.instructions = "Roll back failures".into();
    assert_eq!(catch_up(&edited), Some(bot_instructions_catch_up_note(&edited)));

    // Both changed: both lines.
    edited.telegram = None;
    assert_eq!(
        catch_up(&edited),
        Some(format!("{}\n{gone}", bot_instructions_catch_up_note(&edited)))
    );

    // A hash stored before Telegram was covered.
    h.state
        .db
        .set_preference(
            &bot_prompt_hash_key(bot.session_id, engine),
            &bot_instructions_hash(&off),
        )
        .unwrap();
    assert_eq!(catch_up(&off), None);
    assert_eq!(catch_up(&with(Some(false))).as_deref(), Some(asked));
}

#[test]
fn avatar_animate_line_is_injected_only_for_3d_avatars() {
    let mut bot_2d = sample_bot("Keep releases green.");
    bot_2d.has_3d_avatar = false;
    for note in variants(&bot_2d) {
        assert!(!note.contains("avatar_animate"));
    }

    let mut bot_3d = sample_bot("Keep releases green.");
    bot_3d.has_3d_avatar = true;
    for note in variants(&bot_3d) {
        assert!(note.contains(crate::engine_prompt::AVATAR_ANIMATE_LINE));
    }

    let h = harness();
    let rec_2d = insert_bot(&h.state, "Bot 2D", "");
    assert!(!bot_prompt_context(&h.state, rec_2d.session_id).unwrap().has_3d_avatar);

    let rec_3d = insert_bot(&h.state, "Bot 3D", "");
    h.state
        .db
        .update_bot(
            &rec_3d.id,
            &crate::db_bots::BotPatch {
                icon: Some("3d:miku".into()),
                ..Default::default()
            },
        )
        .unwrap();
    assert!(bot_prompt_context(&h.state, rec_3d.session_id).unwrap().has_3d_avatar);
}

/// Every engine gets the recall line, naming only what the bot can search.
#[test]
fn the_recall_line_names_only_the_searches_the_bot_has() {
    let line = |bot: &BotPromptContext| {
        let all: Vec<String> = variants(bot)
            .iter()
            .map(|note| {
                let found: Vec<&str> = note
                    .lines()
                    .filter(|l| l.contains("before saying you don't remember"))
                    .collect();
                assert_eq!(found.len(), 1, "{note}");
                found[0].to_string()
            })
            .collect();
        assert!(all.iter().all(|l| *l == all[0]), "{all:?}");
        all[0].clone()
    };
    let mut bot = sample_bot("");
    for (engine, _) in ENGINES {
        let sent = engine_identity_note_with_bot(engine, sid(), None, true, Some(&bot));
        assert_eq!(sent.matches("`bot_context_search`").count(), 1, "{sent}");
    }
    bot.memory_enabled = false;
    assert!(!line(&bot).contains("memory_search"));
    bot.context_enabled = false;
    assert_eq!(
        line(&bot),
        "- If the user refers to something that isn't in your context, look it up with `get_session_logs` before saying you don't remember."
    );
    let plain = engine_identity_note(ENGINES[0].0.display_name(), sid(), None, true);
    assert!(!plain.contains("bot_context_search"));
}
