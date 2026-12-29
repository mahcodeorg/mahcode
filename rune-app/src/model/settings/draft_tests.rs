use std::collections::BTreeMap;

use serde_json::json;

use super::draft::*;
use super::types::PermissionInfo;
use crate::model::overview::types::BotDetails;
use crate::model::types::Bot;

fn sample_bot(personal: bool) -> Bot {
    Bot {
        id: "bot-1".into(),
        session_id: "sess-1".into(),
        name: "Gardener".into(),
        description: "Waters ferns".into(),
        icon: "avatar:201".into(),
        color: "emerald".into(),
        status: "idle".into(),
        kind: if personal { "personal" } else { "project" }.into(),
        belongs_to: if personal { "Alex" } else { "" }.into(),
        details: BotDetails {
            project_id: "proj-1".into(),
            auto_compact_tokens: Some(300_000),
            auto_compact_on_idle: false,
            context_enabled: true,
            quota_resume_enabled: Some(false),
            compactor_model: None,
            keep_recent_turns: 3,
            utility: Some("general".into()),
            instructions: "Be kind to plants.".into(),
            permissions: BTreeMap::from([
                ("files".into(), true),
                ("files_elsewhere".into(), false),
                ("commands".into(), false),
            ]),
            telegram_enabled: if personal { None } else { Some(false) },
            telegram_important: if personal { None } else { Some(false) },
            telegram_emoji: String::new(),
            telegram_default_emoji: "🌿".into(),
            ..BotDetails::default()
        },
        ..Bot::default()
    }
}

#[test]
fn clean_draft_produces_empty_patch() {
    let draft = BotDraft::from_bot(&sample_bot(false));
    assert!(!draft.is_dirty());
    assert!(!draft.can_save());
    assert_eq!(draft.patch_json(), json!({}));

    let mut null_tokens_bot = sample_bot(false);
    null_tokens_bot.details.auto_compact_tokens = None;
    let null_draft = BotDraft::from_bot(&null_tokens_bot);
    assert!(!null_draft.is_dirty());
    assert_eq!(null_draft.patch_json(), json!({}));
}

#[test]
fn patch_contains_only_changed_fields() {
    let mut draft = BotDraft::from_bot(&sample_bot(false));
    draft.name = "  Botanist  ".into();
    draft.description = "  Waters   all   ferns ".into();
    draft.auto_compact_on_idle = true;

    assert!(draft.is_dirty());
    assert!(draft.can_save());
    assert_eq!(
        draft.patch_json(),
        json!({
            "name": "Botanist",
            "description": "Waters all ferns",
            "auto_compact_on_idle": true,
        })
    );
}

#[test]
fn empty_name_blocks_save() {
    let mut draft = BotDraft::from_bot(&sample_bot(false));
    draft.name = "   ".into();
    assert_eq!(draft.validation_error(), Some("Bot name cannot be empty."));
    assert!(!draft.can_save());
}

#[test]
fn personal_fields_and_telegram_fields_respect_bot_kind() {
    let mut project = BotDraft::from_bot(&sample_bot(false));
    project.belongs_to = "Ignored".into();
    project.permissions.insert("commands".into(), true);
    assert!(!project.is_dirty());
    project.telegram_enabled = true;
    project.telegram_emoji = "🌱".into();
    assert_eq!(
        project.patch_json(),
        json!({
            "telegram_enabled": true,
            "telegram_emoji": "🌱",
        })
    );

    let mut personal = BotDraft::from_bot(&sample_bot(true));
    personal.belongs_to = " Sam ".into();
    personal.telegram_enabled = true; // ignored for personal bots
    personal.permissions.insert("commands".into(), true);
    let patch = personal.patch_json();
    assert_eq!(patch["belongs_to"], "Sam");
    assert_eq!(patch["permissions"]["commands"], true);
    assert!(patch.get("telegram_enabled").is_none());
}

#[test]
fn sync_updates_untouched_fields_and_preserves_edited_ones() {
    let original = sample_bot(false);
    let mut draft = BotDraft::from_bot(&original);
    // User edits name and instructions only.
    draft.name = "My Gardener".into();
    draft.instructions = "Edited instructions.".into();

    // Elsewhere, description, icon, and auto_compact_on_idle change — and name also changes.
    let mut updated = original.clone();
    updated.name = "Remote Gardener".into();
    updated.description = "Remote description".into();
    updated.icon = "avatar:205".into();
    updated.details.auto_compact_on_idle = true;

    draft.sync_from_bot(&updated);

    // Edited fields stay as the user typed them.
    assert_eq!(draft.name, "My Gardener");
    assert_eq!(draft.instructions, "Edited instructions.");
    // Untouched fields follow the daemon.
    assert_eq!(draft.description, "Remote description");
    assert_eq!(draft.icon, "avatar:205");
    assert!(draft.auto_compact_on_idle);

    // The patch compares against the fresh baseline now.
    assert_eq!(
        draft.patch_json(),
        json!({
            "name": "My Gardener",
            "instructions": "Edited instructions.",
        })
    );
}

#[test]
fn utility_section_switch_resets_own_model_only_for_other_section() {
    let mut bot = sample_bot(false);
    bot.details.compactor_model = Some("provider/fast".into());
    let mut draft = BotDraft::from_bot(&bot);

    draft.pick_utility_section("private");
    assert_eq!(draft.utility, "private");
    assert_eq!(draft.compactor_model, None);

    draft.pick_utility_section("general");
    assert_eq!(draft.utility, "general");
    assert_eq!(draft.compactor_model.as_deref(), Some("provider/fast"));
}

#[test]
fn turns_clamp_and_slider_snaps() {
    assert_eq!(normalize_turns("0", 3), 1);
    assert_eq!(normalize_turns("99", 3), 20);
    assert_eq!(normalize_turns("abc", 5), 5);
    assert_eq!(snap_auto_compact_tokens(None), 300_000);
    assert_eq!(snap_auto_compact_tokens(Some(10_000)), 100_000);
    assert_eq!(snap_auto_compact_tokens(Some(230_000)), 250_000);
    assert_eq!(snap_auto_compact_tokens(Some(2_000_000)), 900_000);
}

#[test]
fn permission_toggle_turns_off_dependents() {
    let items = vec![
        PermissionInfo {
            key: "files".into(),
            default: true,
            ..Default::default()
        },
        PermissionInfo {
            key: "files_elsewhere".into(),
            requires: Some("files".into()),
            ..Default::default()
        },
    ];
    let perms = BTreeMap::from([("files".into(), true), ("files_elsewhere".into(), true)]);
    assert!(!is_locked(&perms));
    let next = toggle_permission(&perms, &items, "files", false);
    assert_eq!(next.get("files"), Some(&false));
    assert_eq!(next.get("files_elsewhere"), Some(&false));
    assert!(is_locked(&next));
}

#[test]
fn free_and_recording_models_detected() {
    assert!(records_text("kilo/nvidia/llama:free"));
    assert!(records_text("opencode-free/some-model"));
    assert!(!records_text("anthropic/claude-sonnet"));
    assert!(is_free_model("gateway/model-free"));
    assert!(is_free_model("provider/big-pickle"));
    assert!(!is_free_model("provider/freedom-pro"));
}
