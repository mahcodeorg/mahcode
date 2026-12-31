//! The Permissions page (personal bots only): lock-to-folder switch with unlock confirmation,
//! shared folders list + add/remove, access-request sender choice, and permission switches.

use super::OpenSession;

use rune::{El, col, row, text};

use crate::model::settings::draft::{BotDraft, is_locked, toggle_permission};
use crate::model::settings::types::Command;
use crate::model::types::Bot;
use crate::ui::State;
use crate::ui::kit::{self, Look, TextFieldCb, Theme, Tone, icons, radius, size, space};

const LOCK_LABEL: &str = "Locked to its folder";
const LOCK_HELP: &str = "It reaches only its own folder and the ones you allow, whoever asks. Only you can change that.";
const UNLOCK_WARNING: &str = "Unlocked, this bot can read and change any file you can. Anyone who can message it can ask it to.";
const COMMANDS_NOTE: &str = "With commands allowed, the file limits cannot hold.";
const NEEDS_UNLOCK_NOTE: &str = "No effect while locked. Needs the lock off.";

pub fn view(ses: &OpenSession, bot: &Bot, draft: &BotDraft, theme: &Theme) -> El {
    let ps = &ses.permissions;
    let locked = is_locked(&draft.permissions);
    let mut out = col().w_full().gap(space::L).child(kit::section_header(
        theme,
        "Permissions",
        Some("What this bot can do. Changes apply from the next message."),
    ));
    if let Some(folder) = &bot.details.folder {
        out = out.child(
            text(format!("Its folder: {folder}"))
                .font(theme.mono(size::SMALL))
                .color(theme.muted)
                .wrap_anywhere()
                .w_full(),
        );
    }
    if let Some(err) = &ps.error {
        return out.child(kit::notice(
            theme,
            "prefs-perm-err",
            Tone::Danger,
            err.clone(),
        ));
    }
    if ps.loading && !ps.loaded {
        return out.child(
            kit::loading_line(
                theme,
                "prefs-perm-loading",
                "Loading permissions…",
                !theme.avatar_motion,
            )
            .py(space::S),
        );
    }
    if ps.items.is_empty() {
        return out.child(kit::notice(
            theme,
            "prefs-perm-empty",
            Tone::Neutral,
            "Permissions are unavailable in this context.",
        ));
    }

    let items_snapshot = ps.items.clone();
    let mut rows = Vec::new();
    for item in &ps.items {
        if item.key == "files_elsewhere" {
            let blocked = item
                .requires
                .as_deref()
                .is_some_and(|req| !draft.permissions.get(req).copied().unwrap_or(false));
            let items_for_lock = items_snapshot.clone();
            let mut lock_col = col().w_full().child(kit::setting_row(
                theme,
                LOCK_LABEL,
                Some(LOCK_HELP),
                Some(kit::switch(
                    theme,
                    "prefs-perm-lock",
                    LOCK_LABEL,
                    locked,
                    ses.saving || blocked,
                    move |s: &mut State| {
                        if locked {
                            s.preferences
                                .session
                                .as_mut()
                                .unwrap()
                                .permissions
                                .unlock_asking = true;
                        } else if let Some(d) =
                            s.preferences.session.as_mut().map(|ses| &mut ses.draft)
                        {
                            d.permissions = toggle_permission(
                                &d.permissions,
                                &items_for_lock,
                                "files_elsewhere",
                                false,
                            );
                        }
                    },
                )),
            ));
            if !locked {
                lock_col =
                    lock_col.child(col().key("lock-active").px(space::L).pb(space::S).child(
                        kit::notice(
                            theme,
                            "prefs-perm-unlock-active",
                            Tone::Warn,
                            UNLOCK_WARNING,
                        ),
                    ));
            }
            if ps.unlock_asking && locked {
                let items_for_unlock = items_snapshot.clone();
                lock_col = lock_col.child(
                    col()
                        .key("lock-ask")
                        .px(space::L)
                        .pb(space::M)
                        .child(kit::notice_box(
                            theme,
                            "prefs-perm-unlock-ask",
                            Tone::Warn,
                            col()
                                .w_full()
                                .gap(space::S)
                                .child(
                                    text(UNLOCK_WARNING)
                                        .font(theme.text(size::SMALL, 450.0))
                                        .color(theme.shades(Tone::Warn).ink)
                                        .wrap()
                                        .w_full(),
                                )
                                .child(
                                    row()
                                        .gap(space::S)
                                        .child(kit::small_button(
                                            theme,
                                            "prefs-perm-keep-locked",
                                            None,
                                            "Keep it locked",
                                            Look::Quiet,
                                            |s: &mut State| {
                                                s.preferences
                                                    .session
                                                    .as_mut()
                                                    .unwrap()
                                                    .permissions
                                                    .unlock_asking = false;
                                            },
                                        ))
                                        .child(kit::small_button(
                                            theme,
                                            "prefs-perm-confirm-unlock",
                                            None,
                                            "Unlock",
                                            Look::Danger,
                                            move |s: &mut State| {
                                                s.preferences
                                                    .session
                                                    .as_mut()
                                                    .unwrap()
                                                    .permissions
                                                    .unlock_asking = false;
                                                if let Some(d) = s
                                                    .preferences
                                                    .session
                                                    .as_mut()
                                                    .map(|ses| &mut ses.draft)
                                                {
                                                    d.permissions = toggle_permission(
                                                        &d.permissions,
                                                        &items_for_unlock,
                                                        "files_elsewhere",
                                                        true,
                                                    );
                                                }
                                            },
                                        )),
                                ),
                        )),
                );
            }
            if locked
                && !blocked
                && let Some(access) = &ps.access
            {
                lock_col =
                    lock_col.child(folder_access(ses, bot, access, theme).key("lock-folders"));
            }
            rows.push(lock_col);
            continue;
        }

        let blocked = item
            .requires
            .as_deref()
            .is_some_and(|req| !draft.permissions.get(req).copied().unwrap_or(false));
        let on = draft.permissions.get(&item.key).copied().unwrap_or(false) && !blocked;
        let waiting = locked && item.needs_unlock;
        let key = item.key.clone();
        let items_for_toggle = items_snapshot.clone();
        let mut hints = vec![item.help.clone()];
        if item.key == "commands" && on && !locked {
            hints.push(COMMANDS_NOTE.to_owned());
        }
        if waiting {
            hints.push(NEEDS_UNLOCK_NOTE.to_owned());
        }
        let note = if locked {
            item.locked_note.as_deref()
        } else {
            item.note.as_deref()
        };
        if let Some(n) = note {
            hints.push(n.to_owned());
        }
        let hint_text = hints.join(" ");
        rows.push(kit::setting_row(
            theme,
            &item.label,
            Some(&hint_text),
            Some(kit::switch(
                theme,
                &format!("prefs-perm-{}", item.key),
                &item.label,
                on,
                ses.saving || blocked || waiting,
                move |s: &mut State| {
                    if let Some(d) = s.preferences.session.as_mut().map(|ses| &mut ses.draft) {
                        d.permissions =
                            toggle_permission(&d.permissions, &items_for_toggle, &key, !on);
                    }
                },
            )),
        ));
    }

    out.child(kit::settings_group(theme, "Allowed", None, rows))
}

fn folder_access(
    ses: &OpenSession,
    bot: &Bot,
    access: &crate::model::settings::types::BotAccess,
    theme: &Theme,
) -> El {
    let ps = &ses.permissions;
    let bot_id = bot.id.clone();
    let mut section = col().w_full().px(space::L).pb(space::M).gap(space::M);

    // Pending folder access requests with Allow / Read only / Deny actions.
    let pending: Vec<_> = access
        .requests
        .iter()
        .filter(|r| r.status == "pending")
        .collect();
    if !pending.is_empty() {
        section = section.child(
            text("WAITING FOR APPROVAL")
                .key("waiting")
                .font(theme.text(size::TINY, 650.0))
                .color(theme.shades(Tone::Warn).ink),
        );
        for req in pending {
            let req_id_allow = req.id.clone();
            let req_id_ro = req.id.clone();
            let req_id_deny = req.id.clone();
            let b_allow = bot_id.clone();
            let b_ro = bot_id.clone();
            let b_deny = bot_id.clone();
            let mut card = col()
                .key(format!("prefs-access-req-{}", req.id))
                .w_full()
                .padding(space::M)
                .gap(space::S)
                .radius(radius::L)
                .fill(theme.shades(Tone::Warn).wash)
                .border(1.0, theme.shades(Tone::Warn).wash_border)
                .child(
                    row()
                        .w_full()
                        .gap(space::S)
                        .center_y()
                        .child(icons::view(
                            &icons::FOLDER,
                            14.0,
                            theme.shades(Tone::Warn).ink,
                        ))
                        .child(
                            text(req.path.clone())
                                .font(theme.mono(size::SMALL))
                                .color(theme.fg)
                                .grow(1.0)
                                .min_w(0.0)
                                .truncate(),
                        )
                        .child(kit::chip(
                            theme,
                            if req.write {
                                "Read and change"
                            } else {
                                "Read only"
                            },
                        )),
                );
            if !req.reason.is_empty() {
                card = card.child(
                    text(req.reason.clone())
                        .font(theme.text(size::SMALL, 400.0))
                        .color(theme.muted)
                        .wrap()
                        .w_full(),
                );
            }
            let mut actions = row().gap(space::S).flex_wrap();
            actions = actions.child(
                kit::small_button(
                    theme,
                    &format!("prefs-access-allow-{}", req.id),
                    None,
                    "Allow",
                    Look::Accent,
                    move |s: &mut State| {
                        s.preferences
                            .session
                            .as_mut()
                            .unwrap()
                            .permissions
                            .access_busy = true;
                        s.preferences.send(Command::AnswerAccessRequest {
                            bot_id: b_allow.clone(),
                            request_id: req_id_allow.clone(),
                            answer: "allow",
                        });
                    },
                )
                .disabled(ps.access_busy),
            );
            if req.write {
                actions = actions.child(
                    kit::small_button(
                        theme,
                        &format!("prefs-access-ro-{}", req.id),
                        None,
                        "Read only",
                        Look::Quiet,
                        move |s: &mut State| {
                            s.preferences
                                .session
                                .as_mut()
                                .unwrap()
                                .permissions
                                .access_busy = true;
                            s.preferences.send(Command::AnswerAccessRequest {
                                bot_id: b_ro.clone(),
                                request_id: req_id_ro.clone(),
                                answer: "read_only",
                            });
                        },
                    )
                    .disabled(ps.access_busy),
                );
            }
            actions = actions.child(
                kit::small_button(
                    theme,
                    &format!("prefs-access-deny-{}", req.id),
                    None,
                    "Deny",
                    Look::Danger,
                    move |s: &mut State| {
                        s.preferences
                            .session
                            .as_mut()
                            .unwrap()
                            .permissions
                            .access_busy = true;
                        s.preferences.send(Command::AnswerAccessRequest {
                            bot_id: b_deny.clone(),
                            request_id: req_id_deny.clone(),
                            answer: "deny",
                        });
                    },
                )
                .disabled(ps.access_busy),
            );
            section = section.child(card.child(actions));
        }
    }

    section = section.child(
        text("FOLDERS IT CAN USE")
            .key("folders-title")
            .font(theme.text(size::TINY, 650.0))
            .color(theme.faint),
    );

    let mut folder_list = col()
        .key("folders")
        .w_full()
        .radius(radius::L)
        .fill(theme.canvas)
        .border(1.0, theme.hairline);
    if let Some(own) = &access.folder {
        folder_list = folder_list.child(
            row()
                .key("own")
                .w_full()
                .px(space::M)
                .py(space::S)
                .gap(space::S)
                .center_y()
                .child(icons::view(&icons::FOLDER, 14.0, theme.accent))
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .child(
                            text(own.clone())
                                .font(theme.mono(size::SMALL))
                                .color(theme.fg)
                                .truncate(),
                        )
                        .child(
                            text("Its own folder")
                                .font(theme.text(size::TINY, 400.0))
                                .color(theme.faint),
                        ),
                ),
        );
    }
    for folder in &access.folders {
        let rm_bot = bot_id.clone();
        let rm_id = folder.id.clone();
        folder_list = folder_list.child(
            row()
                .key(folder.id.clone())
                .w_full()
                .px(space::M)
                .py(space::S)
                .gap(space::S)
                .center_y()
                .border_sides([1.0, 0.0, 0.0, 0.0], theme.hairline)
                .child(icons::view(&icons::FOLDER, 14.0, theme.muted))
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .child(
                            text(folder.path.clone())
                                .font(theme.mono(size::SMALL))
                                .color(theme.fg)
                                .truncate(),
                        )
                        .child(
                            text(if folder.write {
                                "Read and change"
                            } else {
                                "Read only"
                            })
                            .font(theme.text(size::TINY, 400.0))
                            .color(theme.faint),
                        ),
                )
                .child(
                    kit::icon_button(
                        theme,
                        &format!("prefs-folder-rm-{}", folder.id),
                        &icons::CLOSE,
                        "Remove folder",
                        move |s: &mut State| {
                            s.preferences
                                .session
                                .as_mut()
                                .unwrap()
                                .permissions
                                .access_busy = true;
                            s.preferences.send(Command::RemoveFolder {
                                bot_id: rm_bot.clone(),
                                folder_id: rm_id.clone(),
                            });
                        },
                    )
                    .disabled(ps.access_busy),
                ),
        );
    }
    section = section.child(folder_list);

    if ps.add_folder_open {
        let add_bot = bot_id.clone();
        let path_val = ps.add_folder_path.text.trim().to_owned();
        let write = ps.add_folder_write;
        section = section.child(
            col()
                .key("add-form")
                .w_full()
                .padding(space::M)
                .gap(space::S)
                .radius(radius::L)
                .fill(theme.canvas)
                .border(1.0, theme.border)
                .child(kit::text_field_cb(
                    theme,
                    TextFieldCb {
                        key: "prefs-folder-path",
                        value: &ps.add_folder_path,
                        placeholder: "/path/to/folder",
                        label: "Folder path",
                        mono: true,
                        disabled: ps.access_busy,
                        error: false,
                        max_len: None,
                    },
                    |s: &mut State| {
                        &mut s
                            .preferences
                            .session
                            .as_mut()
                            .unwrap()
                            .permissions
                            .add_folder_path
                    },
                    |_, _| {},
                ))
                .child(kit::checkbox_row(
                    theme,
                    "prefs-folder-write",
                    "Read and change",
                    None,
                    write,
                    ps.access_busy,
                    |s: &mut State| {
                        s.preferences
                            .session
                            .as_mut()
                            .unwrap()
                            .permissions
                            .add_folder_write = !s
                            .preferences
                            .session
                            .as_mut()
                            .unwrap()
                            .permissions
                            .add_folder_write;
                    },
                ))
                .child(
                    row()
                        .gap(space::S)
                        .child(
                            kit::small_button(
                                theme,
                                "prefs-folder-submit",
                                None,
                                "Add",
                                Look::Accent,
                                move |s: &mut State| {
                                    if !path_val.is_empty() {
                                        s.preferences
                                            .session
                                            .as_mut()
                                            .unwrap()
                                            .permissions
                                            .access_busy = true;
                                        s.preferences.send(Command::AddFolder {
                                            bot_id: add_bot.clone(),
                                            path: path_val.clone(),
                                            write,
                                        });
                                    }
                                },
                            )
                            .disabled(ps.access_busy || ps.add_folder_path.text.trim().is_empty()),
                        )
                        .child(kit::small_button(
                            theme,
                            "prefs-folder-cancel",
                            None,
                            "Cancel",
                            Look::Quiet,
                            |s: &mut State| {
                                s.preferences
                                    .session
                                    .as_mut()
                                    .unwrap()
                                    .permissions
                                    .add_folder_open = false;
                                s.preferences
                                    .session
                                    .as_mut()
                                    .unwrap()
                                    .permissions
                                    .add_folder_path
                                    .clear();
                            },
                        )),
                ),
        );
    } else {
        section = section.child(
            kit::small_button(
                theme,
                "prefs-folder-add-open",
                Some(&icons::PLUS),
                "Add folder",
                Look::Quiet,
                |s: &mut State| {
                    s.preferences
                        .session
                        .as_mut()
                        .unwrap()
                        .permissions
                        .add_folder_open = true
                },
            )
            .key("prefs-folder-add-open"),
        );
    }

    if let Some(err) = &ps.access_error {
        section = section.child(kit::notice(
            theme,
            "prefs-folder-err",
            Tone::Danger,
            err.clone(),
        ));
    }

    // "Send access requests to" selector.
    let mut sender_grid = row().w_full().gap(space::S).flex_wrap();
    let default_selected = access.send_to.is_none();
    let b_def = bot_id.clone();
    sender_grid = sender_grid.child(sender_choice(
        theme,
        "prefs-sender-default",
        "System Telegram bot",
        "Default",
        default_selected,
        ps.access_busy,
        move |s: &mut State| {
            s.preferences
                .session
                .as_mut()
                .unwrap()
                .permissions
                .access_busy = true;
            s.preferences.send(Command::SetAccessSendTo {
                bot_id: b_def.clone(),
                via_bot_id: None,
            });
        },
    ));
    for opt in &access.send_options {
        let selected = access.send_to.as_deref() == Some(opt.bot_id.as_str());
        let b_opt = bot_id.clone();
        let via = opt.bot_id.clone();
        let kind_label = if opt.kind == "personal" {
            "Personal bot"
        } else {
            "Project bot"
        };
        sender_grid = sender_grid.child(sender_choice(
            theme,
            &format!("prefs-sender-{}", opt.bot_id),
            &opt.name,
            kind_label,
            selected,
            ps.access_busy,
            move |s: &mut State| {
                s.preferences
                    .session
                    .as_mut()
                    .unwrap()
                    .permissions
                    .access_busy = true;
                s.preferences.send(Command::SetAccessSendTo {
                    bot_id: b_opt.clone(),
                    via_bot_id: Some(via.clone()),
                });
            },
        ));
    }
    section = section
        .child(
            text("SEND ACCESS REQUESTS TO")
                .key("sender-title")
                .font(theme.text(size::TINY, 650.0))
                .color(theme.faint),
        )
        .child(sender_grid.key("senders"))
        .child(
            text("Whoever is paired with the bot you choose can allow or deny.")
                .key("sender-hint")
                .font(theme.text(size::TINY, 400.0))
                .color(theme.muted)
                .wrap()
                .w_full(),
        );
    if !access.telegram && access.send_to.is_none() {
        section = section.child(
            text("The system Telegram bot isn't connected, so requests show in this app only.")
                .key("sender-off")
                .font(theme.text(size::TINY, 450.0))
                .color(theme.shades(Tone::Warn).ink)
                .wrap()
                .w_full(),
        );
    }

    section
}

fn sender_choice(
    theme: &Theme,
    key: &str,
    title: &str,
    subtitle: &str,
    selected: bool,
    disabled: bool,
    on_press: impl Fn(&mut State) + 'static,
) -> El {
    let radio_dot = row().size(14.0, 14.0).shrink_by(0.0).radius(7.0).border(
        if selected { 4.0 } else { 1.5 },
        if selected { theme.accent } else { theme.border },
    );
    let btn = kit::focusable(row(), theme)
        .key(key.to_owned())
        .min_w(190.0)
        .grow(1.0)
        .px(space::M)
        .py(space::S)
        .gap(space::S)
        .center_y()
        .radius(radius::L)
        .fill(if selected {
            theme.accent.alpha(0.08)
        } else {
            theme.canvas
        })
        .border(
            1.0,
            if selected {
                theme.accent.alpha(0.6)
            } else {
                theme.hairline
            },
        )
        .hover_fill(theme.fg.alpha(0.04))
        .role("radio")
        .label(title.to_owned())
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .child(
                    text(title.to_owned())
                        .font(theme.text(size::SMALL, 550.0))
                        .color(theme.fg)
                        .truncate(),
                )
                .child(
                    text(subtitle.to_owned())
                        .font(theme.text(size::TINY, 400.0))
                        .color(theme.faint)
                        .truncate(),
                ),
        )
        .child(radio_dot);
    if disabled {
        btn.disabled(true).opacity(0.5)
    } else {
        btn.on_press(on_press)
    }
}
