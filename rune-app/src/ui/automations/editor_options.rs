//! "Run settings", "Advanced", sticky footer, and model picker for the automation editor.

use rune::{El, col, row, text};

use super::editor::{
    AutomationEditorState, cancel, ed_mut, field_row, save, section_card, sync_and_preview,
    ttl_target,
};
use crate::model::model_label;
use crate::model::picker::Catalog;
use crate::model::settings::schedule::ScheduleMode;
use crate::ui::State;
use crate::ui::kit::{
    self, Look, TextFieldCb, Theme, focusable, icons, picker, radius, size, space,
};
use crate::ui::preferences::schedules::ttl_field;

pub(super) fn run_section(
    s: &State,
    ed: &AutomationEditorState,
    theme: &Theme,
    ttl_err: Option<&str>,
) -> El {
    let (model_label_text, _) = model_label::label(ed.model.as_deref(), &s.choices);
    let mut model_row = row().w_full().gap(space::S).flex_wrap().center_y().child(
        focusable(row(), theme)
            .key("auto-ed-model-btn")
            .h(36.0)
            .px(space::M)
            .gap(space::S)
            .center_y()
            .radius(radius::L)
            .fill(theme.fg.alpha(0.045))
            .border(1.0, theme.border)
            .hover_fill(theme.fg.alpha(0.07))
            .role("button")
            .label(format!("Model: {model_label_text}"))
            .on_press(|st: &mut State, tx: &mut rune::Tx| {
                picker::open(st, picker_host(), "auto-ed-model-btn", tx);
            })
            .child(
                text(model_label_text)
                    .font(theme.text(size::UI, 450.0))
                    .color(theme.fg),
            )
            .child(icons::view(&icons::CHEVRON_DOWN, 13.0, theme.muted)),
    );
    if ed.model.is_some() {
        model_row = model_row.child(
            kit::small_button(
                theme,
                "auto-ed-model-default",
                None,
                "Use default",
                Look::Quiet,
                |st: &mut State| ed_mut(st).model = None,
            )
            .h(34.0),
        );
    }

    let enabled_row = row()
        .w_full()
        .gap(space::M)
        .items_start()
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(space::HAIR)
                .child(
                    text("Enabled")
                        .font(theme.text(size::SMALL, 500.0))
                        .color(theme.fg),
                )
                .child(
                    text("Paused automations keep their settings but do not run on schedule.")
                        .font(theme.text(size::TINY, 400.0))
                        .color(theme.muted)
                        .wrap()
                        .w_full(),
                ),
        )
        .child(kit::switch(
            theme,
            "auto-ed-enabled",
            "Enabled",
            ed.enabled,
            ed.schedule.saving,
            |st: &mut State| {
                let on = ed_mut(st).enabled;
                ed_mut(st).enabled = !on;
            },
        ));

    section_card(
        theme,
        "Run settings",
        vec![
            field_row(
                theme,
                "Model",
                Some("Leave on the default to use the daemon’s active model."),
                None,
                model_row,
            ),
            ttl_field(&ed.ttl, theme, ed.schedule.saving, ttl_err, ttl_target),
            enabled_row,
        ],
    )
}

pub(super) fn advanced_section(ed: &AutomationEditorState, theme: &Theme) -> El {
    let adv_header = focusable(row(), theme)
        .key("auto-ed-adv-toggle")
        .w_full()
        .h(46.0)
        .px(space::L)
        .gap(space::S)
        .center_y()
        .hover_fill(theme.fg.alpha(0.03))
        .role("button")
        .label("Advanced")
        .on_press(|st: &mut State| {
            let open = ed_mut(st).advanced_open;
            ed_mut(st).advanced_open = !open;
        })
        .child(icons::view(
            if ed.advanced_open {
                &icons::CHEVRON_DOWN
            } else {
                &icons::CHEVRON_RIGHT
            },
            14.0,
            theme.muted,
        ))
        .child(
            text("Advanced")
                .font(theme.text(size::UI, 600.0))
                .color(theme.fg),
        );

    let mut adv_card = col()
        .key("auto-ed-advanced")
        .w_full()
        .radius(radius::XL)
        .fill(theme.panel)
        .border(1.0, theme.hairline)
        .child(adv_header);

    if ed.advanced_open {
        let mut adv_body = col()
            .w_full()
            .px(space::L)
            .pb(space::L)
            .gap(space::L)
            .child(radio_list(
                theme,
                "auto-ed-overlap",
                "If the previous run is still running",
                &ed.overlap,
                &[
                    ("skip", "Skip this run", None),
                    ("allow", "Allow parallel runs", None),
                ],
                |st, val| ed_mut(st).overlap = val.to_owned(),
            ))
            .child(radio_list(
                theme,
                "auto-ed-catchup",
                "After the daemon was offline",
                &ed.catch_up,
                &[
                    ("skip", "Skip missed runs", None),
                    (
                        "run_once",
                        "Run once",
                        Some("One catch-up run, however many times were missed."),
                    ),
                ],
                |st, val| ed_mut(st).catch_up = val.to_owned(),
            ));

        if ed.schedule.builder.mode != ScheduleMode::Once {
            adv_body = adv_body.child(field_row(
                theme,
                "Active between",
                Some("Optional. Both days included, in the schedule’s time zone."),
                None,
                row()
                    .w_full()
                    .gap(space::S)
                    .flex_wrap()
                    .center_y()
                    .child(col().w(140.0).child(kit::text_field_cb(
                        theme,
                        TextFieldCb {
                            key: "auto-ed-active-from",
                            value: &ed.active_from,
                            placeholder: "YYYY-MM-DD",
                            label: "Active from date",
                            mono: true,
                            disabled: ed.schedule.saving,
                            error: false,
                            max_len: Some(10),
                        },
                        |st: &mut State| &mut ed_mut(st).active_from,
                        |st, _| sync_and_preview(st),
                    )))
                    .child(
                        text("and")
                            .font(theme.text(size::SMALL, 400.0))
                            .color(theme.muted),
                    )
                    .child(col().w(140.0).child(kit::text_field_cb(
                        theme,
                        TextFieldCb {
                            key: "auto-ed-active-until",
                            value: &ed.active_until,
                            placeholder: "YYYY-MM-DD",
                            label: "Active until date",
                            mono: true,
                            disabled: ed.schedule.saving,
                            error: false,
                            max_len: Some(10),
                        },
                        |st: &mut State| &mut ed_mut(st).active_until,
                        |st, _| sync_and_preview(st),
                    ))),
            ));
        }

        adv_body = adv_body.child(field_row(
            theme,
            "Agent profile",
            Some("Optional agent name from .mahcode/agents; empty uses the default agent."),
            None,
            col().w_full().max_w(320.0).child(kit::text_field_cb(
                theme,
                TextFieldCb {
                    key: "auto-ed-agent",
                    value: &ed.agent,
                    placeholder: "Default",
                    label: "Agent profile",
                    mono: false,
                    disabled: ed.schedule.saving,
                    error: false,
                    max_len: None,
                },
                |st: &mut State| &mut ed_mut(st).agent,
                |_, _| {},
            )),
        ));
        adv_card = adv_card.child(adv_body);
    }

    adv_card
}

pub(super) fn footer_bar(
    ed: &AutomationEditorState,
    theme: &Theme,
    max_width: f32,
    narrow: bool,
    blocked: bool,
    has_form_errors: bool,
) -> El {
    let save_off = ed.schedule.saving || blocked;
    let save_label = if ed.schedule.saving {
        "Saving…"
    } else if ed.editing_id.is_some() {
        "Save changes"
    } else {
        "Create automation"
    };
    let footer_err = ed
        .form_error
        .as_deref()
        .or_else(|| (ed.submitted && has_form_errors).then_some("Fix the highlighted fields"));

    let bottom_pad = if narrow {
        if theme.insets.keyboard > 0.0 {
            theme.insets.keyboard + space::M
        } else {
            theme.insets.bottom.max(space::M)
        }
    } else {
        space::M
    };
    row()
        .w_full()
        .shrink_by(0.0)
        .pb(bottom_pad)
        .justify_center()
        .fill(theme.canvas)
        .border_sides([1.0, 0.0, 0.0, 0.0], theme.hairline)
        .child(
            row()
                .w_full()
                .max_w(max_width)
                .px(if narrow { space::L } else { space::XL })
                .pt(space::M)
                .gap(space::S)
                .center_y()
                .child(
                    text(footer_err.unwrap_or("").to_owned())
                        .font(theme.text(size::SMALL, 450.0))
                        .color(theme.danger)
                        .grow(1.0)
                        .min_w(0.0)
                        .truncate(),
                )
                .child(
                    kit::small_button_unless(
                        ed.schedule.saving,
                        theme,
                        "auto-ed-cancel",
                        None,
                        "Cancel",
                        Look::Quiet,
                        cancel,
                    )
                    .h(34.0),
                )
                .child(
                    kit::small_button_unless(
                        save_off,
                        theme,
                        "auto-ed-save",
                        None,
                        save_label,
                        Look::Accent,
                        save,
                    )
                    .h(34.0),
                ),
        )
}

pub(super) fn picker_data(s: &State) -> picker::Data<'_> {
    let value = s
        .automations
        .editor
        .as_ref()
        .and_then(|ed| ed.model.as_deref());
    picker::Data {
        catalog: Catalog {
            models: &s.choices,
            favorites: s.favorites.as_deref(),
            engines: &s.engines,
        },
        value,
    }
}

pub(super) fn picker_host() -> picker::Host<State> {
    picker::Host {
        state: |s| &mut s.automations.editor.as_mut().unwrap().model_picker,
        data: picker_data,
        change: |s, id, _| {
            if let Some(ed) = s.automations.editor.as_mut() {
                ed.model = Some(id);
            }
        },
        favorite: State::toggle_favorite,
    }
}

fn radio_list(
    theme: &Theme,
    key_prefix: &str,
    label: &str,
    current: &str,
    options: &[(&'static str, &'static str, Option<&'static str>)],
    on_pick: fn(&mut State, &'static str),
) -> El {
    let mut list = col().w_full().gap(space::XS);
    for (id, opt_label, hint) in options {
        let selected = current == *id;
        let val = *id;
        let dot = row()
            .size(16.0, 16.0)
            .shrink_by(0.0)
            .center()
            .radius(8.0)
            .border(1.5, if selected { theme.accent } else { theme.border })
            .children(selected.then(|| row().size(8.0, 8.0).radius(4.0).fill(theme.accent)));
        let mut copy = col().grow(1.0).min_w(0.0).child(
            text((*opt_label).to_owned())
                .font(theme.text(size::SMALL, 450.0))
                .color(theme.fg),
        );
        if let Some(h) = hint {
            copy = copy.child(
                text((*h).to_owned())
                    .font(theme.text(size::TINY, 400.0))
                    .color(theme.muted)
                    .wrap()
                    .w_full(),
            );
        }
        list = list.child(
            focusable(row(), theme)
                .key(format!("{key_prefix}-{id}"))
                .w_full()
                .px(space::S)
                .py(space::XS + 2.0)
                .gap(space::S)
                .items_start()
                .radius(radius::M)
                .hover_fill(theme.fg.alpha(0.04))
                .role("radio")
                .label((*opt_label).to_owned())
                .on_press(move |st: &mut State| on_pick(st, val))
                .child(dot)
                .child(copy),
        );
    }
    col()
        .w_full()
        .gap(space::XS)
        .child(
            text(label.to_owned())
                .font(theme.text(size::SMALL, 500.0))
                .color(theme.fg),
        )
        .child(list)
}
