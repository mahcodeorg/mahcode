//! The General page of bot preferences: Identity, Private chat (personal bots), Behavior,
//! Details, and Danger zone (Delete bot with confirmation and folder choice).

use super::OpenSession;

use rune::{El, col, row, text};

use crate::model::settings::draft::BotDraft;
use crate::model::types::Bot;
use crate::ui::kit::{self, Look, TextArea, TextField, Theme, Tone, icons, radius, size, space};
use crate::ui::{State, permission_picker};

const CONTEXT_TITLE: &str = "Keep Bot Context";
const CONTEXT_HELP: &str = "Keeps a short page of lasting facts for this bot. It is updated in the background once the chat has been quiet for 40 minutes, or shortly before a busy chat is compacted for its size.";

pub fn view(
    s: &State,
    ses: &OpenSession,
    bot: &Bot,
    draft: &BotDraft,
    theme: &Theme,
    phone: bool,
) -> El {
    let p = ses;
    let busy = p.busy();
    let name_error = draft
        .name
        .trim()
        .is_empty()
        .then_some("Bot name cannot be empty.");

    let identity = kit::settings_group(
        theme,
        "Identity",
        None,
        vec![col().w_full().padding(space::L).child(kit::text_field(
            theme,
            TextField {
                key: "prefs-name",
                label: Some("Name"),
                value: &p.fields.name,
                placeholder: "Bot name",
                hint: Some("Up to 48 characters."),
                error: name_error,
                max_len: Some(48),
                mono: false,
                disabled: p.saving,
                edit: |s: &mut State| &mut s.preferences.session.as_mut().unwrap().fields.name,
                changed: |s: &mut State, _| s.preferences.sync_draft_from_fields(),
            },
        ))],
    );

    let privacy = draft.personal.then(|| private_chat(ses, bot, theme));

    let mut behavior_rows = Vec::new();
    if draft.quota_resume_supported {
        behavior_rows.push(kit::checkbox_row(
            theme,
            "prefs-quota-resume",
            "Proactive quota-reset reminder",
            Some("When 5h quota reaches 90% while this bot is running or waiting on active sessions or subagents, automatically schedule a one-time follow-up after the reset."),
            draft.quota_resume_enabled,
            p.saving,
            |s: &mut State| {
                if let Some(d) = s.preferences.session.as_mut().map(|ses| &mut ses.draft) {
                    d.quota_resume_enabled = !d.quota_resume_enabled;
                }
            },
        ));
    }
    behavior_rows.push(kit::checkbox_row(
        theme,
        "prefs-auto-compact-idle",
        "Auto-compact after 1 hour of inactivity",
        Some("Compacts once after 1h idle so an expired cache isn't reloaded in full; won't re-compact until a new message arrives."),
        draft.auto_compact_on_idle,
        p.saving,
        |s: &mut State| {
            if let Some(d) = s.preferences.session.as_mut().map(|ses| &mut ses.draft) {
                d.auto_compact_on_idle = !d.auto_compact_on_idle;
            }
        },
    ));
    behavior_rows.push(kit::checkbox_row(
        theme,
        "prefs-keep-context",
        CONTEXT_TITLE,
        Some(CONTEXT_HELP),
        draft.context_enabled,
        p.saving,
        |s: &mut State| {
            if let Some(d) = s.preferences.session.as_mut().map(|ses| &mut ses.draft) {
                d.context_enabled = !d.context_enabled;
            }
        },
    ));
    let behavior = kit::settings_group(theme, "Behavior", None, behavior_rows);
    let permission = permission_mode(s, bot, theme);

    let mut details_rows = Vec::new();
    if draft.personal {
        details_rows.push(col().w_full().padding(space::L).child(kit::text_field(
            theme,
            TextField {
                key: "prefs-belongs-to",
                label: Some("Who it belongs to (optional)"),
                value: &p.fields.belongs_to,
                placeholder: "Dad, Mum, Polina…",
                hint: Some("Other personal bots use it to know whom to message."),
                error: None,
                max_len: Some(40),
                mono: false,
                disabled: busy,
                edit: |s: &mut State| {
                    &mut s.preferences.session.as_mut().unwrap().fields.belongs_to
                },
                changed: |s: &mut State, _| s.preferences.sync_draft_from_fields(),
            },
        )));
    }
    details_rows.push(col().w_full().padding(space::L).child(kit::text_field(
        theme,
        TextField {
            key: "prefs-description",
            label: Some("Description"),
            value: &p.fields.description,
            placeholder: "What is this bot for?",
            hint: Some("Shown in the sidebar. Instructions control behaviour."),
            error: None,
            max_len: Some(160),
            mono: false,
            disabled: busy,
            edit: |s: &mut State| &mut s.preferences.session.as_mut().unwrap().fields.description,
            changed: |s: &mut State, _| s.preferences.sync_draft_from_fields(),
        },
    )));
    details_rows.push(col().w_full().padding(space::L).child(kit::text_area(
        theme,
        TextArea {
            key: "prefs-instructions",
            label: Some("Instructions"),
            value: &p.fields.instructions,
            placeholder: "Define this bot's purpose and operating rules...",
            hint: Some("Permanent instructions included in this bot's context."),
            error: None,
            min_h: 180.0,
            max_h: 360.0,
            mono: false,
            disabled: busy,
            edit: |s: &mut State| &mut s.preferences.session.as_mut().unwrap().fields.instructions,
            changed: |s: &mut State, _| s.preferences.sync_draft_from_fields(),
        },
    )));
    let details = kit::settings_group(theme, "Details", None, details_rows);

    let danger = danger_zone(ses, bot, draft, theme);

    col()
        .w_full()
        .gap(space::XL)
        .child(kit::section_header_opt(
            theme,
            "General",
            Some("Name and permanent context instructions."),
            !phone,
        ))
        .child(identity)
        .children(privacy)
        .child(behavior)
        .children(permission)
        .child(details)
        .child(danger)
}

/// The bot session's permission mode, chosen as flat radio rows: the default plus every mode
/// the daemon reports for this session. Picking one sends the same PATCH as the old composer
/// picker. Personal and private chats keep their own rules and never show this.
fn permission_mode(s: &State, bot: &Bot, theme: &Theme) -> Option<El> {
    if bot.personal() || bot.private {
        return None;
    }
    let info = s.session_permissions.get(&bot.session_id)?;
    if info.permission_modes.is_empty() {
        return None;
    }
    let disabled = s.session_permission_disabled(&bot.session_id);
    let value = info.permission_mode;
    let effective = info.effective();
    let mut rows = Vec::with_capacity(info.permission_modes.len() + 1);
    let default_id = bot.session_id.clone();
    rows.push(permission_picker::inline_option(
        theme,
        "prefs-permission-opt-default",
        effective,
        format!("Default ({})", effective.label()),
        "Inherit workspace/app default",
        value.is_none(),
        false,
        disabled,
        move |s: &mut State| {
            s.select_session_permission(&default_id, None);
        },
    ));
    for (i, &mode) in info.permission_modes.iter().enumerate() {
        let session_id = bot.session_id.clone();
        rows.push(permission_picker::inline_option(
            theme,
            &format!("prefs-permission-opt-{i}"),
            mode,
            mode.label().to_owned(),
            mode.description(),
            value == Some(mode),
            mode.is_full_access(),
            disabled,
            move |s: &mut State| {
                s.select_session_permission(&session_id, Some(mode));
            },
        ));
    }
    Some(kit::settings_group(theme, "Permission mode", None, rows).key("prefs-permission-mode"))
}

fn private_chat(ses: &OpenSession, bot: &Bot, theme: &Theme) -> El {
    let p = ses;
    let is_private = bot.private;
    let mut rows = vec![kit::setting_row(
        theme,
        "Private chat",
        Some(
            "Hides this chat from you in the app. It is hidden, not encrypted: anyone with access to the database can still read it.",
        ),
        Some(kit::switch(
            theme,
            "prefs-private-switch",
            "Private chat",
            is_private,
            p.private_busy,
            move |s: &mut State| {
                if is_private {
                    s.preferences.session.as_mut().unwrap().private_confirming = true;
                    s.preferences.session.as_mut().unwrap().private_error = None;
                } else {
                    s.set_bot_private(true, None);
                }
            },
        )),
    )];
    if is_private && p.private_confirming {
        let matches = p.fields.private_typed.text.trim() == bot.name;
        let confirm_name = p.fields.private_typed.text.trim().to_owned();
        rows.push(
            col()
                .w_full()
                .padding(space::L)
                .gap(space::M)
                .child(
                    text("The paired person is told first that you can read all messages, including earlier ones, so that nobody is read without knowing it. If that message cannot be delivered, the chat stays private.")
                        .font(theme.text(size::SMALL, 400.0))
                        .color(theme.muted)
                        .wrap()
                        .w_full(),
                )
                .child(kit::text_field(
                    theme,
                    TextField {
                        key: "prefs-private-confirm-input",
                        label: Some(&format!("Type {} to make the chat visible", bot.name)),
                        value: &p.fields.private_typed,
                        placeholder: &bot.name,
                        hint: None,
                        error: None,
                        max_len: None,
                        mono: false,
                        disabled: p.private_busy,
                        edit: |s: &mut State| &mut s.preferences.session.as_mut().unwrap().fields.private_typed,
                        changed: |_, _| {},
                    },
                ))
                .child(
                    row()
                        .w_full()
                        .gap(space::S)
                        .justify_end()
                        .child(kit::small_button(
                            theme,
                            "prefs-private-cancel",
                            None,
                            "Keep private",
                            Look::Quiet,
                            |s: &mut State| {
                                s.preferences.session.as_mut().unwrap().private_confirming = false;
                                s.preferences.session.as_mut().unwrap().fields.private_typed.clear();
                                s.preferences.session.as_mut().unwrap().private_error = None;
                            },
                        ))
                        .child(
                            kit::small_button(
                                theme,
                                "prefs-private-confirm",
                                None,
                                if p.private_busy {
                                    "Telling them…"
                                } else {
                                    "Make visible"
                                },
                                Look::Danger,
                                move |s: &mut State| {
                                    s.set_bot_private(false, Some(confirm_name.clone()));
                                },
                            )
                            .disabled(p.private_busy || !matches)
                            .opacity(if p.private_busy || !matches { 0.5 } else { 1.0 }),
                        ),
                ),
        );
    }
    if is_private && bot.details.private_notice_pending {
        rows.push(
            col().w_full().px(space::L).py(space::M).child(
                text("The chat is hidden. The paired person has not been told yet; mahcode keeps trying.")
                    .font(theme.text(size::SMALL, 400.0))
                    .color(theme.muted)
                    .wrap()
                    .w_full(),
            ),
        );
    }
    if let Some(err) = &p.private_error {
        rows.push(col().w_full().px(space::L).py(space::M).child(kit::notice(
            theme,
            "prefs-private-error",
            Tone::Danger,
            err.clone(),
        )));
    }
    kit::settings_group(theme, "Privacy", None, rows)
}

fn danger_zone(ses: &OpenSession, bot: &Bot, draft: &BotDraft, theme: &Theme) -> El {
    let p = ses;
    let busy = p.busy();
    let mut header_row = row().w_full().gap(space::M).center_y().child(
        col()
            .grow(1.0)
            .min_w(0.0)
            .gap(space::HAIR)
            .child(
                text("Delete bot")
                    .font(theme.text(size::CARD, 500.0))
                    .color(theme.danger),
            )
            .child(
                text("Delete this bot and its session history. This cannot be undone.")
                    .font(theme.text(size::SMALL, 400.0))
                    .color(theme.muted)
                    .wrap()
                    .w_full(),
            ),
    );
    if !p.confirm_delete {
        header_row = header_row.child(
            kit::small_button(
                theme,
                "prefs-delete-open",
                Some(&icons::TRASH),
                "Delete bot",
                Look::Danger,
                |s: &mut State| {
                    s.preferences.session.as_mut().unwrap().delete_error = None;
                    s.preferences.session.as_mut().unwrap().confirm_delete = true;
                },
            )
            .h(30.0)
            .disabled(busy)
            .opacity(if busy { 0.5 } else { 1.0 }),
        );
    }

    let mut body = col()
        .w_full()
        .padding(space::L)
        .gap(space::M)
        .fill(theme.danger.alpha(0.04))
        .child(header_row);

    if p.confirm_delete {
        let mut box_el = col()
            .key("prefs-delete-confirm-box")
            .w_full()
            .padding(space::M + 2.0)
            .gap(space::M)
            .radius(radius::L)
            .fill(theme.panel)
            .border(1.0, theme.danger.alpha(0.3))
            .child(
                text(format!("Permanently delete {} and its session?", bot.name))
                    .font(theme.text(size::SMALL + 0.5, 500.0))
                    .color(theme.fg)
                    .wrap()
                    .w_full(),
            );
        if draft.personal
            && let Some(folder) = &bot.details.folder
        {
            let folder_note = if p.delete_folder {
                format!("The folder and every file in it will be deleted: {folder}")
            } else {
                format!("Its files are kept in: {folder}")
            };
            box_el = box_el.child(
                text(folder_note)
                    .font(theme.text(size::SMALL, 400.0))
                    .color(theme.muted)
                    .wrap()
                    .w_full(),
            );
            if bot.details.folder_created {
                box_el = box_el.child(kit::checkbox_row(
                    theme,
                    "prefs-delete-folder",
                    "Also delete the folder and its files",
                    None,
                    p.delete_folder,
                    p.deleting,
                    |s: &mut State| {
                        s.preferences.session.as_mut().unwrap().delete_folder =
                            !s.preferences.session.as_mut().unwrap().delete_folder;
                    },
                ));
            } else {
                box_el = box_el.child(
                    text("This folder existed before the bot, so it is not deleted.")
                        .font(theme.text(size::SMALL, 400.0))
                        .color(theme.faint)
                        .wrap()
                        .w_full(),
                );
            }
        }
        if let Some(err) = &p.delete_error {
            box_el = box_el.child(kit::notice(
                theme,
                "prefs-delete-error",
                Tone::Danger,
                err.clone(),
            ));
        }
        box_el = box_el.child(
            row()
                .w_full()
                .gap(space::S)
                .justify_end()
                .child(
                    kit::small_button(
                        theme,
                        "prefs-delete-cancel",
                        None,
                        "Cancel",
                        Look::Quiet,
                        |s: &mut State| {
                            s.preferences.session.as_mut().unwrap().delete_error = None;
                            s.preferences.session.as_mut().unwrap().confirm_delete = false;
                        },
                    )
                    .h(30.0)
                    .disabled(p.deleting),
                )
                .child(
                    kit::small_button(
                        theme,
                        "prefs-delete-confirm",
                        Some(&icons::TRASH),
                        if p.deleting {
                            "Deleting…"
                        } else {
                            "Confirm delete"
                        },
                        Look::Danger,
                        State::confirm_delete_bot,
                    )
                    .h(30.0)
                    .disabled(p.deleting)
                    .opacity(if p.deleting { 0.5 } else { 1.0 }),
                ),
        );
        body = body.child(box_el);
    }

    kit::settings_group(theme, "Danger zone", None, vec![body])
}
