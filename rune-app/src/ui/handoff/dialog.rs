//! The dialog that picks the hand off's model (`HandoffSheet` in `CommandDialogs.tsx`).

use rune::{Cursor, El, Tx, col, row, text};

use crate::model::app_prefs::SettingsSection;
use crate::model::handoff::PresetSection;
use crate::model::model_label;
use crate::model::picker::Catalog;
use crate::ui::State;
use crate::ui::kit::{self, Look, Theme, Tone, icons, picker, radius, size, space};

const ANCHOR: &str = "handoff-model";
const INTRO: &str = "Choose a model to summarize this session and create a new session in the \
                     same project. External CLIs (Claude Code / Antigravity / Codex) will not be \
                     triggered.";

fn picker_data(s: &State) -> picker::Data<'_> {
    let dialog = s.handoff.dialog.as_ref();
    picker::Data {
        catalog: Catalog {
            models: dialog.map_or(&[][..], |d| &d.models),
            favorites: s.favorites.as_deref(),
            engines: &[],
        },
        value: dialog.and_then(|d| d.selected.as_deref()),
    }
}

fn picker_host() -> picker::Host<State> {
    picker::Host {
        state: |s| &mut s.handoff.picker,
        data: picker_data,
        change: |s, id, _| s.pick_handoff_model(id),
        favorite: State::toggle_favorite,
    }
}

/// The model list over the dialog.
pub(in crate::ui) fn list(
    s: &State,
    theme: &Theme,
    window: (f32, f32),
    narrow: bool,
) -> Option<El> {
    (s.handoff.dialog.is_some() && s.handoff.picker.open).then(|| {
        picker::view(
            theme,
            &s.handoff.picker,
            picker_data(s),
            picker_host(),
            picker::Frame {
                anchor: ANCHOR,
                width: (window.0 - 2.0 * space::L).min(420.0),
                window_height: window.1,
                sheet: narrow,
            },
        )
    })
}

fn note(theme: &Theme, key: &str, words: &str, color: rune::Color) -> El {
    text(words.to_owned())
        .key(key.to_owned())
        .font(theme.text(size::SMALL, 400.0))
        .color(color)
        .wrap()
        .w_full()
}

pub(in crate::ui) fn view(s: &State, theme: &Theme, narrow: bool) -> Option<El> {
    let dialog = s.handoff.dialog.as_ref()?;
    let selected = dialog.selected.as_deref();
    let words = selected.map_or_else(
        || "Select model".to_owned(),
        |id| {
            let (name, effort) = model_label::label(Some(id), &s.models);
            match effort {
                Some(effort) => format!("{name} · {effort}"),
                None => name,
            }
        },
    );
    let mut button = kit::focusable(row(), theme)
        .key(ANCHOR)
        .w_full()
        .min_h(if narrow { 44.0 } else { 32.0 })
        .px(space::M)
        .gap(space::S)
        .center_y()
        .radius(radius::M)
        .fill(theme.canvas)
        .border(1.0, theme.border)
        .role("button")
        .label(format!("Model: {words}"))
        .child(
            text(words)
                .font(theme.text(size::UI, 500.0))
                .color(if selected.is_some() {
                    theme.fg
                } else {
                    theme.muted
                })
                .truncate()
                .grow(1.0)
                .w(0.0),
        )
        .child(icons::view(&icons::CHEVRON_DOWN, 13.0, theme.faint));
    button = if dialog.models.is_empty() {
        button.disabled(true).opacity(0.6)
    } else {
        button
            .cursor(Cursor::Pointer)
            .hover_fill(theme.hover)
            .on_press(|s: &mut State, tx: &mut Tx| {
                picker::open(s, picker_host(), ANCHOR, tx);
            })
    };

    let mut field = col()
        .w_full()
        .gap(space::XS + 2.0)
        .child(note(
            theme,
            "handoff-model-label",
            "Handoff model",
            theme.muted,
        ))
        .child(button);
    match dialog.section {
        Some(PresetSection::Unknown) => {
            field = field.child(note(
                theme,
                "handoff-unknown",
                "Could not check which utility model this chat uses. Pick the model for this \
                 handoff.",
                theme.shades(Tone::Warn).ink,
            ));
        }
        Some(PresetSection::Private) => {
            let mut words =
                "This chat\u{2019}s background work uses the Private utility model.".to_owned();
            if selected.is_some() && selected != dialog.private_model.as_deref() {
                words.push_str(" This handoff will use the model you picked instead.");
            }
            if selected.is_none() {
                words.push_str(" None is chosen.");
            }
            field = field.child(note(theme, "handoff-private", &words, theme.muted));
            if selected.is_none() {
                field = field.child(row().child(kit::link_button(
                    theme,
                    "handoff-settings",
                    "Open Settings",
                    |s: &mut State| {
                        s.close_handoff_dialog();
                        s.open_app_settings(Some(SettingsSection::Utility));
                    },
                )));
            }
        }
        _ => {}
    }

    let mut body = col()
        .w_full()
        .gap(space::M)
        .child(
            col()
                .w_full()
                .px(space::L)
                .gap(space::M)
                .child(note(theme, "handoff-intro", INTRO, theme.muted))
                .child(field),
        )
        .child(kit::checkbox_row(
            theme,
            "handoff-override",
            "Override current session instead of creating a new one",
            None,
            dialog.override_current,
            false,
            State::toggle_handoff_override,
        ));
    if dialog.models.is_empty() {
        body = body.child(row().w_full().px(space::L).child(note(
            theme,
            "handoff-none",
            "No native LLM models available for handoff summarization.",
            theme.danger,
        )));
    }
    let ready = selected.is_some() && dialog.section.is_some();
    let confirm = kit::small_button(
        theme,
        "handoff-confirm",
        None,
        "Confirm",
        Look::Accent,
        State::confirm_handoff,
    );
    let footer = row()
        .w_full()
        .px(space::L)
        .pb(space::L)
        .pt(space::S)
        .gap(space::S)
        .child(rune::el().grow(1.0).min_w(0.0))
        .child(kit::small_button(
            theme,
            "handoff-cancel",
            None,
            "Cancel",
            Look::Quiet,
            State::close_handoff_dialog,
        ))
        .child(if ready {
            confirm
        } else {
            confirm.disabled(true).opacity(0.5)
        });
    Some(kit::sheet_dialog_tx(
        theme,
        kit::Dialog {
            key: "handoff",
            title: "Handoff session",
            subtitle: None,
            width: 440.0,
            body: col().w_full().min_h(0.0).pt(space::S).child(body),
            footer: Some(footer),
        },
        narrow,
        |s: &mut State, _: &mut Tx| s.close_handoff_dialog(),
    ))
}
