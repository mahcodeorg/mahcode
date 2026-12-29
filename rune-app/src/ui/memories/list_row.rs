//! One memory row, group header and group toggle (`MemoryRow.tsx`).

use rune::{El, col, el, row, text};

use super::super::State;
use super::super::kit::{self, Look, TextArea, Theme, Tone, focusable, icons, radius, size, space};
use super::list::MemoryListEntry;
use super::{disabled_button, relative_time};
use crate::model::settings::memory::{MemoryRecord, MemoryStatus};

struct RowRender<'a> {
    key: &'a str,
    memory: &'a MemoryRecord,
    is_first: bool,
    is_last: bool,
    editing: bool,
    confirm_delete: bool,
    busy: bool,
}

fn render_memory_row(s: &State, theme: &Theme, item: RowRender<'_>) -> El {
    let RowRender {
        key,
        memory,
        is_first,
        is_last,
        editing,
        confirm_delete,
        busy,
    } = item;
    let pinned = memory.status == MemoryStatus::Pinned;
    let id = memory.id.clone();

    let mut content_col = col().w_full().padding(space::L).gap(space::S);
    if editing {
        let save_id = id.clone();
        let save_disabled = s.memories.edit_content.text.trim().is_empty() || busy;
        let save_btn = if save_disabled {
            disabled_button(theme, &format!("memories-save-edit-{id}"), "Save").h(28.0)
        } else {
            kit::small_button(
                theme,
                &format!("memories-save-edit-{id}"),
                Some(&icons::TICK),
                "Save",
                Look::Accent,
                move |st: &mut State| st.save_edit_memory(save_id.clone()),
            )
            .h(28.0)
        };
        content_col = content_col
            .child(
                col()
                    .key(format!("memories-edit-box-{id}"))
                    .w_full()
                    .child(kit::text_area(
                        theme,
                        TextArea {
                            key: "memories-edit-textarea",
                            label: None,
                            value: &s.memories.edit_content,
                            placeholder: "Memory content…",
                            hint: None,
                            error: None,
                            min_h: 72.0,
                            max_h: 160.0,
                            mono: false,
                            disabled: busy,
                            edit: |st: &mut State| &mut st.memories.edit_content,
                            changed: |_, _| {},
                        },
                    )),
            )
            .child(
                row()
                    .key(format!("memories-edit-actions-{id}"))
                    .w_full()
                    .justify_end()
                    .gap(space::XS)
                    .child(
                        kit::small_button(
                            theme,
                            &format!("memories-cancel-edit-{id}"),
                            None,
                            "Cancel",
                            Look::Quiet,
                            State::cancel_edit_memory,
                        )
                        .h(28.0),
                    )
                    .child(save_btn),
            );
    } else {
        let reject_id = id.clone();
        let del_id = id.clone();
        let confirm_id = id.clone();
        let pin_status = memory.status;

        let pin_btn = focusable(row(), theme)
            .key(format!("memories-pin-{id}"))
            .size(28.0, 28.0)
            .shrink_by(0.0)
            .radius(radius::S)
            .center()
            .role("button")
            .label(if pinned { "Unpin memory" } else { "Pin memory" })
            .hover_fill(theme.raised)
            .on_press({
                let pin_id = id.clone();
                move |st: &mut State| st.toggle_pin_memory(pin_id.clone(), pin_status)
            })
            .child(icons::view(
                &icons::PIN,
                14.0,
                if pinned { theme.accent } else { theme.muted },
            ));

        let mut action_bar = row()
            .shrink_by(0.0)
            .gap(space::HAIR)
            .center_y()
            .child(pin_btn)
            .child(kit::icon_button(
                theme,
                &format!("memories-edit-{id}"),
                &icons::PENCIL,
                "Edit memory",
                {
                    let edit_id = id.clone();
                    let edit_text = memory.content.clone();
                    move |st: &mut State| st.start_edit_memory(edit_id.clone(), edit_text.clone())
                },
            ));

        if memory.status != MemoryStatus::Rejected {
            action_bar = action_bar.child(kit::icon_button(
                theme,
                &format!("memories-reject-{id}"),
                &icons::CLOSE_CIRCLE,
                "Reject memory (won't be relearned)",
                move |st: &mut State| st.reject_memory(reject_id.clone()),
            ));
        }

        if confirm_delete {
            action_bar = action_bar
                .child(
                    kit::small_button(
                        theme,
                        &format!("memories-confirm-delete-{id}"),
                        None,
                        "Confirm",
                        Look::Danger,
                        move |st: &mut State| st.confirm_delete_memory(confirm_id.clone()),
                    )
                    .h(26.0),
                )
                .child(
                    kit::small_button(
                        theme,
                        &format!("memories-cancel-delete-{id}"),
                        None,
                        "Cancel",
                        Look::Quiet,
                        State::cancel_delete_memory,
                    )
                    .h(26.0),
                );
        } else {
            action_bar = action_bar.child(kit::icon_button(
                theme,
                &format!("memories-delete-{id}"),
                &icons::TRASH,
                "Delete memory",
                move |st: &mut State| st.ask_delete_memory(del_id.clone()),
            ));
        }

        content_col = content_col.child(
            row()
                .key(format!("memories-row-body-{id}"))
                .w_full()
                .gap(space::S)
                .child(
                    text(memory.content.clone())
                        .font(theme.text(size::UI, 400.0))
                        .color(theme.fg)
                        .wrap()
                        .grow(1.0)
                        .min_w(0.0),
                )
                .child(action_bar),
        );
    }

    let mut meta = row()
        .key(format!("memories-meta-{id}"))
        .w_full()
        .gap(space::XS + 2.0)
        .center_y()
        .child(kit::chip(theme, memory.kind.label()).key(format!("memories-kind-{id}")));
    if pinned {
        meta = meta.child(
            kit::status(theme, Tone::Accent, "Pinned").key(format!("memories-pinned-badge-{id}")),
        );
    }
    if memory.status == MemoryStatus::Rejected {
        meta = meta.child(
            kit::status(theme, Tone::Danger, "Rejected")
                .key(format!("memories-rejected-badge-{id}")),
        );
    }
    if memory.status == MemoryStatus::Superseded {
        meta = meta.child(
            kit::status(theme, Tone::Neutral, "Superseded")
                .key(format!("memories-superseded-badge-{id}")),
        );
    }
    let pct = (memory.confidence * 100.0).round() as i64;
    meta = meta
        .child(
            text(format!("{pct}%"))
                .key(format!("memories-pct-{id}"))
                .font(theme.text(size::TINY, 450.0))
                .color(theme.muted),
        )
        .child(
            text(format!("· {}×", memory.confirm_count))
                .key(format!("memories-confirms-{id}"))
                .font(theme.text(size::TINY, 450.0))
                .color(theme.muted),
        )
        .child(
            text(format!("· {}", memory.source.label()))
                .key(format!("memories-source-{id}"))
                .font(theme.text(size::TINY, 450.0))
                .color(theme.muted),
        )
        .child(
            text(format!("· {}", relative_time(&memory.last_confirmed_at)))
                .key(format!("memories-time-{id}"))
                .font(theme.text(size::TINY, 450.0))
                .color(theme.muted),
        );
    content_col = content_col.child(meta);

    let mut card_row = col()
        .key(key.to_owned())
        .w_full()
        .fill(theme.fg.alpha(0.025))
        .border_sides(
            [0.0, 1.0, if is_last { 1.0 } else { 0.0 }, 1.0],
            theme.hairline,
        );
    if is_last {
        card_row.vis.set_radii([0.0, 0.0, radius::XL, radius::XL]);
    }
    if !is_first {
        card_row = card_row.child(el().w_full().h(1.0).fill(theme.hairline));
    }
    card_row.child(content_col)
}

pub(super) fn render_entry(s: &State, theme: &Theme, entry: &MemoryListEntry) -> El {
    match entry {
        MemoryListEntry::GroupHeader {
            key,
            group_key,
            label,
            is_project,
            count,
            collapsed,
            leading_gap,
        } => {
            let gk = group_key.clone();
            let chevron = if *collapsed {
                &icons::CHEVRON_RIGHT
            } else {
                &icons::CHEVRON_DOWN
            };
            let scope_icon = if *is_project {
                &icons::FOLDER
            } else {
                &icons::GLOBE
            };
            let mut head = focusable(row(), theme)
                .key(format!("{key}-btn"))
                .w_full()
                .px(space::L)
                .py(space::S)
                .gap(space::S)
                .center_y()
                .role("button")
                .label(label.clone())
                .fill(theme.fg.alpha(0.04))
                .hover_fill(theme.fg.alpha(0.07))
                .border_sides(
                    [1.0, 1.0, if *collapsed { 1.0 } else { 0.0 }, 1.0],
                    theme.hairline,
                )
                .on_press(move |st: &mut State| st.toggle_memory_group_collapsed(gk.clone()))
                .child(icons::view(chevron, 13.0, theme.muted))
                .child(icons::view(scope_icon, 13.0, theme.muted))
                .child(
                    text(label.clone())
                        .font(theme.text(size::SMALL, 600.0))
                        .color(theme.fg)
                        .truncate()
                        .grow(1.0)
                        .min_w(0.0),
                )
                .child(kit::status(theme, Tone::Neutral, &count.to_string()));

            if *collapsed {
                head.vis
                    .set_radii([radius::XL, radius::XL, radius::XL, radius::XL]);
            } else {
                head.vis.set_radii([radius::XL, radius::XL, 0.0, 0.0]);
            }

            let mut wrap = col().key(key.clone()).w_full();
            if *leading_gap {
                wrap = wrap.pt(space::L);
            }
            wrap.child(head)
        }
        MemoryListEntry::Row {
            key,
            memory,
            is_first,
            is_last,
            editing,
            confirm_delete,
            busy,
        } => render_memory_row(
            s,
            theme,
            RowRender {
                key,
                memory,
                is_first: *is_first,
                is_last: *is_last,
                editing: *editing,
                confirm_delete: *confirm_delete,
                busy: *busy,
            },
        ),
        MemoryListEntry::GroupToggle {
            key,
            group_key,
            total,
            expanded,
        } => {
            let gk = group_key.clone();
            let label = if *expanded {
                "Show fewer".to_owned()
            } else {
                format!("Show all {total}")
            };
            let mut btn = focusable(row(), theme)
                .key(key.clone())
                .w_full()
                .px(space::L)
                .py(space::S)
                .role("button")
                .label(label.clone())
                .fill(theme.fg.alpha(0.025))
                .hover_fill(theme.fg.alpha(0.05))
                .border_sides([1.0, 1.0, 1.0, 1.0], theme.hairline)
                .on_press(move |st: &mut State| st.toggle_memory_group_expanded(gk.clone()))
                .child(
                    text(label)
                        .font(theme.text(size::SMALL, 500.0))
                        .color(theme.muted),
                );
            btn.vis.set_radii([0.0, 0.0, radius::XL, radius::XL]);
            btn
        }
    }
}
