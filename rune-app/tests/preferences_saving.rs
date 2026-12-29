//! What a save sends, and in which order, when the bot and its mailbox both changed.

mod prefs_support;

use mahcode_app::model::overview::types::{Mailbox, MailboxInfo};
use mahcode_app::model::settings::SettingsPage;
use mahcode_app::model::settings::types::{Command, Refusal, Reply};
use mahcode_app::model::types::Model;
use prefs_support::*;
use serde_json::{Value, json};

fn mailbox(mailbox: Option<Mailbox>) -> MailboxInfo {
    MailboxInfo {
        mailbox,
        email: Some("dev@example.com".into()),
        suggested_file: Some("docs/MAILBOX.md".into()),
    }
}

/// Alpha's dialog with a loaded mailbox, on the mailbox page.
fn opened(name: &str, info: MailboxInfo) -> (Harness, u64) {
    let mut h = Harness::new(name, WIDE, two_project_bots(), "bot-a");
    h.click("overview-settings");
    let opening = h.rt.state.preferences.session.as_ref().unwrap().generation;
    h.deliver(
        opening,
        Reply::MailboxLoaded {
            bot_id: "a".into(),
            result: Ok(info),
        },
    );
    h.click("prefs-nav-0-4");
    h.pref_cmds.clear();
    (h, opening)
}

fn patches(h: &Harness) -> Vec<Value> {
    h.pref_cmds
        .iter()
        .filter_map(|c| match &c.command {
            Command::PatchBot { patch, .. } => Some(patch.clone()),
            _ => None,
        })
        .collect()
}

fn mailbox_saves(h: &Harness) -> usize {
    h.pref_cmds
        .iter()
        .filter(|c| matches!(c.command, Command::SaveMailbox { .. }))
        .count()
}

#[test]
fn a_failed_mailbox_save_leaves_the_bot_unsaved_until_a_retry() {
    let (mut h, opening) = opened("prefs_mb_first", mailbox(None));
    h.click("prefs-mb-enabled");
    h.click("prefs-nav-0-1");
    h.click("prefs-avatar-avatar:208");
    h.click("prefs-save");
    h.click("prefs-save");
    assert_eq!(mailbox_saves(&h), 1, "a second press must not save twice");
    assert!(patches(&h).is_empty(), "the bot waits for the mailbox");

    h.deliver(
        opening,
        Reply::MailboxSaved {
            bot_id: "a".into(),
            result: Err(Refusal {
                status: 500,
                code: None,
                message: "Git remote unreachable".into(),
            }),
        },
    );
    h.serve();
    assert!(
        patches(&h).is_empty(),
        "a failed mailbox must not save the bot"
    );
    let ses = h.rt.state.preferences.session.as_ref().unwrap();
    assert_eq!(ses.page, SettingsPage::Mailbox);
    assert_eq!(ses.mailbox.error.as_deref(), Some("Git remote unreachable"));
    assert!(ses.mailbox.dirty() && ses.draft.is_dirty());

    h.click("prefs-save");
    h.deliver(
        opening,
        Reply::MailboxSaved {
            bot_id: "a".into(),
            result: Ok(mailbox(Some(Mailbox {
                enabled: true,
                file: "docs/MAILBOX.md".into(),
                ..Default::default()
            }))),
        },
    );
    h.serve();
    assert_eq!(mailbox_saves(&h), 2);
    assert_eq!(patches(&h), [json!({ "icon": "avatar:208" })]);
}

#[test]
fn switching_the_mailbox_back_sends_nothing() {
    let (mut h, _) = opened(
        "prefs_mb_back",
        mailbox(Some(Mailbox {
            enabled: true,
            file: "docs/A.md".into(),
            ..Default::default()
        })),
    );
    h.click("prefs-mb-enabled");
    h.click("prefs-mb-enabled");
    assert!(
        !h.rt
            .state
            .preferences
            .session
            .as_ref()
            .unwrap()
            .mailbox
            .dirty()
    );
}

#[test]
fn a_bot_without_a_mailbox_is_only_changed_by_switching_it_on() {
    let (mut h, _) = opened("prefs_mb_none", mailbox(None));
    h.click("prefs-mb-file");
    h.rt.ime(rune::Ime::Commit("x".into()));
    h.serve();
    assert!(
        !h.rt
            .state
            .preferences
            .session
            .as_ref()
            .unwrap()
            .mailbox
            .dirty()
    );
}

#[test]
fn a_bot_deleted_elsewhere_closes_its_dialog() {
    let (mut h, _) = opened("prefs_gone", mailbox(None));
    h.rt.update(|state, _| {
        state.bots.retain(|bot| bot.id != "a");
        let bots = state.bots.clone();
        state.preferences.sync_from_bots(&bots);
    });
    assert!(h.rt.state.preferences.session.is_none());
}

#[test]
fn a_private_bot_is_offered_no_recording_or_engine_model() {
    let mut h = Harness::new("prefs_utility_private", WIDE, single_bot(false), "bot-b1");
    h.rt.update(|state, _| {
        state.choices = [
            "anthropic/claude-sonnet",
            "opencode-free/demo",
            "claude-code/opus",
        ]
        .into_iter()
        .map(|id| Model {
            id: id.into(),
            ..Model::default()
        })
        .collect();
    });
    h.click("overview-settings");
    h.click("prefs-nav-0-2");
    h.click("prefs-utility-sec-private");
    h.click("prefs-utility-model-btn");
    let ses = h.rt.state.preferences.session.as_ref().unwrap();
    let offered: Vec<&str> = ses.utility_choices.iter().map(|m| m.id.as_str()).collect();
    assert_eq!(offered, ["anthropic/claude-sonnet"]);
    assert_eq!(
        h.rt.state.bots[0].selected_model, None,
        "the chat's model is not touched"
    );
}

#[test]
fn return_adds_a_line_to_the_instructions() {
    let mut h = Harness::new("prefs_return", WIDE, single_bot(false), "bot-b1");
    h.click("overview-settings");
    h.rt.wheel(700.0, 400.0, -3000.0);
    h.settle();
    h.click("prefs-instructions");
    let before = h.rt.state.preferences.session.as_ref().unwrap();
    let before = before.fields.instructions.text.clone();
    h.key(rune::Key::Enter);
    h.rt.ime(rune::Ime::Commit("second".into()));
    h.settle();
    let ses = h.rt.state.preferences.session.as_ref().unwrap();
    let text = &ses.fields.instructions.text;
    assert_eq!(text.len(), before.len() + "\nsecond".len());
    assert!(text.contains("\nsecond"), "{text:?}");
}

#[test]
fn tab_stays_in_the_dialog_and_escape_gives_focus_back() {
    let mut h = Harness::new("prefs_focus", WIDE, single_bot(false), "bot-b1");
    h.click("overview-settings");
    h.settle();
    for _ in 0..40 {
        h.key(rune::Key::Tab);
        let focus = h.rt.focused_key().unwrap_or_default().to_string();
        assert!(
            focus.starts_with("prefs"),
            "focus left the dialog: {focus:?}"
        );
    }
    h.key(rune::Key::Escape);
    h.settle();
    assert!(h.rt.state.preferences.session.is_none());
    assert_eq!(h.rt.focused_key().as_deref(), Some("overview-settings"));
}

/// Values the dialog has no control for, or could round, stay as saved.
#[test]
fn a_bot_with_unusual_values_is_left_alone() {
    let long = "Follow the greenhouse rules. ".repeat(2000);
    let odd = serde_json::json!([{
        "id": "b1", "session_id": "s1", "name": "Builder", "icon": "no-such-icon",
        "status": "idle", "kind": "project", "description": null,
        "instructions": long, "compactor_model": "gone/model", "compactor_prompt": null,
        "utility": null, "auto_compact_tokens": 123456, "keep_recent_turns": 17,
        "a_field_from_the_future": { "x": 1 }
    }]);
    let mut h = Harness::new("prefs_unusual", WIDE, odd, "bot-b1");
    h.click("overview-settings");
    for page in ["prefs-nav-0-1", "prefs-nav-0-2", "prefs-nav-0-0"] {
        h.click(page);
    }
    h.pref_cmds.clear();
    h.click("prefs-save");
    let ses = h.rt.state.preferences.session.as_ref().unwrap();
    assert!(!ses.draft.is_dirty(), "{:?}", ses.draft);
    assert!(
        !h.pref_cmds.iter().any(|c| matches!(
            c.command,
            mahcode_app::model::settings::types::Command::PatchBot { .. }
        )),
        "nothing was changed, so nothing is sent"
    );
}
