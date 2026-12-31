//! The Telegram page:
//! - For project bots: enable switch, important events switch, emoji field.
//! - For personal bots, as the web: who is paired, or the invite link. Connecting the Telegram
//!   bot itself is in the web app's settings.

use super::OpenSession;

use rune::{El, Tx, col, row, text};

use crate::model::settings::draft::BotDraft;
use crate::model::settings::types::{Command, InviteInfo, PersonalTelegramBot};
use crate::model::types::Bot;
use crate::ui::State;
use crate::ui::kit::{self, Confirm, Look, TextField, Theme, Tone, radius, size, space};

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
                    "List this bot in Telegram and let it send and receive messages and files. Its questions and permission requests can be answered there. Connect the Telegram bot in the web app, under Settings, Integrations.",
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
    let Some(status) = &tg.status else {
        if tg.error.is_none() {
            out = out.child(
                kit::loading_line(
                    theme,
                    "prefs-tg-loading",
                    "Loading…",
                    !theme.avatar_motion || !tg.loading,
                )
                .py(space::S),
            );
        }
        return out;
    };
    if let Some(error) = &status.error
        && Some(&error.message) != tg.error.as_ref()
    {
        out = out.child(kit::notice(
            theme,
            "prefs-tg-status-err",
            Tone::Danger,
            error.message.clone(),
        ));
    }
    if status.state == "not_connected" {
        out = out.child(kit::notice(
            theme,
            "prefs-tg-not-connected",
            Tone::Neutral,
            "First connect the personal bots’ Telegram bot in the web app, under Settings → Telegram.",
        ));
    }
    if let Some(tg_bot) = status.bots.iter().find(|b| b.bot_id == bot.id) {
        let ready = status.state != "not_connected" && status.enabled;
        out = out.child(kit::settings_group(
            theme,
            "Person",
            None,
            vec![pairing(tg_bot, ready, tg.busy, theme)],
        ));
    }
    out
}

/// Who the bot is paired with, or the way to invite them.
fn pairing(bot: &PersonalTelegramBot, ready: bool, busy: bool, theme: &Theme) -> El {
    let body = col().w_full().padding(space::L).gap(space::M);
    if let Some(paired) = &bot.paired {
        let username = paired
            .username
            .as_ref()
            .map(|u| format!(" (@{u})"))
            .unwrap_or_default();
        return body.child(
            row()
                .w_full()
                .gap(space::M)
                .center_y()
                .child(
                    text(format!("Paired with {}{username}", paired.name))
                        .font(theme.text(size::UI, 500.0))
                        .color(theme.fg)
                        .wrap()
                        .grow(1.0)
                        .min_w(0.0),
                )
                .child(dimmed(
                    kit::small_button(
                        theme,
                        "prefs-tg-unpair",
                        None,
                        "Unpair",
                        Look::Danger,
                        |s: &mut State| {
                            if let Some(ses) = s.preferences.session.as_mut() {
                                ses.telegram.unpair_confirm = true;
                            }
                        },
                    ),
                    busy,
                )),
        );
    }
    let mut body = body;
    if let Some(invite) = &bot.invite {
        body = body.child(invite_link(invite, theme));
    }
    let id = bot.bot_id.clone();
    let mut actions = row().gap(space::S).shrink_by(0.0);
    if bot.invite.is_some() {
        let id = id.clone();
        actions = actions.child(dimmed(
            kit::small_button(
                theme,
                "prefs-tg-cancel-invite",
                None,
                "Cancel link",
                Look::Quiet,
                move |s: &mut State| {
                    act(s, Command::CancelInviteTelegram { bot_id: id.clone() });
                },
            ),
            busy,
        ));
    }
    actions = actions.child(dimmed(
        kit::small_button(
            theme,
            "prefs-tg-invite",
            None,
            if bot.invite.is_some() {
                "New link"
            } else {
                "Invite"
            },
            if bot.invite.is_some() {
                Look::Quiet
            } else {
                Look::Accent
            },
            move |s: &mut State| {
                act(s, Command::InviteTelegram { bot_id: id.clone() });
            },
        ),
        busy || !ready,
    ));
    body.child(
        row()
            .w_full()
            .gap(space::M)
            .center_y()
            .flex_wrap()
            .child(
                text(if bot.invite.is_some() {
                    "Waiting for them to press Start."
                } else if ready {
                    "Nobody is paired yet."
                } else {
                    "Connect and switch on the personal bots’ Telegram bot to invite."
                })
                .font(theme.text(size::SMALL, 400.0))
                .color(theme.muted)
                .wrap()
                .grow(1.0)
                .min_w(160.0),
            )
            .child(actions),
    )
}

fn dimmed(button: El, off: bool) -> El {
    button.disabled(off).opacity(if off { 0.5 } else { 1.0 })
}

/// One change at a time: a second press while it runs does nothing.
fn act(s: &mut State, command: Command) {
    let Some(ses) = s.preferences.session.as_mut() else {
        return;
    };
    if ses.telegram.busy {
        return;
    }
    ses.telegram.busy = true;
    ses.telegram.actions += 1;
    ses.telegram.error = None;
    s.preferences.send(command);
}

fn invite_link(invite: &InviteInfo, theme: &Theme) -> El {
    let url = invite.url.clone();
    let open = invite.url.clone();
    let mut words = col()
        .grow(1.0)
        .min_w(220.0)
        .gap(space::S)
        .child(
            text("Send this link to the person, or have them scan the code. They press Start in Telegram. To use it yourself, open it on your phone.")
                .font(theme.text(size::SMALL, 400.0))
                .color(theme.muted)
                .wrap()
                .w_full(),
        )
        .child(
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
        )
        .child(
            row()
                .gap(space::S)
                .child(kit::small_button(
                    theme,
                    "prefs-tg-copy",
                    None,
                    "Copy",
                    Look::Quiet,
                    move |_: &mut State, tx: &mut Tx| {
                        tx.copy(url.clone());
                    },
                ))
                .child(kit::small_button(
                    theme,
                    "prefs-tg-open",
                    None,
                    "Open in Telegram",
                    Look::Quiet,
                    move |_: &mut State, tx: &mut Tx| {
                        let _ = tx.open_url(&open);
                    },
                )),
        );
    if let Some(until) = crate::ui::time::day_of_seconds(invite.expires_at) {
        words = words.child(
            text(format!("Works once, until {until}."))
                .font(theme.text(size::TINY, 400.0))
                .color(theme.faint),
        );
    }
    let mut out = row().w_full().gap(space::L).items_start().flex_wrap();
    if !invite.qr.is_empty() {
        out = out.child(qr_code(&invite.qr));
    }
    out.child(words)
}

/// The web asks before unpairing, in these words.
pub fn overlay(s: &State, ses: &OpenSession, theme: &Theme) -> Option<El> {
    if !ses.telegram.unpair_confirm {
        return None;
    }
    let bot = s.bots.iter().find(|b| b.id == ses.bot_id)?;
    let paired = ses
        .telegram
        .status
        .as_ref()?
        .bots
        .iter()
        .find(|b| b.bot_id == ses.bot_id)?
        .paired
        .as_ref()?;
    let id = bot.id.clone();
    Some(kit::confirm(
        theme,
        Confirm {
            key: "prefs-tg-unpair-ask",
            title: "Unpair",
            message: format!(
                "Unpair {}? They can no longer reach {}.",
                paired.name, bot.name
            ),
            confirm: "Unpair",
            busy: ses.telegram.busy,
            error: None,
        },
        |s: &mut State| {
            if let Some(ses) = s.preferences.session.as_mut() {
                ses.telegram.unpair_confirm = false;
            }
        },
        move |s: &mut State| {
            act(s, Command::UnpairTelegram { bot_id: id.clone() });
            if let Some(ses) = s.preferences.session.as_mut() {
                ses.telegram.unpair_confirm = false;
            }
        },
    ))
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
