//! Unit tests for Project Bot prompt injection across external CLIs and
//! native sessions.

use std::path::Path;

use chrono::Utc;
use mahcode_core::{PermissionMode, Session, SessionId};

use crate::automation_test_support::{PROJECT, harness};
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

#[test]
fn format_bot_prompt_note_includes_purpose_when_present_and_omits_when_empty() {
    let session_id = SessionId::new();
    let with_purpose = format_bot_prompt_note(&sample_bot("Keep releases green."), session_id);
    assert!(with_purpose.contains("Release Lead"));
    assert!(with_purpose.contains("bot_id: bot-123"));
    assert!(with_purpose.contains("project: auto, project_id: auto-project"));
    assert!(with_purpose.contains("Purpose: Keep releases green.\n"));
    assert!(with_purpose.contains("manager bot, not a coder"));
    assert!(with_purpose.contains(&format!("parent_session_id: {session_id}")));
    assert!(with_purpose.contains("ttl_seconds: 86400"));
    assert!(with_purpose.contains("target_bot_id: bot-123"));
    assert!(with_purpose.contains("bot_get"));
    assert!(with_purpose.contains("bot_update"));
    assert!(with_purpose.contains("bot_compact"));

    let without_purpose = format_bot_prompt_note(&sample_bot("   "), session_id);
    assert!(
        !without_purpose.contains("Purpose:"),
        "empty instructions must omit Purpose line"
    );
}

#[test]
fn engine_identity_note_with_bot_appends_note_and_stays_byte_stable() {
    let session_id = SessionId::new();
    let bot = sample_bot("Triage CI failures");
    let base = engine_identity_note("Claude Code", session_id, Some("Opus (claude-code/opus)"), false);
    let a = engine_identity_note_with_bot(
        "Claude Code",
        session_id,
        Some("Opus (claude-code/opus)"),
        false,
        Some(&bot),
    );
    let b = engine_identity_note_with_bot(
        "Claude Code",
        session_id,
        Some("Opus (claude-code/opus)"),
        false,
        Some(&bot),
    );
    assert_eq!(a, b);
    assert!(
        !base.contains("manager bot, not a coder"),
        "non-bot identity note must stay free of bot charter"
    );
    assert_eq!(
        a.matches("parent_session_id:").count(),
        1,
        "bot identity note must not duplicate parent_session_id instructions"
    );
    assert!(a.contains(&format_bot_prompt_note_for(&bot, session_id, BotPromptTarget::External)));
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
    assert!(system_prompt.contains("Purpose: Watch deployments"));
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
        assert!(first.prompt.contains("Purpose: Monitor deploys"));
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
