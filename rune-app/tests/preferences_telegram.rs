//! The Telegram page of a personal bot: asking before unpairing, one request per press, and the
//! status that is re-read while the dialog is open.

mod prefs_support;

use mahcode_app::model::settings::types::{
    Command, PairedInfo, PersonalTelegramBot, PersonalTelegramStatus, Reply,
};
use prefs_support::*;

fn paired(name: Option<&str>) -> PersonalTelegramStatus {
    PersonalTelegramStatus {
        state: "connected".into(),
        enabled: true,
        bots: vec![PersonalTelegramBot {
            bot_id: "b1".into(),
            paired: name.map(|name| PairedInfo {
                name: name.into(),
                ..Default::default()
            }),
            ..Default::default()
        }],
        ..Default::default()
    }
}

fn read(status: PersonalTelegramStatus, asked_at: u64) -> Reply {
    Reply::Telegram {
        result: Ok(status),
        poll: Some(asked_at),
    }
}

fn unpairs(h: &Harness) -> usize {
    h.pref_cmds
        .iter()
        .filter(|c| matches!(c.command, Command::UnpairTelegram { .. }))
        .count()
}

#[test]
fn unpairing_asks_first_and_happens_once() {
    let mut h = Harness::new("prefs_tg_unpair", WIDE, single_bot(true), "bot-b1");
    h.click("overview-settings");
    let opening = h.rt.state.preferences.session.as_ref().unwrap().generation;
    h.deliver(opening, read(paired(Some("Sam")), 0));
    h.click("prefs-nav-0-5");
    for key in [
        "prefs-tg-disconnect",
        "prefs-tg-token",
        "prefs-tg-personal-enable",
    ] {
        assert!(h.rt.find(key).is_none(), "{key} is not in the web's dialog");
    }
    h.pref_cmds.clear();
    h.click("prefs-tg-unpair");
    assert_eq!(unpairs(&h), 0);
    // The question opens on Cancel, so a stray Return keeps the pairing.
    h.key(rune::Key::Enter);
    assert_eq!(unpairs(&h), 0);
    assert!(h.rt.find("prefs-tg-unpair-ask-confirm").is_none());

    h.click("prefs-tg-unpair");
    h.click("prefs-tg-unpair-ask-confirm");
    assert_eq!(unpairs(&h), 1);
    // The button behind is off until the daemon answers.
    h.click("prefs-tg-unpair");
    assert!(h.rt.find("prefs-tg-unpair-ask-confirm").is_none());

    // A status read from before the unpairing must not bring the person back.
    h.deliver(
        opening,
        Reply::Telegram {
            result: Ok(paired(None)),
            poll: None,
        },
    );
    h.deliver(opening, read(paired(Some("Sam")), 0));
    let ses = h.rt.state.preferences.session.as_ref().unwrap();
    let status = ses.telegram.status.as_ref().unwrap();
    assert!(status.bots[0].paired.is_none());
}

#[test]
fn the_status_is_read_again_while_the_dialog_is_open() {
    let mut h = Harness::new("prefs_tg_poll", WIDE, single_bot(true), "bot-b1");
    h.click("overview-settings");
    let opening = h.rt.state.preferences.session.as_ref().unwrap().generation;
    h.pref_cmds.clear();
    h.deliver(opening, read(paired(None), 0));
    h.serve();
    assert!(h.pref_cmds.iter().any(|c| matches!(
        c.command,
        Command::LoadTelegram { after, poll: 0 } if after.as_secs() == 10
    )));
    // After the dialog closes the chain ends.
    h.click("prefs-cancel");
    h.pref_cmds.clear();
    h.deliver(opening, read(paired(None), 0));
    h.serve();
    assert!(h.pref_cmds.is_empty());
}
