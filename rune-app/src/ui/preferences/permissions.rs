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
                .wrap()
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
        return out.child(kit::notice(
            theme,
            "prefs-perm-loading",
            Tone::Neutral,
            "Loading permissions…",
        ));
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
                lock_col = lock_col.child(col().px(space::L).pb(space::S).child(kit::notice(
                    theme,
                    "prefs-perm-unlock-active",
                    Tone::Warn,
                    UNLOCK_WARNING,
                )));
            }
            if ps.unlock_asking && locked {
                let items_for_unlock = items_snapshot.clone();
                lock_col = lock_col.child(
                    col().px(space::L).pb(space::M).child(kit::notice_box(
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
                lock_col = lock_col.child(folder_access(ses, bot, access, theme));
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
    let mut section = col()
        .w_full()
        .px(space::L)
        .pb(space::M)
        .gap(space::M)
        .child(
            text("FOLDERS IT CAN USE")
                .font(theme.text(size::TINY, 650.0))
                .color(theme.faint),
        );

    let mut folder_list = col()
        .w_full()
        .radius(radius::L)
        .fill(theme.canvas)
        .border(1.0, theme.hairline);
    if let Some(own) = &access.folder {
        folder_list = folder_list.child(
            row()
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
        section = section.child(kit::small_button(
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
        ));
    }

    if let Some(err) = &ps.access_error {
        section = section.child(kit::notice(
            theme,
            "prefs-folder-err",
            Tone::Danger,
            err.clone(),
        ));
    }
    section
}
