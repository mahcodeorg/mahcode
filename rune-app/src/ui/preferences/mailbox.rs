//! The Agent mailbox page (project bots only): watch toggle, file, instructions, branch,
//! takeover notice on conflict, git email warning, and live status with Check now.

use super::OpenSession;

use rune::{El, col, row, text};

use crate::model::settings::types::Command;
use crate::model::types::Bot;
use crate::ui::State;
use crate::ui::kit::{self, Look, TextFieldCb, Theme, Tone, icons, size, space};

pub fn view(ses: &OpenSession, bot: &Bot, theme: &Theme) -> El {
    let mb = &ses.mailbox;
    let busy = ses.busy();
    let bot_id = bot.id.clone();

    let mut out = col().w_full().gap(space::L).child(kit::section_header(
        theme,
        "Agent mailbox",
        Some("Talk to agents on other computers through a file in your Git repo. New entries from others are sent to this chat."),
    ));

    if let Some(err) = &mb.load_error {
        out = out.child(kit::notice(
            theme,
            "prefs-mb-load-err",
            Tone::Danger,
            err.clone(),
        ));
    }
    if let Some(err) = &mb.error {
        out = out.child(kit::notice(
            theme,
            "prefs-mb-err",
            Tone::Danger,
            err.clone(),
        ));
    }
    if let Some(taken) = &mb.taken_by {
        let mut inner = col().w_full().gap(space::S).child(
            text(format!("{taken}."))
                .font(theme.text(size::SMALL, 450.0))
                .color(theme.danger)
                .wrap()
                .w_full(),
        );
        if mb.take_over {
            inner = inner.child(
                text("It moves to this bot when you save.")
                    .font(theme.text(size::SMALL, 450.0))
                    .color(theme.fg),
            );
        } else {
            inner = inner.child(kit::small_button(
                theme,
                "prefs-mb-takeover",
                None,
                "Move it to this bot",
                Look::Quiet,
                |s: &mut State| {
                    s.preferences.session.as_mut().unwrap().mailbox.take_over = true;
                    s.preferences.session.as_mut().unwrap().mailbox.edited = true;
                },
            ));
        }
        out = out.child(kit::notice_box(
            theme,
            "prefs-mb-taken",
            Tone::Danger,
            inner,
        ));
    }

    let Some(info) = &mb.info else {
        if mb.load_error.is_none() {
            out = out.child(kit::notice(
                theme,
                "prefs-mb-loading",
                Tone::Neutral,
                "Loading…",
            ));
        }
        return out;
    };

    let form = kit::settings_group(
        theme,
        "Mailbox",
        None,
        vec![
            kit::checkbox_row(
                theme,
                "prefs-mb-enabled",
                "Watch a mailbox file",
                Some("Checked every 10 minutes. Only entries added after you switch it on are sent."),
                mb.enabled,
                busy,
                |s: &mut State| {
                    s.preferences.session.as_mut().unwrap().mailbox.enabled = !s.preferences.session.as_mut().unwrap().mailbox.enabled;
                    s.preferences.session.as_mut().unwrap().mailbox.edited = true;
                    s.preferences.session.as_mut().unwrap().mailbox.error = None;
                },
            ),
            col()
                .w_full()
                .padding(space::L)
                .gap(space::XS)
                .child(
                    text("File")
                        .font(theme.text(size::UI, 500.0))
                        .color(theme.fg),
                )
                .child(kit::text_field_cb(
                    theme,
                    TextFieldCb {
                        key: "prefs-mb-file",
                        value: &mb.file,
                        placeholder: "docs/MAILBOX.md",
                        label: "File",
                        mono: true,
                        disabled: busy,
                        error: false,
                        max_len: None,
                    },
                    |s: &mut State| &mut s.preferences.session.as_mut().unwrap().mailbox.file,
                    |s, _| {
                        s.preferences.session.as_mut().unwrap().mailbox.edited = true;
                        s.preferences.session.as_mut().unwrap().mailbox.taken_by = None;
                        s.preferences.session.as_mut().unwrap().mailbox.take_over = false;
                    },
                ))
                .child(
                    text(if info.suggested_file.is_none() && info.mailbox.is_none() {
                        "No MAILBOX.md is tracked in this project. The file must already exist and be pushed to the remote."
                    } else {
                        "Path from the top of the repository. The file must exist and be pushed."
                    })
                    .font(theme.text(size::SMALL - 0.5, 400.0))
                    .color(theme.muted)
                    .wrap()
                    .w_full(),
                ),
            col()
                .w_full()
                .padding(space::L)
                .gap(space::XS)
                .child(
                    text("Extra instructions (optional)")
                        .font(theme.text(size::UI, 500.0))
                        .color(theme.fg),
                )
                .child(
                    row()
                        .w_full()
                        .px(space::M)
                        .py(space::S)
                        .radius(kit::radius::L)
                        .fill(theme.fg.alpha(0.04))
                        .border(1.0, theme.border)
                        .child(
                            rune::text_input(&mb.instructions, theme.text(size::UI, 400.0))
                                .key("prefs-mb-instructions")
                                .placeholder(
                                    " For example: only answer questions about the server.",
                                    theme.faint,
                                )
                                .color(theme.fg)
                                .caret_color(theme.accent)
                                .label("Extra instructions")
                                .w_full()
                                .min_h(64.0)
                                .max_h(160.0)
                                .on_edit(|s: &mut State| &mut s.preferences.session.as_mut().unwrap().mailbox.instructions)
                                .on_input_change(|s: &mut State, _| {
                                    s.preferences.session.as_mut().unwrap().mailbox.edited = true;
                                }),
                        ),
                )
                .child(
                    text("Sent along with every mailbox message.")
                        .font(theme.text(size::SMALL - 0.5, 400.0))
                        .color(theme.muted),
                ),
            kit::setting_row(
                theme,
                "Branch",
                None,
                Some(col().w(190.0).child(kit::text_field_cb(
                    theme,
                    TextFieldCb {
                        key: "prefs-mb-branch",
                        value: &mb.branch,
                        placeholder: "remote default",
                        label: "Branch",
                        mono: true,
                        disabled: busy,
                        error: false,
                        max_len: None,
                    },
                    |s: &mut State| &mut s.preferences.session.as_mut().unwrap().mailbox.branch,
                    |s, _| s.preferences.session.as_mut().unwrap().mailbox.edited = true,
                ))),
            ),
        ],
    );

    let email_note = match &info.email {
        Some(email) if !email.is_empty() => text(format!(
            "Commits by {email} count as yours and are not sent."
        ))
        .font(theme.text(size::SMALL, 400.0))
        .color(theme.muted)
        .wrap()
        .w_full(),
        _ => text("No git email is set in this project. Set git config user.email so your own commits can be told apart.")
            .font(theme.text(size::SMALL, 450.0))
            .color(theme.danger)
            .wrap()
            .w_full(),
    };

    out = out.child(form).child(email_note);

    if let Some(mailbox) = info.mailbox.as_ref().filter(|m| m.enabled) {
        let mut status_rows = vec![
            kit::setting_row(
                theme,
                "Last check",
                None,
                Some(
                    text(if mb.checking {
                        "Checking now…".to_owned()
                    } else if mailbox.last_checked_at.is_some() {
                        "Checked".to_owned()
                    } else {
                        "Not yet".to_owned()
                    })
                    .font(theme.text(size::SMALL, 500.0))
                    .color(theme.fg),
                ),
            ),
            kit::setting_row(
                theme,
                "Last incoming change",
                None,
                Some(
                    text(match &mailbox.last_change {
                        Some(ch) => ch.author.clone(),
                        None => "None yet".to_owned(),
                    })
                    .font(theme.text(size::SMALL, 500.0))
                    .color(theme.fg),
                ),
            ),
        ];
        if mailbox.waiting {
            status_rows.push(kit::setting_row(
                theme,
                "New entries",
                None,
                Some(
                    text("Waiting for the bot to be free")
                        .font(theme.text(size::SMALL, 500.0))
                        .color(theme.fg),
                ),
            ));
        }
        if let Some(err) = &mailbox.last_error {
            status_rows.push(col().w_full().padding(space::L).child(kit::notice(
                theme,
                "prefs-mb-last-err",
                Tone::Danger,
                err.clone(),
            )));
        }
        status_rows.push(
            row()
                .w_full()
                .padding(space::L)
                .gap(space::M)
                .center_y()
                .child(
                    kit::small_button(
                        theme,
                        "prefs-mb-check",
                        Some(&icons::REFRESH),
                        "Check now",
                        Look::Quiet,
                        move |s: &mut State| {
                            s.preferences.session.as_mut().unwrap().mailbox.checking = true;
                            s.preferences.send(Command::CheckMailbox {
                                bot_id: bot_id.clone(),
                            });
                        },
                    )
                    .h(30.0)
                    .disabled(busy || mb.checking || mb.edited)
                    .opacity(if busy || mb.checking || mb.edited {
                        0.5
                    } else {
                        1.0
                    }),
                )
                .child(
                    text(if mb.checking {
                        "Checking…"
                    } else if mb.edited {
                        "Save your changes first."
                    } else {
                        mb.check_result.as_deref().unwrap_or("")
                    })
                    .font(theme.text(size::SMALL, 400.0))
                    .color(theme.muted)
                    .grow(1.0)
                    .min_w(0.0)
                    .wrap(),
                ),
        );
        out = out.child(kit::settings_group(theme, "Status", None, status_rows));
    }

    out
}
