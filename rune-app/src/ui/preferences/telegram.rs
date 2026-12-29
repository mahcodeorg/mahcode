//! The Telegram page:
//! - For project bots: enable switch, important events switch, emoji field.
//! - For personal bots: connection status, masked token field (`rune::secret_input`), invite/cancel/unpair.

use super::OpenSession;

use rune::{El, col, row, secret_input, text};

use crate::model::settings::draft::BotDraft;
use crate::model::settings::types::Command;
use crate::model::types::Bot;
use crate::ui::State;
use crate::ui::kit::{self, Look, TextField, Theme, Tone, radius, size, space};

pub fn view(ses: &OpenSession, bot: &Bot, draft: &BotDraft, theme: &Theme) -> El {
    if draft.personal {
        personal_view(ses, bot, theme)
    } else {
        project_view(ses, bot, draft, theme)
    }
}

fn project_view(ses: &OpenSession, bot: &Bot, draft: &BotDraft, theme: &Theme) -> El {
    let p = ses;
    let group = kit::settings_group(
        theme,
        "Messages",
        None,
        vec![
            kit::checkbox_row(
                theme,
                "prefs-tg-enabled",
                "Telegram",
                Some(
                    "List this bot in Telegram and let it send and receive messages and files. Its questions and permission requests can be answered there.",
                ),
                draft.telegram_enabled,
                p.saving,
                |s: &mut State| {
                    if let Some(d) = s.preferences.session.as_mut().map(|ses| &mut ses.draft) {
                        d.telegram_enabled = !d.telegram_enabled;
                    }
                },
            ),
            kit::checkbox_row(
                theme,
                "prefs-tg-important",
                "Also message me about important events",
                Some(
                    "The bot may write on its own when something matters while you are away, and its questions and permission requests are sent even when you started the work here.",
                ),
                draft.telegram_important,
                p.saving || !draft.telegram_enabled,
                |s: &mut State| {
                    if let Some(d) = s.preferences.session.as_mut().map(|ses| &mut ses.draft) {
                        d.telegram_important = !d.telegram_important;
                    }
                },
            ),
            kit::setting_row(
                theme,
                "Emoji",
                Some("Shown before the bot's name. Empty uses the one matching its avatar."),
                Some(col().w(96.0).child(kit::text_field(
                    theme,
                    TextField {
                        key: "prefs-tg-emoji",
                        label: None,
                        value: &p.fields.telegram_emoji,
                        placeholder: &bot.details.telegram_default_emoji,
                        hint: None,
                        error: None,
                        max_len: Some(16),
                        mono: false,
                        disabled: p.saving,
                        edit: |s: &mut State| {
                            &mut s
                                .preferences
                                .session
                                .as_mut()
                                .unwrap()
                                .fields
                                .telegram_emoji
                        },
                        changed: |s: &mut State, _| s.preferences.sync_draft_from_fields(),
                    },
                ))),
            ),
        ],
    );

    col()
        .w_full()
        .gap(space::XL)
        .child(kit::section_header(
            theme,
            "Telegram",
            Some("Chat with this bot from your linked Telegram account."),
        ))
        .child(group)
}

fn personal_view(ses: &OpenSession, bot: &Bot, theme: &Theme) -> El {
    let tg = &ses.telegram;
    let mut out = col().w_full().gap(space::L).child(kit::section_header(
        theme,
        "Telegram",
        Some("Let one person chat with this bot from Telegram. You can read the chat here in the app."),
    ));

    if let Some(err) = &tg.error {
        out = out.child(kit::notice(
            theme,
            "prefs-tg-err",
            Tone::Danger,
            err.clone(),
        ));
    }
    if let Some(err) = &tg.connect_error {
        out = out.child(kit::notice(
            theme,
            "prefs-tg-connect-err",
            Tone::Danger,
            err.clone(),
        ));
    }

    let Some(status) = &tg.status else {
        if tg.error.is_none() {
            out = out.child(kit::notice(
                theme,
                "prefs-tg-loading",
                Tone::Neutral,
                "Loading…",
            ));
        }
        return out;
    };

    if status.state == "not_connected" {
        let token_box = kit::settings_group(
            theme,
            "Connect bot",
            None,
            vec![
                col()
                    .w_full()
                    .padding(space::L)
                    .gap(space::M)
                    .child(
                        text("First connect the personal bots' Telegram bot. The token is hidden while typing and is never shown again or saved locally.")
                            .font(theme.text(size::SMALL, 400.0))
                            .color(theme.muted)
                            .wrap()
                            .w_full(),
                    )
                    .child(
                        row()
                            .w_full()
                            .h(38.0)
                            .px(space::M)
                            .center_y()
                            .radius(radius::L)
                            .fill(theme.fg.alpha(0.04))
                            .border(1.0, theme.border)
                            .child(
                                secret_input(&tg.token, theme.mono(size::UI))
                                    .key("prefs-tg-token")
                                    .placeholder(" Bot token", theme.faint)
                                    .color(theme.fg)
                                    .caret_color(theme.accent)
                                    .label("Telegram bot token")
                                    .grow(1.0)
                                    .min_w(0.0)
                                    .on_secret_edit(|s: &mut State| {
                                        &mut s.preferences.session.as_mut().unwrap().telegram.token
                                    }),
                            ),
                    )
                    .child(
                        row().justify_end().child(
                            kit::small_button(
                                theme,
                                "prefs-tg-connect",
                                None,
                                if tg.busy { "Connecting…" } else { "Connect" },
                                Look::Accent,
                                |s: &mut State| {
                                    let token = s.preferences.session.as_mut().unwrap().telegram.token.expose_secret(|t| t.to_owned());
                                    // Clear from UI memory immediately before dispatching.
                                    s.preferences.session.as_mut().unwrap().telegram.token.clear();
                                    if !token.trim().is_empty() {
                                        s.preferences.session.as_mut().unwrap().telegram.busy = true;
                                        s.preferences.session.as_mut().unwrap().telegram.connect_error = None;
                                        s.preferences.send(Command::ConnectTelegram {
                                            token: token.trim().to_owned(),
                                        });
                                    }
                                },
                            )
                            .h(32.0)
                            .disabled(tg.busy),
                        ),
                    ),
            ],
        );
        return out.child(token_box);
    }

    let enabled = status.enabled;
    out = out.child(kit::settings_group(
        theme,
        "Connection",
        None,
        vec![kit::setting_row(
            theme,
            "Personal bots' Telegram bot",
            Some(if enabled {
                "Connected and enabled."
            } else {
                "Connected, currently paused."
            }),
            Some(
                row()
                    .gap(space::M)
                    .center_y()
                    .child(kit::switch(
                        theme,
                        "prefs-tg-personal-enable",
                        "Telegram enabled",
                        enabled,
                        tg.busy,
                        move |s: &mut State| {
                            s.preferences.session.as_mut().unwrap().telegram.busy = true;
                            s.preferences
                                .send(Command::SetTelegramEnabled { enabled: !enabled });
                        },
                    ))
                    .child(kit::small_button(
                        theme,
                        "prefs-tg-disconnect",
                        None,
                        "Disconnect",
                        Look::Quiet,
                        |s: &mut State| {
                            s.preferences.session.as_mut().unwrap().telegram.busy = true;
                            s.preferences.send(Command::DisconnectTelegram);
                        },
                    )),
            ),
        )],
    ));

    if let Some(tg_bot) = status.bots.iter().find(|b| b.bot_id == bot.id) {
        let ready = status.state != "not_connected" && status.enabled;
        let bot_id = bot.id.clone();
        let pairing = if let Some(paired) = &tg_bot.paired {
            let mut inner = col().w_full().padding(space::L).gap(space::S).child(
                row()
                    .w_full()
                    .gap(space::M)
                    .center_y()
                    .child(
                        text(match &paired.username {
                            Some(u) => format!("Paired with {} (@{u})", paired.name),
                            None => format!("Paired with {}", paired.name),
                        })
                        .font(theme.text(size::UI, 500.0))
                        .color(theme.fg)
                        .grow(1.0)
                        .min_w(0.0),
                    )
                    .child(kit::small_button(
                        theme,
                        "prefs-tg-unpair",
                        None,
                        "Unpair",
                        Look::Danger,
                        |s: &mut State| {
                            s.preferences
                                .session
                                .as_mut()
                                .unwrap()
                                .telegram
                                .unpair_confirm = true
                        },
                    )),
            );
            if tg.unpair_confirm {
                let unpair_id = bot_id.clone();
                inner = inner.child(kit::notice_box(
                    theme,
                    "prefs-tg-unpair-box",
                    Tone::Danger,
                    col()
                        .gap(space::S)
                        .child(
                            text(format!(
                                "Unpair {}? They can no longer reach {}.",
                                paired.name, bot.name
                            ))
                            .font(theme.text(size::SMALL, 450.0))
                            .color(theme.danger)
                            .wrap()
                            .w_full(),
                        )
                        .child(
                            row()
                                .gap(space::S)
                                .child(kit::small_button(
                                    theme,
                                    "prefs-tg-unpair-cancel",
                                    None,
                                    "Cancel",
                                    Look::Quiet,
                                    |s: &mut State| {
                                        s.preferences
                                            .session
                                            .as_mut()
                                            .unwrap()
                                            .telegram
                                            .unpair_confirm = false
                                    },
                                ))
                                .child(kit::small_button(
                                    theme,
                                    "prefs-tg-unpair-confirm",
                                    None,
                                    "Confirm unpair",
                                    Look::Danger,
                                    move |s: &mut State| {
                                        s.preferences.session.as_mut().unwrap().telegram.busy =
                                            true;
                                        s.preferences.send(Command::UnpairTelegram {
                                            bot_id: unpair_id.clone(),
                                        });
                                    },
                                )),
                        ),
                ));
            }
            inner
        } else {
            let mut inner = col().w_full().padding(space::L).gap(space::M);
            if let Some(invite) = &tg_bot.invite {
                let mut invite_col = col().grow(1.0).min_w(0.0).gap(space::S).child(
                    text("Send this single-use link to the person, or have them scan the code. They press Start in Telegram.")
                        .font(theme.text(size::SMALL, 400.0))
                        .color(theme.muted)
                        .wrap()
                        .w_full(),
                );
                invite_col = invite_col.child(
                    row()
                        .w_full()
                        .px(space::M)
                        .py(space::S)
                        .radius(radius::M)
                        .fill(theme.fg.alpha(0.05))
                        .child(
                            text(invite.url.clone())
                                .font(theme.mono(size::SMALL))
                                .color(theme.fg)
                                .selectable(true)
                                .wrap()
                                .w_full(),
                        ),
                );
                if !invite.qr.is_empty() {
                    inner = inner.child(
                        row()
                            .w_full()
                            .gap(space::L)
                            .items_start()
                            .flex_wrap()
                            .child(qr_code(&invite.qr))
                            .child(invite_col),
                    );
                } else {
                    inner = inner.child(invite_col);
                }
            }
            let cancel_id = bot_id.clone();
            let invite_id = bot_id.clone();
            let mut actions = row().gap(space::S);
            if tg_bot.invite.is_some() {
                actions = actions.child(kit::small_button(
                    theme,
                    "prefs-tg-cancel-invite",
                    None,
                    "Cancel link",
                    Look::Quiet,
                    move |s: &mut State| {
                        s.preferences.session.as_mut().unwrap().telegram.busy = true;
                        s.preferences.send(Command::CancelInviteTelegram {
                            bot_id: cancel_id.clone(),
                        });
                    },
                ));
            }
            actions = actions.child(
                kit::small_button(
                    theme,
                    "prefs-tg-invite",
                    None,
                    if tg_bot.invite.is_some() {
                        "New link"
                    } else {
                        "Invite"
                    },
                    Look::Accent,
                    move |s: &mut State| {
                        s.preferences.session.as_mut().unwrap().telegram.busy = true;
                        s.preferences.send(Command::InviteTelegram {
                            bot_id: invite_id.clone(),
                        });
                    },
                )
                .disabled(tg.busy || !ready)
                .opacity(if tg.busy || !ready { 0.5 } else { 1.0 }),
            );
            inner.child(
                row()
                    .w_full()
                    .gap(space::M)
                    .center_y()
                    .child(
                        text(if tg_bot.invite.is_some() {
                            "Waiting for them to press Start."
                        } else if ready {
                            "Nobody is paired yet."
                        } else {
                            "Switch on the personal bots' Telegram bot to invite."
                        })
                        .font(theme.text(size::SMALL, 400.0))
                        .color(theme.muted)
                        .grow(1.0)
                        .min_w(0.0),
                    )
                    .child(actions),
            )
        };
        out = out.child(kit::settings_group(theme, "Person", None, vec![pairing]));
    }
    out
}

/// Renders the daemon's `invite.qr` string matrix using plain rectangles on a white quiet zone.
fn qr_code(rows: &[String]) -> El {
    let side = rows.len().max(1);
    let cell = (128.0 / side as f32).clamp(2.0, 6.0);
    let mut grid = col()
        .key("prefs-tg-qr")
        .padding(8.0)
        .radius(radius::M)
        .fill(rune::Color::WHITE)
        .shrink_by(0.0)
        .role("img")
        .label("Telegram invite QR code");
    for line in rows {
        let mut r = row();
        for ch in line.chars() {
            let dark = matches!(ch, '1' | '#' | 'X' | 'x');
            r = r.child(rune::el().size(cell, cell).fill(if dark {
                rune::Color::BLACK
            } else {
                rune::Color::WHITE
            }));
        }
        grid = grid.child(r);
    }
    grid
}
