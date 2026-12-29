//! Bot Context items list, inline editor, and "What the bot sees" rendered view.
//!
//! Mirrors `ContextItems.tsx`, `ContextItemEditor.tsx`, and `Rendered` in `BotContextModal.tsx`.

use chrono::Utc;
use rune::{El, TextEdit, col, row, text};

use super::super::State;
use super::super::kit::{self, Look, Theme, Tone, focusable, icons, radius, size, space};
use super::context_state::{BotContextSession, ItemDraft};
use crate::model::context::{
    BotContext, BotContextItem, CONTEXT_SECTIONS, PatchContextItem, section_label, status_label,
};
use crate::model::overview::text as ov_text;

const OLD_PAGE: usize = 20;

pub fn rendered_tab(data: &BotContext, theme: &Theme) -> El {
    let over = data.rendered_chars > data.budget_chars && data.budget_chars > 0;
    let ratio = if data.budget_chars > 0 {
        (data.rendered_chars as f32 / data.budget_chars as f32).min(1.0)
    } else {
        0.0
    };
    let heading = if data.building {
        "The page so far"
    } else {
        "What the bot is given"
    };
    let help = if data.building {
        "The bot does not see this yet. It gets the page once its history has been read, from the next compaction."
    } else {
        "Updates from the chat reach the bot at its next compaction. Your edits go with its next message."
    };
    let bar_color = if over { theme.danger } else { theme.accent };
    let mut out = col()
        .w_full()
        .gap(space::S)
        .child(
            text(heading)
                .font(theme.text(size::UI, 600.0))
                .color(theme.fg),
        )
        .child(
            text(help)
                .font(theme.text(size::SMALL, 400.0))
                .color(theme.muted)
                .wrap(),
        )
        .child(
            text(format!(
                "{} of {} characters",
                kit::format_commas(data.rendered_chars),
                kit::format_commas(data.budget_chars)
            ))
            .font(theme.text(size::TINY, 450.0))
            .color(if over { theme.danger } else { theme.muted }),
        )
        .child(kit::bar(theme, ratio, bar_color));
    if data.rendered.is_empty() {
        out = out.child(
            text(if data.building {
                "Nothing on the page yet."
            } else {
                "The page is empty."
            })
            .font(theme.text(size::SMALL, 400.0))
            .color(theme.muted),
        );
    } else {
        out = out.child(
            col()
                .w_full()
                .padding(space::M)
                .radius(radius::M)
                .fill(theme.canvas.alpha(0.6))
                .border(1.0, theme.border)
                .child(
                    text(data.rendered.clone())
                        .font(theme.mono(size::TINY))
                        .color(theme.fg)
                        .wrap()
                        .w_full(),
                ),
        );
    }
    out
}

pub fn editor(ses: &BotContextSession, draft: &ItemDraft, theme: &Theme) -> El {
    let is_edit = draft.base.is_some();
    let current = draft.base.as_ref().and_then(|b| {
        ses.data
            .as_ref()
            .and_then(|d| d.items.iter().find(|i| i.id == b.id))
    });
    let changed = match (&draft.base, current) {
        (Some(base), Some(cur)) => cur.text != base.text || cur.section != base.section,
        _ => false,
    };
    let removed = draft.base.is_some() && current.is_none();

    let mut section_chips = row().w_full().flex_wrap().gap(space::XS);
    for &sec in CONTEXT_SECTIONS {
        let selected = draft.section == sec;
        let sec_id = sec.to_owned();
        let chip_look = if selected { Look::Accent } else { Look::Quiet };
        let mut chip = kit::small_button(
            theme,
            &format!("ctx-sec-{sec}"),
            None,
            section_label(sec),
            chip_look,
            move |s: &mut State| {
                if let Some(d) = s
                    .overview
                    .context_session
                    .as_mut()
                    .and_then(|ses| ses.draft.as_mut())
                {
                    d.section = sec_id.clone();
                }
            },
        );
        if ses.saving {
            chip = chip.disabled(true).opacity(0.45);
        }
        section_chips = section_chips.child(chip);
    }

    let mut form = col()
        .key("ctx-editor")
        .w_full()
        .padding(space::M)
        .gap(space::S)
        .radius(radius::M)
        .fill(theme.accent.alpha(0.06))
        .border(1.0, theme.accent.alpha(0.4))
        .label(if is_edit { "Edit item" } else { "Add item" })
        .child(
            text("Section")
                .font(theme.text(size::TINY, 550.0))
                .color(theme.muted),
        )
        .child(section_chips)
        .child(kit::text_area(
            theme,
            kit::TextArea {
                key: "ctx-editor-text",
                label: Some("Text"),
                value: &draft.text,
                placeholder: "Fact or preference to remember",
                hint: None,
                error: None,
                min_h: 82.0,
                max_h: 200.0,
                mono: false,
                disabled: ses.saving,
                edit: |s: &mut State| {
                    &mut s
                        .overview
                        .context_session
                        .as_mut()
                        .expect("context session")
                        .draft
                        .as_mut()
                        .expect("context draft")
                        .text
                },
                changed: |_, _| {},
            },
        ));

    if !is_edit {
        form = form.child(kit::checkbox_row(
            theme,
            "ctx-editor-pin",
            "Pin, so background updates keep it",
            None,
            draft.pinned,
            ses.saving,
            |s: &mut State| {
                if let Some(d) = s
                    .overview
                    .context_session
                    .as_mut()
                    .and_then(|ses| ses.draft.as_mut())
                {
                    d.pinned = !d.pinned;
                }
            },
        ));
    } else {
        form = form.child(
            text("Saving pins this item, so background updates keep it.")
                .font(theme.text(size::TINY, 400.0))
                .color(theme.faint),
        );
    }

    if changed {
        form = form.child(
            text("This item changed while you were editing. Saving replaces it with your text.")
                .font(theme.text(size::TINY, 450.0))
                .color(theme.shades(Tone::Warn).ink)
                .wrap(),
        );
    }
    if removed {
        form = form.child(
            text("This item was removed while you were editing. Copy your text if you want to keep it.")
                .font(theme.text(size::TINY, 450.0))
                .color(theme.shades(Tone::Warn).ink)
                .wrap(),
        );
    }
    if let Some(err) = &ses.save_error {
        form = form.child(kit::notice(
            theme,
            "ctx-save-error",
            Tone::Danger,
            err.clone(),
        ));
    }

    let can_save = !ses.saving && !draft.text.text.trim().is_empty();
    let mut save_btn = kit::small_button(
        theme,
        "ctx-editor-save",
        None,
        if is_edit { "Save" } else { "Add item" },
        Look::Accent,
        State::save_context_draft,
    );
    if !can_save {
        save_btn = save_btn.disabled(true).opacity(0.45);
    }
    let mut cancel_btn = kit::small_button(
        theme,
        "ctx-editor-cancel",
        None,
        "Cancel",
        Look::Quiet,
        |s: &mut State| {
            if let Some(ses) = s.overview.context_session.as_mut() {
                ses.draft = None;
                ses.save_error = None;
                ses.discarding = false;
            }
        },
    );
    if ses.saving {
        cancel_btn = cancel_btn.disabled(true).opacity(0.45);
    }
    form.child(
        row()
            .w_full()
            .justify_end()
            .gap(space::S)
            .child(cancel_btn)
            .child(save_btn),
    )
}

pub fn items_view(ses: &BotContextSession, items: &[BotContextItem], theme: &Theme) -> El {
    let active: Vec<&BotContextItem> = items.iter().filter(|i| i.status == "active").collect();
    let mut out = col().w_full().gap(space::M);
    if active.is_empty() {
        out = out.child(
            text("No active items.")
                .font(theme.text(size::SMALL, 400.0))
                .color(theme.muted),
        );
    }
    for &section in CONTEXT_SECTIONS {
        let own: Vec<&BotContextItem> = active
            .iter()
            .copied()
            .filter(|i| i.section == section)
            .collect();
        if own.is_empty() {
            continue;
        }
        let mut group = col().w_full().gap(space::XS + 2.0).child(
            text(section_label(section).to_uppercase())
                .font(theme.text(size::TINY, 600.0))
                .color(theme.faint),
        );
        for item in own {
            group = group.child(item_row(ses, item, theme));
        }
        out = out.child(group);
    }
    for (status, label) in [
        ("archived", "Archived"),
        ("done", "Done"),
        ("outdated", "Outdated"),
    ] {
        let mut list: Vec<&BotContextItem> = items.iter().filter(|i| i.status == status).collect();
        if list.is_empty() {
            continue;
        }
        // Payload is oldest-created first; reverse before stable sort so newest-updated is first.
        list.reverse();
        list.sort_by_key(|i| std::cmp::Reverse(i.updated_at));
        out = out.child(collapsed_group(ses, status, label, &list, theme));
    }
    out
}

fn collapsed_group(
    ses: &BotContextSession,
    status: &'static str,
    label: &str,
    items: &[&BotContextItem],
    theme: &Theme,
) -> El {
    let open = ses.collapsed_open.contains(status);
    let shown = ses.collapsed_shown.get(status).copied().unwrap_or(OLD_PAGE);
    let chev = if open {
        &icons::CHEVRON_DOWN
    } else {
        &icons::CHEVRON_RIGHT
    };
    let head = focusable(row(), theme)
        .key(format!("ctx-group-{status}"))
        .w_full()
        .h(36.0)
        .gap(space::XS + 2.0)
        .center_y()
        .role("button")
        .label(format!("{label} ({})", items.len()))
        .on_press(move |s: &mut State| {
            if let Some(ses) = s.overview.context_session.as_mut()
                && !ses.collapsed_open.remove(status)
            {
                ses.collapsed_open.insert(status);
            }
        })
        .child(icons::view(chev, 13.0, theme.muted))
        .child(
            text(format!("{label} ({})", items.len()))
                .font(theme.text(size::SMALL, 550.0))
                .color(theme.muted),
        );
    let mut group = col().w_full().gap(space::XS + 2.0).child(head);
    if open {
        for item in items.iter().take(shown) {
            group = group.child(item_row(ses, item, theme));
        }
        if items.len() > shown {
            let left = items.len() - shown;
            group = group.child(kit::small_button(
                theme,
                &format!("ctx-more-{status}"),
                None,
                &format!("Show more ({left} left)"),
                Look::Quiet,
                move |s: &mut State| {
                    if let Some(ses) = s.overview.context_session.as_mut() {
                        let cur = ses.collapsed_shown.get(status).copied().unwrap_or(OLD_PAGE);
                        ses.collapsed_shown.insert(status, cur + OLD_PAGE);
                    }
                },
            ));
        }
    }
    group
}

fn item_row(ses: &BotContextSession, item: &BotContextItem, theme: &Theme) -> El {
    let open = ses.open_items.contains(&item.id);
    let confirming = ses.confirming_delete.as_deref() == Some(item.id.as_str());
    let chev = if open {
        &icons::CHEVRON_DOWN
    } else {
        &icons::CHEVRON_RIGHT
    };
    let toggle_id = item.id.clone();
    let mut head = row()
        .w_full()
        .gap(space::S)
        .items_start()
        .child(icons::view(chev, 13.0, theme.faint))
        .child(
            text(item.text.clone())
                .font(theme.text(size::CARD, 400.0))
                .color(if item.status == "active" {
                    theme.fg
                } else {
                    theme.muted
                })
                .wrap()
                .grow(1.0)
                .min_w(0.0),
        );
    if item.pinned {
        head = head.child(icons::view(&icons::PIN, 13.0, theme.accent));
    }
    if item.edited_by == "user" {
        head = head.child(kit::badge(theme, Tone::Neutral, None, "Edited by you"));
    }
    if item.status != "active" {
        head = head.child(kit::badge(
            theme,
            Tone::Neutral,
            None,
            status_label(&item.status),
        ));
    }
    let header_btn = focusable(row(), theme)
        .key(format!("ctx-item-{}", item.id))
        .w_full()
        .px(space::S + 2.0)
        .py(space::S)
        .radius(radius::M)
        .hover_fill(theme.fg.alpha(0.03))
        .role("button")
        .label(item.text.clone())
        .on_press(move |s: &mut State| {
            if let Some(ses) = s.overview.context_session.as_mut()
                && !ses.open_items.remove(&toggle_id)
            {
                ses.open_items.insert(toggle_id.clone());
            }
        })
        .child(head);

    let mut card = col()
        .w_full()
        .radius(radius::M)
        .fill(theme.fg.alpha(if theme.dark { 0.025 } else { 0.03 }))
        .border(1.0, theme.hairline)
        .child(header_btn);

    if open {
        let now = Utc::now();
        let confirmed = item.confirmed_at.and_then(ov_text::from_ms).map_or_else(
            || "Never confirmed".to_owned(),
            |at| format!("Last confirmed {}", ov_text::ago(at, now)),
        );
        let updated = ov_text::from_ms(item.updated_at)
            .map_or_else(|| "recently".to_owned(), |at| ov_text::ago(at, now));
        let mut details = col()
            .w_full()
            .pl(space::XL + space::XS)
            .pr(space::S + 2.0)
            .pb(space::S + 2.0)
            .gap(space::S);
        if let Some(quote) = item.source_quote.as_deref().filter(|q| !q.is_empty()) {
            details = details.child(
                col()
                    .w_full()
                    .pl(space::S)
                    .border_sides([0.0, 0.0, 0.0, 2.0], theme.border)
                    .child(
                        text(quote.to_owned())
                            .font(theme.text(size::SMALL, 400.0))
                            .color(theme.muted)
                            .wrap(),
                    ),
            );
        } else {
            details = details.child(
                text("No source quote.")
                    .font(theme.text(size::SMALL, 400.0))
                    .color(theme.faint),
            );
        }
        details = details.child(
            text(format!("{confirmed} · updated {updated}"))
                .font(theme.text(size::TINY, 400.0))
                .color(theme.faint),
        );

        if confirming {
            let del_id = item.id.clone();
            let mut confirm_btn = kit::small_button(
                theme,
                &format!("ctx-del-confirm-{}", item.id),
                None,
                "Confirm delete",
                Look::Danger,
                move |s: &mut State| s.delete_context_item(del_id.clone()),
            );
            if ses.saving {
                confirm_btn = confirm_btn.disabled(true).opacity(0.45);
            }
            details = details.child(
                row()
                    .w_full()
                    .flex_wrap()
                    .gap(space::S)
                    .center_y()
                    .child(
                        text("Delete this item?")
                            .font(theme.text(size::SMALL, 500.0))
                            .color(theme.fg),
                    )
                    .child(kit::small_button(
                        theme,
                        &format!("ctx-del-cancel-{}", item.id),
                        None,
                        "Cancel",
                        Look::Quiet,
                        |s: &mut State| {
                            if let Some(ses) = s.overview.context_session.as_mut() {
                                ses.confirming_delete = None;
                            }
                        },
                    ))
                    .child(confirm_btn),
            );
        } else {
            let edit_item = item.clone();
            let pin_id = item.id.clone();
            let next_pin = !item.pinned;
            let status_id = item.id.clone();
            let next_status = if item.status == "active" {
                "done"
            } else {
                "active"
            };
            let status_btn_label = if item.status == "active" {
                "Mark done"
            } else if item.status == "archived" {
                "Restore"
            } else {
                "Make active"
            };
            let ask_del_id = item.id.clone();
            let busy = ses.saving;
            let mut edit_btn = kit::small_button(
                theme,
                &format!("ctx-edit-{}", item.id),
                None,
                "Edit",
                Look::Quiet,
                move |s: &mut State| {
                    if let Some(ses) = s.overview.context_session.as_mut() {
                        ses.save_error = None;
                        ses.discarding = false;
                        ses.draft = Some(ItemDraft {
                            base: Some(edit_item.clone()),
                            section: edit_item.section.clone(),
                            text: TextEdit::new(edit_item.text.clone()),
                            pinned: edit_item.pinned,
                        });
                    }
                },
            );
            let mut pin_btn = kit::small_button(
                theme,
                &format!("ctx-pin-{}", item.id),
                None,
                if item.pinned { "Unpin" } else { "Pin" },
                Look::Quiet,
                move |s: &mut State| {
                    s.patch_context_item(
                        pin_id.clone(),
                        PatchContextItem {
                            pinned: Some(next_pin),
                            ..Default::default()
                        },
                    );
                },
            );
            let mut status_btn = kit::small_button(
                theme,
                &format!("ctx-status-{}", item.id),
                None,
                status_btn_label,
                Look::Quiet,
                move |s: &mut State| {
                    s.patch_context_item(
                        status_id.clone(),
                        PatchContextItem {
                            status: Some(next_status.to_owned()),
                            ..Default::default()
                        },
                    );
                },
            );
            let mut del_btn = kit::small_button(
                theme,
                &format!("ctx-del-{}", item.id),
                None,
                "Delete",
                Look::Quiet,
                move |s: &mut State| {
                    if let Some(ses) = s.overview.context_session.as_mut() {
                        ses.confirming_delete = Some(ask_del_id.clone());
                    }
                },
            );
            if busy {
                edit_btn = edit_btn.disabled(true).opacity(0.45);
                pin_btn = pin_btn.disabled(true).opacity(0.45);
                status_btn = status_btn.disabled(true).opacity(0.45);
                del_btn = del_btn.disabled(true).opacity(0.45);
            }
            details = details.child(
                row()
                    .w_full()
                    .flex_wrap()
                    .gap(space::XS + 2.0)
                    .child(edit_btn)
                    .child(pin_btn)
                    .child(status_btn)
                    .child(del_btn),
            );
        }
        card = card.child(details);
    }
    card
}
