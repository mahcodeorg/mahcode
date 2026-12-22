//! Tests for the mahcode engine identity notes.

use mahcode_core::SessionId;

use super::{
    BotPromptContext, BotPromptTarget, MEMORY_IDENTITY_NOTE, engine_identity_note,
    engine_identity_note_with_bot, format_bot_prompt_note, format_bot_prompt_note_for,
    model_change_note, model_display_label,
};
use crate::routes::AppState;

fn note(model: Option<&str>) -> String {
    engine_identity_note("Claude Code", SessionId::new(), model, false)
}

#[test]
fn identity_note_matches_brief_wording() {
    let session_id = SessionId::new();
    let expected_off = format!(
        "You are running inside a mahcode session through the Claude Code CLI.\n\
         mahcode is the client: it relays your messages and shows your output to the user on desktop, web and phone.\n\
         mahcode session id: {session_id} (this is the mahcode session id, not your own conversation id).\n\
         mahcode exposes an MCP server (local-mahcode) you can use to create, inspect and message mahcode sessions.\n\
         When you create mahcode sessions with local-mahcode create_session, pass parent_session_id: {session_id} so they are grouped under this session in the user's overview instead of cluttering the session list.\n\
         {}{}",
        mahcode_agent::system_prompts::TEMP_FILES_NOTE,
        mahcode_agent::system_prompts::IMAGE_DISPLAY_NOTE
    );
    assert_eq!(engine_identity_note("Claude Code", session_id, None, false), expected_off);

    let expected_on = format!(
        "You are running inside a mahcode session through the Claude Code CLI.\n\
         mahcode is the client: it relays your messages and shows your output to the user on desktop, web and phone.\n\
         mahcode session id: {session_id} (this is the mahcode session id, not your own conversation id).\n\
         mahcode exposes an MCP server (local-mahcode) you can use to create, inspect and message mahcode sessions.\n\
         When you create mahcode sessions with local-mahcode create_session, pass parent_session_id: {session_id} so they are grouped under this session in the user's overview instead of cluttering the session list.\n\
         {MEMORY_IDENTITY_NOTE}{}{}",
        mahcode_agent::system_prompts::TEMP_FILES_NOTE,
        mahcode_agent::system_prompts::IMAGE_DISPLAY_NOTE
    );
    assert_eq!(engine_identity_note("Claude Code", session_id, None, true), expected_on);
}

#[test]
fn identity_note_with_model_adds_the_model_line() {
    let text = note(Some("Opus (claude-code/opus)"));
    assert!(text.contains("Model: Opus (claude-code/opus)\n"));
    let without = note(None);
    assert!(!without.contains("Model:"), "no model line when model is None");
}

#[test]
fn identity_note_is_byte_stable_across_launches() {
    let session_id = SessionId::new();
    let a = engine_identity_note("Antigravity", session_id, Some("gemini (antigravity/gemini)"), true);
    let b = engine_identity_note("Antigravity", session_id, Some("gemini (antigravity/gemini)"), true);
    assert_eq!(a, b, "Claude prompt caching depends on byte-identical text");
    assert!(!a.contains("timestamp"), "no launch-varying content");
}

#[test]
fn model_change_note_matches_brief_wording() {
    assert_eq!(model_change_note("Opus (claude-code/opus)"), "[mahcode: the model for this session is now Opus (claude-code/opus)]");
}

#[test]
fn model_display_label_uses_catalog_name_and_strips_effort_suffix() {
    let state = crate::routes::AppState {
        db: std::sync::Arc::new(crate::db::Database::open_in_memory().unwrap()),
        transcript_mgr: std::sync::Arc::new(crate::TranscriptManager::new(std::path::PathBuf::from("/tmp"))),
        active_cancellations: std::sync::Arc::default(),
        child_controls: Default::default(),
        todo_tools: std::sync::Arc::default(),
        active_steers: std::sync::Arc::default(),
        active_migrations: Default::default(),
        permission_service: std::sync::Arc::new(crate::PermissionCoordinator::new()),
        provider: None,
        wirellm_url: None,
        wirellm_key: None,
        models: [("claude-code/opus".to_string(), crate::routes::ConfiguredModel { name: Some("Opus".to_string()), context_window_tokens: None, vision: None })]
            .into_iter()
            .collect(),
        discovered_models: std::sync::Arc::default(),
        default_model: None,
        max_provider_retries: 10,
        event_bus: Default::default(),
        relay: Default::default(),
        web_provider: std::sync::Arc::new(crate::web_provider::WebProvider::unavailable_for_tests()),
        antigravity_quota: crate::antigravity_quota::AntigravityQuotaCache::new(),
        opencode_quota: crate::opencode_quota::OpenCodeQuotaCache::new(),
        processes: crate::process_registry::ProcessRegistry::in_memory_for_tests(),
        terminals: std::sync::Arc::new(crate::terminals::TerminalRegistry::in_memory_for_tests()),
    };
    // Configured display name + effort suffix stripped.
    assert_eq!(model_display_label(&state, "claude-code/opus#high"), "Opus (claude-code/opus)");
    // No catalog entry: bare stripped id.
    assert_eq!(model_display_label(&state, "claude-code/sonnet:high"), "claude-code/sonnet");
}

#[test]
fn engine_display_names_come_from_the_engine_kind() {
    assert_eq!(crate::dispatch_external::ExternalEngineKind::ClaudeCode.display_name(), "Claude Code");
    assert_eq!(crate::dispatch_external::ExternalEngineKind::Codex.display_name(), "Codex");
    assert_eq!(crate::dispatch_external::ExternalEngineKind::Antigravity.display_name(), "Antigravity");
}

#[test]
fn bot_prompt_unifies_native_and_external_charter_without_duplication() {
    let session_id = SessionId::new();
    let bot = BotPromptContext {
        bot_id: "bot-42".into(),
        name: "Release Lead".into(),
        project_id: "proj-1".into(),
        project_name: "mahcode".into(),
        instructions: "Keep main green.".into(),
    };

    let shared_role = "Role: You are a manager bot, not a coder. Do not edit code or do repo implementation work directly — delegate coding and repo work to worker sessions.";
    let mcp_check = "Verify `local-mahcode` MCP is available and working";

    let native = format_bot_prompt_note(&bot, session_id);
    assert_eq!(
        native,
        format_bot_prompt_note_for(&bot, session_id, BotPromptTarget::Native)
    );
    assert!(native.contains(shared_role));
    assert!(native.contains(&format!("parent_session_id: {session_id}")));
    assert!(native.contains("workspace: \"new\""));
    assert!(native.contains("ttl_seconds: 86400"));
    assert!(!native.contains(mcp_check), "native runner does not need external MCP check");

    for engine in ["Claude Code", "Codex", "Antigravity"] {
        let external = engine_identity_note_with_bot(engine, session_id, None, true, Some(&bot));
        assert!(external.contains(shared_role), "{engine} missing shared manager role");
        assert!(external.contains(mcp_check), "{engine} missing MCP availability check");
        assert!(external.contains("ttl_seconds: 86400"), "{engine} missing default TTL");
        assert_eq!(
            external.matches("parent_session_id:").count(),
            1,
            "{engine} must not duplicate parent_session_id instructions"
        );
        assert_eq!(
            external.matches("create_session").count(),
            1,
            "{engine} must not duplicate create_session instructions"
        );
    }

    // External bot charter is strictly native charter plus the one MCP check line.
    let ext_charter = format_bot_prompt_note_for(&bot, session_id, BotPromptTarget::External);
    assert!(ext_charter.starts_with(&native));
    assert_eq!(ext_charter.lines().count(), native.lines().count() + 1);
}

// Keep AppState constructor fields in sync with routes.rs.
#[allow(dead_code)]
fn _state_type_guard(state: &AppState) {
    let _ = &state.models;
}
