//! Personal Telegram bot list, per-bot pairing/invites, QR code, and voice messages line.

use rune::{El, TextEdit, Tx, col, el, row, text};

use crate::model::app_prefs::SettingsSection;
use crate::model::settings::telegram::TelegramPersonalAction;
use crate::model::settings::types::{Command, PersonalTelegramBot, PersonalTelegramStatus, Reply};
use crate::ui::State;
use crate::ui::kit::avatar as kit_avatar;
use crate::ui::kit::{self, Look, Theme, focusable, icons, radius, size, space};

use super::telegram::TelegramConfirm;

pub(super) fn qr_code(key: &str, rows: &[String]) -> El {
    let side = rows.len().max(1);
    let cell = (160.0 / side as f32).clamp(2.0, 6.0);
    let mut grid = col()
        .key(key.to_owned())
        .padding(8.0)
        .radius(radius::L)
        .fill(rune::Color::WHITE)
        .shrink_by(0.0)
        .role("img")
        .label("QR code that opens the bot in Telegram");
    for line in rows {
        let mut r = row();
        for ch in line.chars() {
            let dark = matches!(ch, '1' | '#' | 'X' | 'x');
            r = r.child(el().size(cell, cell).fill(if dark {
                rune::Color::BLACK
            } else {
                rune::Color::WHITE
            }));
        }
        grid = grid.child(r);
    }
    grid
}

fn personal_bot_row(
    theme: &Theme,
    bot: &PersonalTelegramBot,
    ready: bool,
    busy: bool,
    copied: bool,
    phone: bool,
) -> El {
    let avatar = kit_avatar::view(
        kit_avatar::Face {
            name: &bot.name,
            icon: &bot.icon,
            color: &bot.color,
            lively: false,
            mood: kit_avatar::Mood::Idle,
        },
        24.0,
        theme,
    );
    let header = row().w_full().gap(space::S).center_y().child(avatar).child(
        text(bot.name.clone())
            .font(theme.text(size::CARD, 550.0))
            .color(theme.fg)
            .truncate()
            .grow(1.0)
            .min_w(0.0),
    );

    let mut card = col()
        .key(format!("app-settings-tg-bot-{}", bot.bot_id))
        .w_full()
        .px(space::L)
        .py(space::M + 2.0)
        .gap(space::M)
        .child(header);

    if let Some(paired) = &bot.paired {
        let label = match &paired.username {
            Some(u) if !u.is_empty() => format!("Paired with {} (@{u})", paired.name),
            _ => format!("Paired with {}", paired.name),
        };
        let bot_id = bot.bot_id.clone();
        let bot_name = bot.name.clone();
        let paired_name = paired.name.clone();
        let unpair_btn = if busy {
            super::disabled_small_button(
                theme,
                &format!("app-settings-tg-unpair-{}", bot.bot_id),
                None,
                "Unpair",
            )
        } else {
            kit::button(
                theme,
                &format!("app-settings-tg-unpair-{}", bot.bot_id),
                "Unpair",
                move |s: &mut State| {
                    s.app_settings.telegram.confirm = Some(TelegramConfirm::UnpairPersonal {
                        bot_id: bot_id.clone(),
                        bot_name: bot_name.clone(),
                        paired_name: paired_name.clone(),
                    });
                },
            )
        };
        return card.child(
            row()
                .w_full()
                .gap(space::M)
                .center_y()
                .flex_wrap()
                .child(
                    text(label)
                        .font(theme.text(size::SMALL, 400.0))
                        .color(theme.muted)
                        .grow(1.0)
                        .min_w(0.0),
                )
                .child(unpair_btn),
        );
    }

    if let Some(invite) = &bot.invite {
        let url_copy = invite.url.clone();
        let url_open = invite.url.clone();
        let bot_id_copy = bot.bot_id.clone();
        let copy_btn = kit::small_button(
            theme,
            &format!("app-settings-tg-copy-{}", bot.bot_id),
            Some(if copied { &icons::CHECK } else { &icons::COPY }),
            if copied { "Copied" } else { "Copy" },
            Look::Quiet,
            move |s: &mut State, tx: &mut Tx| {
                tx.copy(url_copy.clone());
                s.app_settings.telegram.copied_bot_id = Some(bot_id_copy.clone());
            },
        );
        let open_btn = kit::small_button(
            theme,
            &format!("app-settings-tg-open-invite-{}", bot.bot_id),
            Some(&icons::EXTERNAL),
            "Open in Telegram",
            Look::Quiet,
            move |_: &mut State, tx: &mut Tx| {
                let _ = tx.open_url(&url_open);
            },
        );
        let mut info = col()
            .grow(1.0)
            .min_w(0.0)
            .gap(space::S)
            .child(
                text("Send this link to the person, or have them scan the code. They press Start in Telegram. To use it yourself, open it on your phone.")
                    .font(theme.text(size::SMALL, 400.0))
                    .color(theme.muted)
                    .wrap()
                    .w_full(),
            )
            .child(
                el()
                    .w_full()
                    .px(space::M)
                    .py(space::XS + 2.0)
                    .radius(radius::M)
                    .fill(theme.fg.alpha(0.05))
                    .child(
                        text(invite.url.clone())
                            .font(theme.mono(size::TINY))
                            .color(theme.fg)
                            .wrap()
                            .w_full(),
                    ),
            )
            .child(row().w_full().gap(space::S).flex_wrap().child(copy_btn).child(open_btn));
        if let Some(until) = crate::ui::time::day_of_seconds(invite.expires_at) {
            info = info.child(
                text(format!("Works once, until {until}."))
                    .font(theme.text(size::TINY, 400.0))
                    .color(theme.faint),
            );
        }
        let mut invite_box = if phone {
            col().w_full().gap(space::M).items_center()
        } else {
            row().w_full().gap(space::M).items_start()
        };
        if !invite.qr.is_empty() {
            invite_box = invite_box.child(qr_code(
                &format!("app-settings-tg-invite-qr-{}", bot.bot_id),
                &invite.qr,
            ));
        }
        card = card.child(invite_box.child(info));
    }

    let status_text = if bot.invite.is_some() {
        "Waiting for them to press Start."
    } else if ready {
        "Nobody is paired yet."
    } else {
        "Connect and switch on the personal bots’ Telegram bot to invite."
    };

    let mut actions = row().gap(space::S).shrink_by(0.0);
    if bot.invite.is_some() {
        let bot_id = bot.bot_id.clone();
        let cancel = if busy {
            super::disabled_small_button(
                theme,
                &format!("app-settings-tg-cancel-{}", bot.bot_id),
                None,
                "Cancel link",
            )
        } else {
            kit::button(
                theme,
                &format!("app-settings-tg-cancel-{}", bot.bot_id),
                "Cancel link",
                move |s: &mut State| {
                    s.run_telegram_personal(TelegramPersonalAction::CancelInvite(bot_id.clone()));
                },
            )
        };
        actions = actions.child(cancel);
    }
    let bot_id = bot.bot_id.clone();
    let invite_label = if bot.invite.is_some() {
        "New link"
    } else {
        "Invite"
    };
    let invite_look = if bot.invite.is_some() {
        Look::Quiet
    } else {
        Look::Accent
    };
    let invite_btn = if busy || !ready {
        super::disabled_small_button(
            theme,
            &format!("app-settings-tg-invite-{}", bot.bot_id),
            None,
            invite_label,
        )
    } else {
        kit::small_button(
            theme,
            &format!("app-settings-tg-invite-{}", bot.bot_id),
            None,
            invite_label,
            invite_look,
            move |s: &mut State| {
                s.run_telegram_personal(TelegramPersonalAction::Invite(bot_id.clone()));
            },
        )
    };
    actions = actions.child(invite_btn);

    card.child(
        row()
            .w_full()
            .gap(space::M)
            .center_y()
            .flex_wrap()
            .child(
                text(status_text)
                    .font(theme.text(size::SMALL, 400.0))
                    .color(theme.muted)
                    .grow(1.0)
                    .min_w(0.0),
            )
            .child(actions),
    )
}

pub(super) fn personal_bot_list(
    theme: &Theme,
    status: &PersonalTelegramStatus,
    busy: bool,
    copied_bot_id: Option<&str>,
    phone: bool,
) -> El {
    let ready = status.state != "not_connected" && status.enabled;
    let items: Vec<El> = if status.bots.is_empty() {
        vec![
            text("No personal bots yet. Create one in the Personal tab.")
                .font(theme.text(size::SMALL, 400.0))
                .color(theme.muted)
                .wrap()
                .w_full()
                .px(space::L)
                .py(space::M + 2.0),
        ]
    } else {
        status
            .bots
            .iter()
            .map(|bot| {
                let copied = copied_bot_id == Some(bot.bot_id.as_str());
                personal_bot_row(theme, bot, ready, busy, copied, phone)
            })
            .collect()
    };
    kit::settings_group(theme, "Who can chat", None, items)
}

pub(super) fn voice_messages_line(theme: &Theme, state: &str) -> El {
    let works = state == "ready";
    let control = if works {
        text("On")
            .font(theme.text(size::SMALL, 400.0))
            .color(theme.muted)
    } else {
        focusable(row(), theme)
            .key("app-settings-tg-voice-setup")
            .px(space::XS)
            .py(space::XS)
            .radius(radius::S)
            .role("button")
            .label("Set up speech recognition")
            .hover(theme.accent.alpha(0.08))
            .on_press(|s: &mut State| {
                s.select_app_settings_section(SettingsSection::Speech);
            })
            .child(
                text("Set up speech recognition")
                    .font(theme.text(size::SMALL, 500.0))
                    .color(theme.accent),
            )
    };
    kit::settings_group(
        theme,
        "Voice messages",
        None,
        vec![kit::setting_row(
            theme,
            "Telegram bots",
            Some(if works {
                "Bots understand them."
            } else {
                "Not working: speech recognition is not set up."
            }),
            Some(control),
        )],
    )
}

pub(in crate::ui) fn apply_reply(s: &mut State, reply: Reply) -> Option<Reply> {
    match reply {
        Reply::TelegramSystemLoaded { seq, result } => {
            let tg = &mut s.app_settings.telegram;
            if seq != tg.system_seq || !s.app_settings.open {
                return None;
            }
            tg.system_loading = false;
            match result {
                Ok(status) => {
                    tg.system_status = Some(status);
                    if !tg.system_failure_from_action {
                        tg.system_failure = None;
                    }
                }
                Err(err) => {
                    tg.system_failure = Some(err.message);
                    tg.system_failure_from_action = false;
                }
            }
            None
        }
        Reply::TelegramSystemActed {
            seq,
            is_test,
            is_connect,
            result,
        } => {
            let tg = &mut s.app_settings.telegram;
            if seq != tg.system_seq {
                return None;
            }
            tg.system_busy = false;
            tg.system_seq = tg.system_seq.wrapping_add(1);
            match result {
                Ok(status) => {
                    tg.system_status = Some(status);
                    tg.system_failure = None;
                    tg.system_failure_from_action = false;
                    if is_connect {
                        tg.system_token = TextEdit::default().secure();
                    }
                    if is_test {
                        tg.system_notice = Some("Test message sent.".to_owned());
                    }
                }
                Err(err) => {
                    tg.system_failure = Some(err.message);
                    tg.system_failure_from_action = true;
                    tg.system_loading = true;
                    let next_seq = tg.system_seq;
                    s.preferences
                        .send_global(Command::LoadTelegramSystem { seq: next_seq });
                }
            }
            None
        }
        Reply::TelegramPersonalGlobalLoaded { seq, result } => {
            let tg = &mut s.app_settings.telegram;
            if seq != tg.personal_seq || !s.app_settings.open {
                return None;
            }
            tg.personal_loading = false;
            match result {
                Ok(Some(status)) => {
                    tg.personal_status = Some(status);
                    if !tg.personal_failure_from_action {
                        tg.personal_failure = None;
                    }
                }
                Ok(None) => {}
                Err(err) => {
                    tg.personal_failure = Some(err.message);
                    tg.personal_failure_from_action = false;
                }
            }
            None
        }
        Reply::TelegramPersonalGlobalActed {
            seq,
            is_connect,
            result,
        } => {
            let tg = &mut s.app_settings.telegram;
            if seq != tg.personal_seq {
                return None;
            }
            tg.personal_busy = false;
            tg.personal_seq = tg.personal_seq.wrapping_add(1);
            match result {
                Ok(Some(status)) => {
                    tg.personal_status = Some(status);
                    tg.personal_failure = None;
                    tg.personal_failure_from_action = false;
                    if is_connect {
                        tg.personal_token = TextEdit::default().secure();
                    }
                }
                Ok(None) => {}
                Err(err) => {
                    tg.personal_failure = Some(err.message);
                    tg.personal_failure_from_action = true;
                    tg.personal_loading = true;
                    let next_seq = tg.personal_seq;
                    s.preferences
                        .send_global(Command::LoadTelegramPersonalGlobal { seq: next_seq });
                }
            }
            None
        }
        Reply::VoiceMessagesStateLoaded { seq, result } => {
            let tg = &mut s.app_settings.telegram;
            if seq != tg.voice_seq || !s.app_settings.open {
                return None;
            }
            if let Ok(state) = result {
                tg.voice_state = state;
            }
            None
        }
        other => Some(other),
    }
}
