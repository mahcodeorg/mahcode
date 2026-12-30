//! Polling, wake-deadline, and token-clearing tests for Telegram settings.

use mahcode_app::model::app_prefs::{FontSizePref, SettingsSection};
use mahcode_app::model::settings::types::{Command, Reply, StampedReply};
use serde_json::json;

use super::settings_telegram::{Harness, WIDE, fixtures};

fn frames_asked_for(h: &mut Harness, secs: f64) -> (usize, usize) {
    let mut anim = 0;
    let mut wake = 0;
    let vsyncs = (secs * 60.0) as usize;
    for _ in 1..=vsyncs {
        let t = h.rt.clock() + 1.0 / 60.0;
        let a = h.rt.animating();
        let w = h.rt.wake_deadline().is_some_and(|d| d <= t + 1e-9);
        if a {
            anim += 1;
        }
        if w {
            wake += 1;
        }
        if a || w {
            h.rt.frame(1.0 / 60.0);
        } else {
            h.rt.frame(0.0);
        }
    }
    (anim, wake)
}

#[test]
fn telegram_action_during_load_does_not_stall_polling() {
    let sys = json!({
        "state": "linked",
        "enabled": true,
        "can_manage": true,
        "bot": { "name": "My Mahcode", "username": "my_mahcode_bot" },
        "accounts": [{ "user_id": "7", "name": "Ada", "username": "ada", "linked_at": 1700000000 }],
        "link": null,
        "error": null
    });
    let per = json!({
        "state": "connected",
        "enabled": true,
        "can_manage": true,
        "bot": { "name": "Personal Bot", "username": "personal_mahcode_bot" },
        "accounts": [],
        "link": null,
        "error": null,
        "bots": []
    });
    let source = fixtures(
        "tg_action_during_load",
        sys.clone(),
        per.clone(),
        None,
        None,
    );
    let mut h = Harness::new(source, WIDE, true, FontSizePref::Default);

    // Start a fresh load while the previous status is still visible.
    h.rt.update(|state, _| state.load_telegram_settings());
    h.settle();
    let mut sys_load_seq = None;
    let mut per_load_seq = None;
    while let Ok(cmd) = h.pref_rx.try_recv() {
        match cmd.command {
            Command::LoadTelegramSystem { seq } => sys_load_seq = Some(seq),
            Command::LoadTelegramPersonalGlobal { seq } => per_load_seq = Some(seq),
            _ => {}
        }
    }
    let sys_load_seq = sys_load_seq.expect("system load command");
    let per_load_seq = per_load_seq.expect("personal load command");

    // Fire system and personal actions before the loads reply.
    h.rt.click("app-settings-tg-sys-test");
    h.rt.wheel(500.0, 300.0, -800.0);
    h.settle();
    h.rt.click("app-settings-tg-per-enabled");
    h.settle();
    let mut sys_act_seq = None;
    let mut per_act_seq = None;
    while let Ok(cmd) = h.pref_rx.try_recv() {
        match cmd.command {
            Command::RunTelegramSystem { seq, .. } => sys_act_seq = Some(seq),
            Command::RunTelegramPersonalGlobal { seq, .. } => per_act_seq = Some(seq),
            _ => {}
        }
    }
    let sys_act_seq = sys_act_seq.expect("system action command");
    let per_act_seq = per_act_seq.expect("personal action command");

    // Deliver both the stale load replies and the action replies.
    let sys_parsed: mahcode_app::model::settings::telegram::TelegramStatus =
        serde_json::from_value(sys).unwrap();
    let per_parsed: mahcode_app::model::settings::types::PersonalTelegramStatus =
        serde_json::from_value(per).unwrap();
    h.rt.update(|state, _| {
        state.apply_preferences(StampedReply {
            generation: state.generation,
            reply: Reply::TelegramSystemLoaded {
                seq: sys_load_seq,
                result: Ok(sys_parsed.clone()),
            },
        });
        state.apply_preferences(StampedReply {
            generation: state.generation,
            reply: Reply::TelegramPersonalGlobalLoaded {
                seq: per_load_seq,
                result: Ok(Some(per_parsed.clone())),
            },
        });
        state.apply_preferences(StampedReply {
            generation: state.generation,
            reply: Reply::TelegramSystemActed {
                seq: sys_act_seq,
                is_test: false,
                is_connect: false,
                result: Ok(sys_parsed),
            },
        });
        state.apply_preferences(StampedReply {
            generation: state.generation,
            reply: Reply::TelegramPersonalGlobalActed {
                seq: per_act_seq,
                is_connect: false,
                result: Ok(Some(per_parsed)),
            },
        });
    });
    h.settle();
    while h.pref_rx.try_recv().is_ok() {}

    // Advance the clock past the 10 s slow poll interval and verify both polls fire again.
    for _ in 0..11 {
        h.rt.frame(1.0);
    }
    let mut polled_sys = false;
    let mut polled_per = false;
    while let Ok(cmd) = h.pref_rx.try_recv() {
        match cmd.command {
            Command::LoadTelegramSystem { .. } => polled_sys = true,
            Command::LoadTelegramPersonalGlobal { .. } => polled_per = true,
            _ => {}
        }
    }
    assert!(
        polled_sys,
        "system polling stalled after action during load"
    );
    assert!(
        polled_per,
        "personal polling stalled after action during load"
    );
}

#[test]
fn telegram_pending_load_past_poll_deadline_does_not_spin_frames() {
    let sys = json!({
        "state": "linked",
        "enabled": true,
        "can_manage": true,
        "bot": { "name": "My Mahcode", "username": "my_mahcode_bot" },
        "accounts": [],
        "link": null,
        "error": null
    });
    let per = json!({
        "state": "connected",
        "enabled": true,
        "can_manage": true,
        "bot": { "name": "Personal Bot", "username": "personal_mahcode_bot" },
        "accounts": [],
        "link": null,
        "error": null,
        "bots": []
    });
    let source = fixtures("tg_no_spin", sys.clone(), per.clone(), None, None);
    let mut h = Harness::new(source, WIDE, true, FontSizePref::Default);

    // Start a load (no spinner shown while existing status is displayed) and advance past the
    // 10 s poll deadline without replying.
    h.rt.update(|state, _| state.load_telegram_settings());
    h.settle();
    while h.pref_rx.try_recv().is_ok() {}
    for _ in 0..11 {
        h.rt.frame(1.0);
    }
    let (anim, wake) = frames_asked_for(&mut h, 2.0);
    assert!(
        wake <= 2,
        "pending telegram load past poll deadline asked for wake={wake} anim={anim} frames in 2 s"
    );

    // Deliver the replies and verify polling resumes on the next interval.
    let sys_parsed: mahcode_app::model::settings::telegram::TelegramStatus =
        serde_json::from_value(sys).unwrap();
    let per_parsed: mahcode_app::model::settings::types::PersonalTelegramStatus =
        serde_json::from_value(per).unwrap();
    h.rt.update(|state, _| {
        let sys_seq = state.app_settings.telegram.system_seq;
        let per_seq = state.app_settings.telegram.personal_seq;
        state.apply_preferences(StampedReply {
            generation: state.generation,
            reply: Reply::TelegramSystemLoaded {
                seq: sys_seq,
                result: Ok(sys_parsed),
            },
        });
        state.apply_preferences(StampedReply {
            generation: state.generation,
            reply: Reply::TelegramPersonalGlobalLoaded {
                seq: per_seq,
                result: Ok(Some(per_parsed)),
            },
        });
    });
    h.settle();
    while h.pref_rx.try_recv().is_ok() {}
    for _ in 0..11 {
        h.rt.frame(1.0);
    }
    let mut polled_sys = false;
    let mut polled_per = false;
    while let Ok(cmd) = h.pref_rx.try_recv() {
        match cmd.command {
            Command::LoadTelegramSystem { .. } => polled_sys = true,
            Command::LoadTelegramPersonalGlobal { .. } => polled_per = true,
            _ => {}
        }
    }
    assert!(polled_sys, "system polling did not resume after reply");
    assert!(polled_per, "personal polling did not resume after reply");
}

#[test]
fn telegram_tokens_stay_after_failed_connect_but_clear_on_leave() {
    let off_sys = json!({
        "state": "not_connected",
        "enabled": true,
        "can_manage": true,
        "bot": null,
        "accounts": [],
        "link": null,
        "error": null
    });
    let off_per = json!({
        "state": "not_connected",
        "enabled": true,
        "can_manage": true,
        "bot": null,
        "accounts": [],
        "link": null,
        "error": null,
        "bots": []
    });
    let source = fixtures("tg_token_clear", off_sys, off_per, None, None);
    let mut h = Harness::new(source, WIDE, true, FontSizePref::Default);

    h.rt.update(|state, _| {
        state.app_settings.telegram.system_token.text = "123:SYS".to_owned();
        state.app_settings.telegram.personal_token.text = "456:PER".to_owned();
    });
    h.settle();
    h.rt.click("app-settings-tg-sys-connect-btn");
    h.rt.wheel(500.0, 300.0, -800.0);
    h.settle();
    h.rt.click("app-settings-tg-per-connect-btn");
    h.settle();

    let mut sys_seq = None;
    let mut per_seq = None;
    while let Ok(cmd) = h.pref_rx.try_recv() {
        match cmd.command {
            Command::RunTelegramSystem { seq, .. } => sys_seq = Some(seq),
            Command::RunTelegramPersonalGlobal { seq, .. } => per_seq = Some(seq),
            _ => {}
        }
    }
    h.rt.update(|state, _| {
        state.apply_preferences(StampedReply {
            generation: state.generation,
            reply: Reply::TelegramSystemActed {
                seq: sys_seq.unwrap(),
                is_test: false,
                is_connect: true,
                result: Err(mahcode_app::model::settings::types::Refusal {
                    status: 400,
                    code: None,
                    message: "bad token".to_owned(),
                }),
            },
        });
        state.apply_preferences(StampedReply {
            generation: state.generation,
            reply: Reply::TelegramPersonalGlobalActed {
                seq: per_seq.unwrap(),
                is_connect: true,
                result: Err(mahcode_app::model::settings::types::Refusal {
                    status: 400,
                    code: None,
                    message: "bad token".to_owned(),
                }),
            },
        });
    });
    h.settle();
    h.rt.update(|state, _| {
        assert_eq!(state.app_settings.telegram.system_token.text, "123:SYS");
        assert_eq!(state.app_settings.telegram.personal_token.text, "456:PER");
        state.select_app_settings_section(SettingsSection::General);
        assert!(state.app_settings.telegram.system_token.text.is_empty());
        assert!(state.app_settings.telegram.personal_token.text.is_empty());
    });
}
