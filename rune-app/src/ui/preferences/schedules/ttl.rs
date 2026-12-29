//! "Auto-delete sessions" toggle + preset chips + custom duration, matching `TtlField.tsx`.

use rune::{El, TextEdit, col, row, text};

use crate::model::automations::{
    DEFAULT_TTL_SECONDS, TTL_PRESETS, TtlUnit, is_ttl_preset, parts_to_ttl, ttl_to_parts,
    validate_ttl,
};
use crate::ui::State;
use crate::ui::kit::{
    self, Select, SelectOption, TextFieldCb, Theme, focusable, radius, size, space,
};

const TTL_UNIT_OPTS: &[SelectOption<'static>] = &[
    SelectOption {
        value: "minutes",
        label: "minutes",
    },
    SelectOption {
        value: "hours",
        label: "hours",
    },
    SelectOption {
        value: "days",
        label: "days",
    },
];

pub struct TtlFieldState {
    pub enabled: bool,
    pub custom: bool,
    pub value: TextEdit,
    pub unit: TtlUnit,
    pub seconds: Option<u64>,
    pub unit_menu_open: bool,
}

impl TtlFieldState {
    pub fn new(session_ttl_seconds: Option<u64>) -> Self {
        let secs = session_ttl_seconds.unwrap_or(DEFAULT_TTL_SECONDS);
        let (val, unit) = ttl_to_parts(secs);
        Self {
            enabled: session_ttl_seconds.is_some(),
            custom: !is_ttl_preset(secs),
            value: TextEdit::new(val.to_string()),
            unit,
            seconds: Some(secs),
            unit_menu_open: false,
        }
    }

    pub fn validation_error(&self) -> Option<&'static str> {
        if !self.enabled {
            None
        } else {
            validate_ttl(self.seconds)
        }
    }

    pub fn effective_seconds(&self) -> Option<u64> {
        self.enabled.then_some(self.seconds).flatten()
    }

    fn sync_custom(&mut self) {
        let parsed = self.value.text.trim().parse::<u64>().ok();
        self.seconds = parsed.map(|v| parts_to_ttl(v, self.unit));
    }
}

pub fn ttl_field(
    ttl: &TtlFieldState,
    theme: &Theme,
    disabled: bool,
    error: Option<&str>,
    target: fn(&mut State) -> Option<&mut TtlFieldState>,
) -> El {
    let header = row()
        .w_full()
        .gap(space::M)
        .items_start()
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(space::HAIR)
                .child(
                    text("Auto-delete sessions")
                        .font(theme.text(size::SMALL, 500.0))
                        .color(theme.fg),
                )
                .child(
                    text("Each run’s session is deleted after this long without activity.")
                        .font(theme.text(size::TINY, 400.0))
                        .color(theme.muted)
                        .wrap()
                        .w_full(),
                ),
        )
        .child(kit::switch(
            theme,
            "auto-ttl-switch",
            "Auto-delete sessions",
            ttl.enabled,
            disabled,
            move |s: &mut State| {
                if let Some(t) = target(s) {
                    t.enabled = !t.enabled;
                    t.unit_menu_open = false;
                }
            },
        ));

    let mut out = col().w_full().gap(space::S).child(header);
    if !ttl.enabled {
        return out;
    }

    let mut presets = row().w_full().gap(space::XS).flex_wrap();
    for (label, secs) in TTL_PRESETS {
        let active = !ttl.custom && ttl.seconds == Some(*secs);
        let secs_val = *secs;
        presets = presets.child(
            ttl_chip(theme, format!("auto-ttl-preset-{secs_val}"), label, active).on_press(
                move |s: &mut State| {
                    if let Some(t) = target(s) {
                        t.custom = false;
                        t.seconds = Some(secs_val);
                        t.unit_menu_open = false;
                    }
                },
            ),
        );
    }
    presets = presets.child(
        ttl_chip(theme, "auto-ttl-custom".into(), "Custom", ttl.custom).on_press(
            move |s: &mut State| {
                if let Some(t) = target(s) {
                    t.custom = true;
                    let base = t.seconds.unwrap_or(3600);
                    let (v, u) = ttl_to_parts(base);
                    t.value = TextEdit::new(v.to_string());
                    t.unit = u;
                    t.seconds = Some(parts_to_ttl(v, u));
                }
            },
        ),
    );
    out = out.child(presets);

    if ttl.custom {
        let custom_row = row()
            .w_full()
            .gap(space::S)
            .center_y()
            .child(col().w(96.0).child(kit::text_field_cb(
                theme,
                TextFieldCb {
                    key: "auto-ttl-value",
                    value: &ttl.value,
                    placeholder: "7",
                    label: "Delete after (amount)",
                    mono: true,
                    disabled,
                    error: error.is_some(),
                    max_len: None,
                },
                move |s: &mut State| &mut target(s).expect("ttl state").value,
                move |s: &mut State, _| {
                    if let Some(t) = target(s) {
                        t.sync_custom();
                    }
                },
            )))
            .child(kit::select(
                theme,
                Select {
                    key: "auto-ttl-unit",
                    label: "Delete after (unit)",
                    options: TTL_UNIT_OPTS,
                    current: ttl.unit.label(),
                    open: ttl.unit_menu_open,
                    disabled,
                    error: false,
                },
                move |s: &mut State| {
                    if let Some(t) = target(s) {
                        t.unit_menu_open = !t.unit_menu_open;
                    }
                },
            ));
        out = out.child(custom_row);
    }

    if let Some(err) = error {
        out = out.child(
            text(err.to_owned())
                .font(theme.text(size::TINY, 450.0))
                .color(theme.danger),
        );
    } else if ttl.custom {
        out = out.child(
            text("Between 5 minutes and 90 days.")
                .font(theme.text(size::TINY, 400.0))
                .color(theme.muted),
        );
    }

    out
}

pub fn ttl_menu(
    ttl: &TtlFieldState,
    theme: &Theme,
    target: fn(&mut State) -> Option<&mut TtlFieldState>,
) -> Option<El> {
    if !ttl.enabled || !ttl.custom || !ttl.unit_menu_open {
        return None;
    }
    Some(kit::select_menu(
        theme,
        "auto-ttl-unit",
        TTL_UNIT_OPTS,
        ttl.unit.label(),
        130.0,
        move |s: &mut State, i| {
            if let Some(t) = target(s) {
                t.unit = TtlUnit::ALL[i.min(2)];
                t.unit_menu_open = false;
                t.sync_custom();
            }
        },
        move |s: &mut State| {
            if let Some(t) = target(s) {
                t.unit_menu_open = false;
            }
        },
    ))
}

fn ttl_chip(theme: &Theme, key: String, label: &str, on: bool) -> El {
    focusable(row(), theme)
        .key(key)
        .h(28.0)
        .px(space::M)
        .center()
        .radius(radius::PILL)
        .role("radio")
        .label(if on {
            format!("{label}: selected")
        } else {
            label.to_owned()
        })
        .fill(if on {
            theme.accent.alpha(0.16)
        } else {
            theme.fg.alpha(0.04)
        })
        .border(
            1.0,
            if on {
                theme.accent.alpha(0.6)
            } else {
                theme.hairline
            },
        )
        .hover_fill(theme.fg.alpha(0.08))
        .child(
            text(label.to_owned())
                .font(theme.text(size::SMALL, if on { 600.0 } else { 500.0 }))
                .color(if on { theme.accent } else { theme.muted }),
        )
}
