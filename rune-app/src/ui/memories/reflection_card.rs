//! Self-reflection settings card (`ReflectionSection.tsx`).

use rune::{El, col, el, row, text};

use super::super::State;
use super::super::kit::{self, Look, TextFieldCb, Theme, focusable, icons, radius, size, space};
use super::reflection::{MODEL_ANCHOR_KEY, model_label};

/// Switches, reflection model, schedule fields and the agent-memory switch.
pub(super) fn card(s: &State, theme: &Theme, narrow: bool) -> El {
    let mem = &s.memories;
    let model_text = model_label(s, mem.draft.model.as_deref());
    let mut model_controls = row().gap(space::XS).center_y().shrink_by(0.0).child(
        focusable(row(), theme)
            .key(MODEL_ANCHOR_KEY)
            .h(34.0)
            .max_w(260.0)
            .px(space::M)
            .gap(space::S)
            .center_y()
            .radius(radius::M)
            .fill(theme.fg.alpha(0.045))
            .border(1.0, theme.border)
            .role("button")
            .label(format!("Reflection model: {model_text}"))
            .hover_fill(theme.fg.alpha(0.07))
            .on_press(|st: &mut State, tx: &mut rune::Tx| st.open_reflection_model_picker(tx))
            .child(
                text(model_text)
                    .font(theme.text(size::SMALL, 450.0))
                    .color(if mem.draft.model.is_some() {
                        theme.fg
                    } else {
                        theme.muted
                    })
                    .truncate()
                    .min_w(0.0),
            )
            .child(icons::view(&icons::CHEVRONS_UP_DOWN, 12.0, theme.muted)),
    );
    if mem.draft.model.is_some() {
        model_controls = model_controls.child(kit::small_button(
            theme,
            "memories-reflection-model-clear",
            None,
            "Clear",
            Look::Quiet,
            State::clear_reflection_model,
        ));
    }

    let model_row = if narrow {
        col()
            .w_full()
            .padding(space::L)
            .gap(space::S)
            .child(
                col()
                    .w_full()
                    .gap(space::HAIR)
                    .child(
                        text("Reflection model")
                            .font(theme.text(size::UI, 500.0))
                            .color(theme.fg),
                    )
                    .child(
                        text("Direct provider model used for reflection (external CLI engines excluded).")
                            .font(theme.text(size::SMALL, 400.0))
                            .color(theme.muted)
                            .wrap()
                            .w_full(),
                    ),
            )
            .child(model_controls)
    } else {
        row()
            .w_full()
            .padding(space::L)
            .gap(space::M)
            .center_y()
            .child(
                col()
                    .grow(1.0)
                    .min_w(0.0)
                    .gap(space::HAIR)
                    .child(
                        text("Reflection model")
                            .font(theme.text(size::UI, 500.0))
                            .color(theme.fg),
                    )
                    .child(
                        text("Direct provider model used for reflection (external CLI engines excluded).")
                            .font(theme.text(size::SMALL, 400.0))
                            .color(theme.muted)
                            .wrap()
                            .w_full(),
                    ),
            )
            .child(model_controls)
    };

    let run_at_field = col()
        .grow(1.0)
        .min_w(0.0)
        .gap(space::XS)
        .child(
            text("Run at (local time)")
                .font(theme.text(size::SMALL, 500.0))
                .color(theme.fg),
        )
        .child(kit::text_field_cb(
            theme,
            TextFieldCb {
                key: "memories-run-at",
                value: &mem.run_at_edit,
                placeholder: "03:00",
                label: "Run at (local time)",
                mono: false,
                disabled: mem.reflection_loading,
                error: false,
                max_len: None,
            },
            |st: &mut State| &mut st.memories.run_at_edit,
            |st: &mut State, _| st.sync_reflection_text_fields(),
        ));

    let min_idle_field = col()
        .grow(1.0)
        .min_w(0.0)
        .gap(space::XS)
        .child(field_label(
            theme,
            "Min idle (minutes) · 5–10080",
            s.min_idle_invalid(),
        ))
        .child(kit::text_field_cb(
            theme,
            TextFieldCb {
                key: "memories-min-idle",
                value: &mem.min_idle_edit,
                placeholder: "60",
                label: "Min idle minutes",
                mono: false,
                disabled: mem.reflection_loading,
                error: s.min_idle_invalid(),
                max_len: None,
            },
            |st: &mut State| &mut st.memories.min_idle_edit,
            |st: &mut State, _| st.sync_reflection_text_fields(),
        ));

    let max_sessions_field = col()
        .grow(1.0)
        .min_w(0.0)
        .gap(space::XS)
        .child(field_label(
            theme,
            "Max sessions / run · 1–500",
            s.max_sessions_invalid(),
        ))
        .child(kit::text_field_cb(
            theme,
            TextFieldCb {
                key: "memories-max-sessions",
                value: &mem.max_sessions_edit,
                placeholder: "50",
                label: "Max sessions per run",
                mono: false,
                disabled: mem.reflection_loading,
                error: s.max_sessions_invalid(),
                max_len: None,
            },
            |st: &mut State| &mut st.memories.max_sessions_edit,
            |st: &mut State, _| st.sync_reflection_text_fields(),
        ));

    let schedule_row = if narrow {
        col()
            .w_full()
            .padding(space::L)
            .gap(space::M)
            .child(run_at_field)
            .child(min_idle_field)
            .child(max_sessions_field)
    } else {
        row()
            .w_full()
            .padding(space::L)
            .gap(space::M)
            .child(run_at_field)
            .child(min_idle_field)
            .child(max_sessions_field)
    };

    col()
        .key("memories-reflection-card")
        .w_full()
        .radius(radius::XL)
        .clip_rounded(radius::XL)
        .fill(theme.fg.alpha(0.025))
        .border(1.0, theme.hairline)
        .child(
            row()
                .w_full()
                .padding(space::L)
                .gap(space::M)
                .center_y()
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(space::HAIR)
                        .child(
                            text("Nightly self-reflection")
                                .font(theme.text(size::UI, 500.0))
                                .color(theme.fg),
                        )
                        .child(
                            text("Periodically review idle sessions and extract durable preferences and facts.")
                                .font(theme.text(size::SMALL, 400.0))
                                .color(theme.muted)
                                .wrap()
                                .w_full(),
                        ),
                )
                .child(kit::switch(
                    theme,
                    "memories-reflection-enabled",
                    "Nightly self-reflection",
                    mem.draft.enabled,
                    mem.reflection_loading,
                    |st: &mut State| st.set_reflection_enabled(!st.memories.draft.enabled),
                )),
        )
        .child(el().w_full().h(1.0).fill(theme.hairline))
        .child(model_row)
        .child(el().w_full().h(1.0).fill(theme.hairline))
        .child(schedule_row)
        .child(el().w_full().h(1.0).fill(theme.hairline))
        .child(
            row()
                .w_full()
                .padding(space::L)
                .gap(space::M)
                .center_y()
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(space::HAIR)
                        .child(
                            text("Let agents use memory")
                                .font(theme.text(size::UI, 500.0))
                                .color(theme.fg),
                        )
                        .child(
                            text("Adds a memory tool for native models and exposes memory MCP tools. External CLI engines (Claude Code, Antigravity) can read and save memories through the mahcode MCP server.")
                                .font(theme.text(size::SMALL, 400.0))
                                .color(theme.muted)
                                .wrap()
                                .w_full(),
                        ),
                )
                .child(kit::switch(
                    theme,
                    "memories-expose-to-agents",
                    "Let agents use memory",
                    mem.draft.expose_to_agents,
                    mem.reflection_loading,
                    |st: &mut State| {
                        st.set_reflection_expose_to_agents(!st.memories.draft.expose_to_agents)
                    },
                )),
        )
}

/// Label line of a number field; it turns red with the field when the value is out of range.
fn field_label(theme: &Theme, label: &'static str, invalid: bool) -> El {
    text(label)
        .font(theme.text(size::SMALL, 500.0))
        .color(if invalid { theme.danger } else { theme.fg })
        .truncate()
        .min_w(0.0)
        .w_full()
}
