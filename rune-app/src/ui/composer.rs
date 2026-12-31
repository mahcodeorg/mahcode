//! The open chat's message box, and what floats above it.

use rune::{El, col, row};

use super::kit::{self, icons, space};
use super::{State, Theme, chat, composer_attachments, composer_menu, permission_picker};
use crate::model::model_label;
use crate::model::overview::types::Session;
use crate::model::types::Bot;

/// Key of the message box, which the model picker hangs from.
pub(super) const BOX: &str = "composer-box";

/// Which chat the composer writes to.
pub struct Target<'a> {
    pub session_id: &'a str,
    pub name: &'a str,
    pub selected_model: Option<&'a str>,
    pub private: bool,
    pub personal: bool,
    pub compacting: bool,
    pub summarizing: bool,
}

impl<'a> Target<'a> {
    pub fn from_bot(bot: &'a Bot) -> Self {
        Self {
            session_id: &bot.session_id,
            name: &bot.name,
            selected_model: bot.selected_model.as_deref(),
            private: bot.private,
            personal: bot.personal(),
            compacting: bot.compacting,
            summarizing: bot.summarizing,
        }
    }

    pub fn from_session(
        session_id: &'a str,
        session: Option<&'a Session>,
        fallback_name: &'a str,
    ) -> Self {
        Self {
            session_id,
            name: fallback_name,
            selected_model: session.and_then(|x| x.selected_model.as_deref()),
            private: session.is_some_and(|x| x.private),
            personal: false,
            compacting: session.is_some_and(|x| x.compacting),
            summarizing: session.is_some_and(|x| x.summarizing),
        }
    }
}

/// Below this toolbar width the branch moves behind "More options" (`OVERFLOW_WIDTH_PX`).
const COMPACT_TOOLBAR: f32 = 460.0;
const MORE: &str = "composer-more";

fn compact_toolbar(s: &State) -> bool {
    // The window less the column's margins and the box's own padding.
    s.drawer.window_width() - 2.0 * (space::M + space::S) < COMPACT_TOOLBAR
}

fn more_button(theme: &Theme, session_id: &str) -> El {
    let id = session_id.to_owned();
    kit::icon_button(
        theme,
        MORE,
        &icons::MORE_HORIZONTAL,
        "More options",
        move |s: &mut State| s.composer_more = Some(id.clone()),
    )
}

/// The open "More options" menu of the toolbar, rendered in the window root.
pub fn more_menu(s: &State, theme: &Theme) -> Option<El> {
    let id = s.composer_more.as_deref()?;
    if s.active_page != super::ActivePage::Chat
        || s.chat_id().as_deref() != Some(id)
        || !compact_toolbar(s)
    {
        return None;
    }
    let branch = s.chats.get(id)?.branch.clone()?;
    let copied = branch.clone();
    Some(kit::menu(
        theme,
        kit::MenuSpec {
            key: "composer-more-menu",
            label: "More options",
            anchor: kit::MenuAnchor::KeyEnd(MORE.to_owned()),
            width: 260.0,
        },
        vec![
            kit::MenuEntry::label("Branch"),
            kit::MenuEntry::item(
                "composer-more-branch",
                branch,
                Some(&icons::BRANCH),
                move |s: &mut State, tx: &mut rune::Tx| {
                    s.composer_more = None;
                    tx.copy(copied.clone());
                    s.show_toast("Branch copied", kit::ToastTone::Info);
                },
            )
            .trail(icons::view(&icons::COPY, 14.0, theme.muted)),
        ],
        |s: &mut State, _: &mut rune::Tx| s.composer_more = None,
    ))
}

pub fn view(s: &State, target: Target<'_>, theme: &Theme, narrow: bool) -> El {
    let compacting = target.compacting && !target.summarizing;
    let summarizing = target.summarizing;
    let running = s.running(target.session_id);
    let chat = s.chats.get(target.session_id);
    let stopping = chat.is_some_and(|c| c.stopping);
    let has_attachments = !s.attachments_of(target.session_id).is_empty();
    let empty = s.draft.text.trim().is_empty() && !has_attachments;
    let uploading = s.has_pending_send(target.session_id);
    let preparing = s.has_preparing_attachments(target.session_id);
    let locked = s.handoff_locked(target.session_id);
    let placeholder = if locked {
        "Handing off\u{2026} chat is locked until it finishes".to_owned()
    } else if summarizing {
        "Message sends after the summary".to_owned()
    } else if compacting {
        "Message sends after compaction".to_owned()
    } else if running {
        format!("Add to what {} is doing", target.name)
    } else {
        format!("Message {}", target.name)
    };
    let field = kit::field(
        theme,
        kit::Field {
            key: "draft",
            value: &s.draft,
            placeholder: &placeholder,
            edit: |s: &mut State| &mut s.draft,
            submit: |s: &mut State, tx| s.send_and_follow(tx),
            changed: |s: &mut State, tx| {
                composer_menu::sync_after_edit(s, tx);
                s.save();
            },
        },
    )
    .return_inserts_newline(!s.app_prefs.send_on_enter)
    .role("combobox")
    .on_input_key(composer_menu::on_composer_key)
    .on_input_paste(|s: &mut State, content, tx| s.paste_attachments(content, tx))
    .disabled(locked);
    let strip = composer_attachments::strip_view(s, target.session_id, theme);
    let body = match strip {
        Some(strip) => col().w_full().child(strip).child(field),
        None => field,
    };
    let (name, effort) = model_label::label(target.selected_model, &s.models);
    // Without a catalog, or while compacting or summarizing, the model picker is disabled.
    let choose =
        (!s.choices.is_empty() && !target.private && !compacting && !summarizing && !locked)
            .then_some(State::open_picker);
    let mut leading = vec![
        composer_attachments::attach_button(theme, !target.private && !locked),
        kit::model_label(theme, target.selected_model, &name, effort, choose).shrink(),
    ];
    if !target.personal
        && !target.private
        && let Some(info) = s.session_permissions.get(target.session_id)
        && !info.permission_modes.is_empty()
    {
        let disabled = s.permission_picker_disabled(target.session_id);
        leading.push(permission_picker::button(
            theme,
            info.permission_mode,
            info.effective(),
            disabled,
            State::open_permission_picker,
        ));
    }
    if let Some(branch) = chat.and_then(|c| c.branch.as_deref()) {
        if compact_toolbar(s) {
            leading.push(more_button(theme, target.session_id).disabled(locked));
        } else {
            // A long branch gives way before the model and the mode do.
            leading.push(
                kit::branch_label(theme, branch)
                    .min_w(80.0)
                    .shrink_by(100_000.0),
            );
        }
    }
    // Matches Composer.tsx (`showStopPrimary = running && !hasContent`):
    // while a turn is running (including mid-turn compaction) and the draft is empty, show Stop.
    let action = if running && empty {
        kit::stop_button(theme, stopping, State::stop).disabled(stopping || locked)
    } else {
        kit::send_button(
            theme,
            !empty && !target.private && !uploading && !preparing && !locked,
            |s: &mut State, tx: &mut rune::Tx| s.send_and_follow(tx),
        )
    };
    let mut panel = kit::panel(
        theme,
        s.composer_focused,
        |s: &mut State, focused, tx| {
            s.composer_focused = focused;
            if !focused {
                composer_menu::dismiss_open(s, tx);
            }
        },
        body,
        leading,
        action,
    )
    .key(BOX);
    if running {
        panel = kit::running_glow(theme, panel, s.composer_focused);
    }
    if s.composer_dragging && s.can_attach() {
        panel = panel.child(composer_attachments::drop_overlay(theme));
    }
    let bottom_pad = if theme.insets.keyboard > 0.0 {
        theme.insets.keyboard + space::M
    } else if narrow {
        theme.insets.bottom.max(space::M)
    } else {
        space::M
    };
    col()
        .w_full()
        .items_center()
        .pb(bottom_pad)
        .child(chat::column(narrow).child(row().w_full().child(panel)))
}
