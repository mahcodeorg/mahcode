use serde_json::json;

use super::status::{
    BotActivityState, BotAvatarNotice, BotStatusTone, SessionUiState, bot_activity_state,
    bot_avatar_notice, bot_counts_text, bot_role, bot_row_status, rollup_workspace_state,
    session_ui_state,
};
use crate::model::overview::types::Session;
use crate::model::types::Bot;

fn session(status: &str, unread: bool, attention: Option<&str>) -> Session {
    Session {
        status: status.into(),
        unread,
        attention: attention.map(|k| json!(k)),
        ..Default::default()
    }
}

#[test]
fn session_ui_state_follows_priority() {
    assert_eq!(
        session_ui_state(&session("running", true, Some("permission")), true),
        SessionUiState::NeedsYou
    );
    assert_eq!(
        session_ui_state(&session("running", true, None), true),
        SessionUiState::Working
    );
    assert_eq!(
        session_ui_state(&session("faulted", true, None), true),
        SessionUiState::Failed
    );
    assert_eq!(
        session_ui_state(&session("completed", true, None), true),
        SessionUiState::DoneUnread
    );
    assert_eq!(
        session_ui_state(&session("idle", true, None), false),
        SessionUiState::DoneUnread
    );
    assert_eq!(
        session_ui_state(&session("completed", false, None), true),
        SessionUiState::Done
    );
    assert_eq!(
        session_ui_state(&session("idle", false, None), true),
        SessionUiState::Done
    );
    assert_eq!(
        session_ui_state(&session("idle", false, None), false),
        SessionUiState::Idle
    );
}

#[test]
fn workspace_rollup_prefers_failed_over_working() {
    assert_eq!(rollup_workspace_state(&[]), SessionUiState::Idle);
    assert_eq!(
        rollup_workspace_state(&[SessionUiState::Working, SessionUiState::Failed]),
        SessionUiState::Failed
    );
    assert_eq!(
        rollup_workspace_state(&[SessionUiState::Working, SessionUiState::NeedsYou]),
        SessionUiState::NeedsYou
    );
    assert_eq!(
        rollup_workspace_state(&[SessionUiState::Idle, SessionUiState::DoneUnread]),
        SessionUiState::DoneUnread
    );
}

#[test]
fn bot_row_status_matches_web_precedence() {
    let mut bot = Bot::default();
    assert_eq!(bot_row_status(&bot, 0, false), None);

    bot.details.compacted_since_read = true;
    assert_eq!(
        bot_row_status(&bot, 0, false).map(|s| (s.label, s.tone)),
        Some(("Compacted".into(), BotStatusTone::Compacted))
    );

    bot.unread = true;
    assert_eq!(
        bot_row_status(&bot, 0, false).map(|s| (s.label, s.tone)),
        Some(("New reply".into(), BotStatusTone::Success))
    );
    assert_eq!(
        bot_avatar_notice(&bot, false),
        Some(BotAvatarNotice::Unread)
    );

    assert_eq!(
        bot_row_status(&bot, 2, false).map(|s| (s.label, s.tone)),
        Some(("Waiting".into(), BotStatusTone::Accent))
    );
    assert_eq!(
        bot_activity_state(&bot, 2, false),
        BotActivityState::Waiting
    );

    bot.status = "faulted".into();
    assert_eq!(
        bot_row_status(&bot, 2, false).map(|s| (s.label, s.tone)),
        Some(("Failed".into(), BotStatusTone::Danger))
    );

    bot.status = "running".into();
    assert_eq!(
        bot_row_status(&bot, 0, false).map(|s| (s.label, s.tone)),
        Some(("Working".into(), BotStatusTone::Accent))
    );
    assert_eq!(bot_avatar_notice(&bot, false), None);

    bot.attention = Some(json!("permission"));
    assert_eq!(
        bot_row_status(&bot, 0, false).map(|s| (s.label, s.tone)),
        Some(("Needs permission".into(), BotStatusTone::Working))
    );

    bot.compacting = true;
    bot.summarizing = true;
    assert_eq!(
        bot_row_status(&bot, 0, false).map(|s| (s.label, s.tone)),
        Some(("Summarizing".into(), BotStatusTone::Accent))
    );
}

#[test]
fn bot_role_and_counts() {
    let mut bot = Bot::default();
    assert_eq!(bot_role(&bot), None);
    bot.details.instructions = "# Heading\n\n- **Plan** and review `code`".into();
    assert_eq!(bot_role(&bot).as_deref(), Some("Plan and review code"));
    bot.description = "  Maintains docs \nSecond line".into();
    assert_eq!(bot_role(&bot).as_deref(), Some("Maintains docs"));

    assert_eq!(bot_counts_text(0, 0), "");
    assert_eq!(bot_counts_text(1, 0), "1 session");
    assert_eq!(bot_counts_text(2, 1), "2 sessions · 1 schedule");
    assert_eq!(bot_counts_text(0, 3), "3 schedules");
}

/// The cases of the web's `botRowModel.test.ts` that the test above leaves out.
#[test]
fn compacting_and_quota_take_their_web_places() {
    let label = |bot: &Bot, compacting| bot_row_status(bot, 0, compacting).map(|s| s.label);
    let mut bot = Bot {
        status: "running".into(),
        attention: Some(json!("permission")),
        unread: true,
        ..Default::default()
    };
    assert_eq!(label(&bot, true).as_deref(), Some("Compacting…"));
    bot.compacting = true;
    assert_eq!(label(&bot, false).as_deref(), Some("Compacting…"));

    let mut blocked = Bot {
        status: "faulted".into(),
        ..Default::default()
    };
    blocked.details.quota_blocked = Some(json!({}));
    assert_eq!(
        bot_row_status(&blocked, 0, false).map(|s| (s.label, s.tone)),
        Some(("Quota limit".into(), BotStatusTone::Warn))
    );
    blocked.status = "running".into();
    assert_eq!(label(&blocked, false).as_deref(), Some("Working"));
    blocked.attention = Some(json!("permission"));
    assert_eq!(label(&blocked, false).as_deref(), Some("Needs permission"));
}
