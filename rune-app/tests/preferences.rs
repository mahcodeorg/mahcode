//! Bot preferences tests in Rune's headless runtime with real pointer and keyboard events.

mod prefs_support;

use mahcode_app::model::overview::types::{Automation, Mailbox, MailboxInfo};
use mahcode_app::model::settings::types::{
    BotAccess, Command as PrefCommand, PersonalTelegramStatus, Refusal, Reply as PrefReply,
    SchedulePreview,
};
use prefs_support::*;
use serde_json::json;

#[test]
fn gear_button_opens_dialog_clean_and_save_disabled() {
    let mut h = Harness::new("prefs_clean_open", WIDE, single_bot(true), "bot-b1");
    h.click("overview-settings");
    let ses = h.rt.state.preferences.session.as_ref().unwrap();
    assert!(!ses.draft.is_dirty(), "clean bot must not start dirty");
    assert!(!ses.draft.can_save());
    h.pref_cmds.clear();
    h.click("prefs-save");
    assert!(
        !h.pref_cmds
            .iter()
            .any(|c| matches!(c.command, PrefCommand::PatchBot { .. }))
    );
}

#[test]
fn picking_avatar_sends_minimal_patch_and_error_keeps_draft() {
    let mut h = Harness::new("prefs_avatar_save", WIDE, single_bot(true), "bot-b1");
    h.click("overview-settings");
    let opening = h.rt.state.preferences.session.as_ref().unwrap().generation;
    h.click("prefs-nav-0-1"); // Avatar page
    h.click("prefs-avatar-avatar:205");
    h.pref_cmds.clear();
    h.click("prefs-save");

    let patch = h.pref_cmds.iter().find_map(|c| match &c.command {
        PrefCommand::PatchBot { patch, .. } => Some(patch.clone()),
        _ => None,
    });
    assert_eq!(patch, Some(json!({ "icon": "avatar:205" })));

    h.deliver(
        opening,
        PrefReply::BotPatched {
            bot_id: "b1".into(),
            result: Err(Refusal {
                status: 500,
                code: None,
                message: "Database locked".into(),
            }),
        },
    );
    let ses = h.rt.state.preferences.session.as_ref().unwrap();
    assert_eq!(ses.error.as_deref(), Some("Database locked"));
    assert_eq!(ses.draft.icon, "avatar:205");
}

#[test]
fn delete_confirmation_includes_folder_choice_for_personal_bot() {
    let mut h = Harness::new("prefs_delete_confirm", WIDE, single_bot(true), "bot-b1");
    h.click("overview-settings");
    for _ in 0..12 {
        h.rt.wheel(700.0, 400.0, -240.0);
    }
    h.settle();
    h.click("prefs-delete-open");
    assert!(
        h.rt.state
            .preferences
            .session
            .as_ref()
            .unwrap()
            .confirm_delete
    );
    for _ in 0..6 {
        h.rt.wheel(700.0, 400.0, -240.0);
    }
    h.settle();
    h.click("prefs-delete-folder");
    assert!(
        h.rt.state
            .preferences
            .session
            .as_ref()
            .unwrap()
            .delete_folder
    );
    h.pref_cmds.clear();
    h.click("prefs-delete-confirm");
    assert!(h.pref_cmds.iter().any(|c| matches!(
        &c.command,
        PrefCommand::DeleteBot {
            bot_id,
            delete_folder: true,
        } if bot_id == "b1"
    )));
}

#[test]
fn phone_switches_between_page_list_and_chosen_page() {
    let mut h = Harness::new("prefs_phone_nav", PHONE, single_bot(true), "bot-b1");
    h.click("overview-toggle");
    h.click("overview-settings");
    let ses = h.rt.state.preferences.session.as_ref().unwrap();
    assert!(!ses.phone_menu);

    h.click("prefs-phone-back");
    assert!(h.rt.state.preferences.session.as_ref().unwrap().phone_menu);

    h.click("prefs-nav-0-2"); // Utility model
    let ses = h.rt.state.preferences.session.as_ref().unwrap();
    assert!(!ses.phone_menu);
    assert_eq!(
        ses.page,
        mahcode_app::model::settings::SettingsPage::Utility
    );
}

#[test]
fn switch_and_checkbox_toggle_by_click() {
    let mut h = Harness::new("prefs_switch_click", WIDE, single_bot(true), "bot-b1");
    h.click("overview-settings");
    let before =
        h.rt.state
            .preferences
            .session
            .as_ref()
            .unwrap()
            .draft
            .context_enabled;
    h.click("prefs-keep-context");
    let after =
        h.rt.state
            .preferences
            .session
            .as_ref()
            .unwrap()
            .draft
            .context_enabled;
    assert_ne!(before, after);

    h.pref_cmds.clear();
    h.click("prefs-private-switch");
    assert!(h.pref_cmds.iter().any(|c| matches!(
        &c.command,
        PrefCommand::SetPrivate {
            bot_id,
            is_private: true,
            ..
        } if bot_id == "b1"
    )));
}

#[test]
fn mailbox_edits_do_not_leak_between_bots() {
    let mut h = Harness::new("prefs_no_leak", WIDE, two_project_bots(), "bot-a");
    h.click("overview-settings");
    let gen_a = h.rt.state.preferences.session.as_ref().unwrap().generation;
    h.deliver(
        gen_a,
        PrefReply::MailboxLoaded {
            bot_id: "a".into(),
            result: Ok(MailboxInfo {
                mailbox: Some(Mailbox {
                    enabled: false,
                    file: "docs/A.md".into(),
                    ..Default::default()
                }),
                email: Some("dev@example.com".into()),
                suggested_file: None,
            }),
        },
    );
    // Open Agent mailbox tab on Alpha and toggle it on.
    h.click("prefs-nav-0-4");
    h.click("prefs-mb-enabled");
    assert!(
        h.rt.state
            .preferences
            .session
            .as_ref()
            .unwrap()
            .mailbox
            .dirty()
    );
    // Cancel Alpha's dialog.
    h.click("prefs-cancel");
    assert!(h.rt.state.preferences.session.is_none());

    // Open Beta, change avatar, save.
    h.click("bot-b");
    h.click("overview-settings");
    assert!(
        !h.rt
            .state
            .preferences
            .session
            .as_ref()
            .unwrap()
            .mailbox
            .dirty(),
        "Beta must start with a fresh mailbox state"
    );
    h.click("prefs-nav-0-1");
    h.click("prefs-avatar-avatar:206");
    h.pref_cmds.clear();
    h.click("prefs-save");
    assert!(
        !h.pref_cmds
            .iter()
            .any(|c| matches!(c.command, PrefCommand::SaveMailbox { .. })),
        "Beta save must never send Alpha's mailbox"
    );
    assert!(h.pref_cmds.iter().any(|c| matches!(
        &c.command,
        PrefCommand::PatchBot { bot_id, patch }
        if bot_id == "b" && patch == &json!({ "icon": "avatar:206" })
    )));
}

#[test]
fn stale_replies_from_previous_opening_are_dropped() {
    let mut h = Harness::new("prefs_stale_replies", WIDE, two_project_bots(), "bot-a");
    h.click("overview-settings");
    let gen_a = h.rt.state.preferences.session.as_ref().unwrap().generation;
    h.click("prefs-cancel");

    h.click("bot-b");
    h.click("overview-settings");
    let gen_b = h.rt.state.preferences.session.as_ref().unwrap().generation;
    assert_ne!(gen_a, gen_b);

    // Deliver late replies of every kind from Alpha's opening.
    h.deliver(
        gen_a,
        PrefReply::Access {
            bot_id: "a".into(),
            result: Ok(BotAccess::default()),
        },
    );
    h.deliver(
        gen_a,
        PrefReply::MailboxLoaded {
            bot_id: "a".into(),
            result: Ok(MailboxInfo {
                mailbox: Some(Mailbox {
                    enabled: true,
                    file: "STALE.md".into(),
                    ..Default::default()
                }),
                email: None,
                suggested_file: None,
            }),
        },
    );
    h.deliver(
        gen_a,
        PrefReply::MailboxSaved {
            bot_id: "a".into(),
            result: Err(Refusal {
                status: 409,
                code: Some("mailbox_in_use".into()),
                message: "Stale conflict".into(),
            }),
        },
    );
    h.deliver(
        gen_a,
        PrefReply::SchedulesLoaded {
            bot_id: "a".into(),
            result: Ok(vec![Automation {
                id: "stale-sched".into(),
                name: "Stale".into(),
                ..Default::default()
            }]),
        },
    );
    h.deliver(
        gen_a,
        PrefReply::SchedulePreviewed {
            seq: 0,
            result: Ok(SchedulePreview {
                valid: true,
                description: Some("Stale".into()),
                ..Default::default()
            }),
        },
    );
    h.deliver(
        gen_a,
        PrefReply::Telegram {
            result: Ok(PersonalTelegramStatus {
                state: "connected".into(),
                ..Default::default()
            }),
            connect: false,
        },
    );
    h.deliver(
        gen_a,
        PrefReply::PrivateSet {
            bot_id: "a".into(),
            result: Err(Refusal {
                status: 500,
                code: None,
                message: "Stale private err".into(),
            }),
        },
    );

    // Beta's dialog must be completely untouched.
    let ses = h.rt.state.preferences.session.as_ref().unwrap();
    assert_eq!(ses.bot_id, "b");
    assert!(ses.mailbox.info.is_none());
    assert!(ses.mailbox.taken_by.is_none());
    assert!(ses.schedules.items.is_empty());
    assert!(ses.permissions.access.is_none());
    assert!(ses.telegram.status.is_none());
    assert!(ses.private_error.is_none());

    // BotPatched for Alpha still updates state.bots, without closing Beta's dialog.
    let mut updated_a = h.rt.state.bots[0].clone();
    updated_a.name = "Alpha Renamed".into();
    h.deliver(
        gen_a,
        PrefReply::BotPatched {
            bot_id: "a".into(),
            result: Ok(updated_a),
        },
    );
    assert!(
        h.rt.state
            .bots
            .iter()
            .any(|b| b.id == "a" && b.name == "Alpha Renamed")
    );
    assert_eq!(
        h.rt.state.preferences.session.as_ref().unwrap().bot_id,
        "b",
        "Beta dialog must stay open"
    );
}

#[test]
fn permissions_answers_pending_request_and_picks_sender() {
    use mahcode_app::model::settings::types::{FolderAccessRequest, PermissionInfo, SendOption};
    let mut h = Harness::new("prefs_perm_access", WIDE, single_bot(true), "bot-b1");
    h.click("overview-settings");
    let opening = h.rt.state.preferences.session.as_ref().unwrap().generation;
    h.deliver(
        opening,
        PrefReply::Permissions(Ok(vec![
            PermissionInfo {
                key: "files".into(),
                label: "Files".into(),
                default: true,
                ..Default::default()
            },
            PermissionInfo {
                key: "files_elsewhere".into(),
                label: "Files elsewhere".into(),
                requires: Some("files".into()),
                ..Default::default()
            },
        ])),
    );
    h.deliver(
        opening,
        PrefReply::Access {
            bot_id: "b1".into(),
            result: Ok(BotAccess {
                folder: Some("/tmp/fake-gardener".into()),
                folders: Vec::new(),
                requests: vec![FolderAccessRequest {
                    id: "req-1".into(),
                    bot_id: "b1".into(),
                    path: "/tmp/shared-notes".into(),
                    write: true,
                    reason: "Need to save meeting notes".into(),
                    status: "pending".into(),
                }],
                send_to: None,
                send_options: vec![SendOption {
                    bot_id: "helper".into(),
                    name: "Helper".into(),
                    icon: "avatar:204".into(),
                    color: "blue".into(),
                    kind: "personal".into(),
                }],
                telegram: false,
            }),
        },
    );
    h.click("prefs-nav-0-4"); // Permissions
    h.pref_cmds.clear();
    h.click("prefs-access-allow-req-1");
    assert!(h.pref_cmds.iter().any(|c| matches!(
        &c.command,
        PrefCommand::AnswerAccessRequest {
            bot_id,
            request_id,
            answer: "allow",
        } if bot_id == "b1" && request_id == "req-1"
    )));
    // Daemon responds, clearing access_busy.
    h.deliver(
        opening,
        PrefReply::Access {
            bot_id: "b1".into(),
            result: Ok(BotAccess {
                folder: Some("/tmp/fake-gardener".into()),
                folders: Vec::new(),
                requests: Vec::new(),
                send_to: None,
                send_options: vec![SendOption {
                    bot_id: "helper".into(),
                    name: "Helper".into(),
                    icon: "avatar:204".into(),
                    color: "blue".into(),
                    kind: "personal".into(),
                }],
                telegram: false,
            }),
        },
    );
    h.click("prefs-sender-helper");
    assert!(h.pref_cmds.iter().any(|c| matches!(
        &c.command,
        PrefCommand::SetAccessSendTo {
            bot_id,
            via_bot_id: Some(via),
        } if bot_id == "b1" && via == "helper"
    )));
}

#[test]
fn telegram_invite_renders_qr_matrix() {
    use mahcode_app::model::settings::types::{InviteInfo, PersonalTelegramBot};
    let mut h = Harness::new("prefs_tg_qr", WIDE, single_bot(true), "bot-b1");
    h.click("overview-settings");
    let opening = h.rt.state.preferences.session.as_ref().unwrap().generation;
    h.deliver(
        opening,
        PrefReply::Telegram {
            result: Ok(PersonalTelegramStatus {
                state: "connected".into(),
                enabled: true,
                bots: vec![PersonalTelegramBot {
                    bot_id: "b1".into(),
                    name: "Gardener".into(),
                    invite: Some(InviteInfo {
                        url: "https://t.me/example_bot?start=abc123".into(),
                        expires_at: 1_900_000_000,
                        qr: vec![
                            "1110111".into(),
                            "1010101".into(),
                            "1110111".into(),
                            "0001000".into(),
                            "1110101".into(),
                            "1010010".into(),
                            "1110111".into(),
                        ],
                    }),
                    ..Default::default()
                }],
                ..Default::default()
            }),
            connect: false,
        },
    );
    h.click("prefs-nav-0-5"); // Telegram
    assert!(h.rt.find("prefs-tg-qr").is_some());
}

#[test]
fn schedule_editor_timezone_search_and_once_calendar() {
    let mut h = Harness::new("prefs_sched_cal_tz", WIDE, single_bot(false), "bot-b1");
    h.click("overview-settings");
    h.click("prefs-nav-0-3"); // Schedules
    h.click("prefs-sched-add");

    // Searchable timezone dropdown.
    h.click("sched-ed-tz-btn");
    assert!(h.rt.find("sched-ed-tz-menu").is_some());
    h.click("sched-ed-tz-opt-Europe/Helsinki");
    assert_eq!(
        h.rt.state
            .preferences
            .session
            .as_ref()
            .unwrap()
            .schedules
            .editor
            .as_ref()
            .unwrap()
            .timezone
            .text,
        "Europe/Helsinki"
    );

    // Switch to Once mode and pick a date from the month calendar.
    h.click("sched-ed-mode");
    h.click("sched-ed-mode-opt-4"); // Once
    h.click("sched-ed-date-btn");
    assert!(h.rt.find("sched-ed-cal").is_some());
    h.click("sched-ed-cal-next");
    h.click("sched-ed-cal-day-15");
    let once =
        h.rt.state
            .preferences
            .session
            .as_ref()
            .unwrap()
            .schedules
            .editor
            .as_ref()
            .unwrap()
            .once_at
            .text
            .clone();
    assert!(once.contains("-02-15T"), "expected Feb 15, got {once}");
}
