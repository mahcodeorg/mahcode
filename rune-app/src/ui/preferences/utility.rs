//! The Utility model page: General/Private section cards, own model override using `kit::picker`,
//! auto-compact threshold slider (100k–900k in 50k steps), and Keep recent turns (1–20).

use super::OpenSession;

use rune::{El, Tx, col, row, text};

use crate::model::picker::Catalog;
use crate::model::settings::draft::is_native_model;
use crate::model::settings::draft::{
    AUTO_COMPACT_MAX, AUTO_COMPACT_MIN, AUTO_COMPACT_STEP, BotDraft, is_free_model, records_text,
    snap_auto_compact_tokens,
};
use crate::ui::State;
use crate::ui::kit::{
    self, Look, TextField, Theme, Tone, focusable, icons, picker, radius, size, space,
};

pub const PICKER_ANCHOR: &str = "prefs-utility-model-btn";

const FREE_PRIVATE_WARNING: &str = "This is a free model reached through a gateway and may record text. Check its terms, or choose another for Private.";

const SLIDER_STOPS: usize =
    ((AUTO_COMPACT_MAX - AUTO_COMPACT_MIN) / AUTO_COMPACT_STEP + 1) as usize;

pub fn picker_data(s: &State) -> picker::Data<'_> {
    let value = s
        .preferences
        .session
        .as_ref()
        .map(|ses| &ses.draft)
        .and_then(|d| d.compactor_model.as_deref());
    picker::Data {
        catalog: Catalog {
            models: s
                .preferences
                .session
                .as_ref()
                .map_or(&[][..], |ses| &ses.utility_choices),
            favorites: s.favorites.as_deref(),
            engines: &s.engines,
        },
        value,
        stats: None,
    }
}

/// What the web offers as a utility model: native ones only, and for Private none that records
/// text. The bot's own stays listed, so it is shown by name.
fn offer(s: &mut State) {
    let Some(ses) = s.preferences.session.as_mut() else {
        return;
    };
    let private = ses.draft.utility == "private";
    let own = ses.draft.compactor_model.clone();
    ses.utility_choices = s
        .choices
        .iter()
        .filter(|model| {
            let base = model.id.split('#').next().unwrap_or_default();
            own.as_deref()
                .and_then(|own| own.split('#').next())
                .is_some_and(|own| own == base)
                || (is_native_model(&model.id) && !(private && records_text(&model.id)))
        })
        .cloned()
        .collect();
}

pub fn picker_host() -> picker::Host<State> {
    picker::Host {
        state: |s| &mut s.preferences.session.as_mut().unwrap().utility_picker,
        data: picker_data,
        change: |s, id, _| {
            if let Some(d) = s.preferences.session.as_mut().map(|ses| &mut ses.draft) {
                d.compactor_model = Some(id);
            }
        },
        favorite: State::toggle_favorite,
    }
}

fn format_tokens(tokens: u64) -> String {
    if tokens >= 1_000_000 {
        format!("{:.1}M", tokens as f64 / 1_000_000.0)
    } else {
        format!("{}k", tokens / 1_000)
    }
}

fn section_card(
    s: &State,
    draft: &BotDraft,
    theme: &Theme,
    id: &'static str,
    title: &str,
    about: &str,
    tone: Tone,
) -> El {
    let selected = draft.utility == id;
    let shades = theme.shades(tone);
    let tile = row()
        .size(30.0, 30.0)
        .shrink_by(0.0)
        .radius(radius::S)
        .center()
        .fill(shades.pill)
        .border(1.0, shades.pill_border)
        .child(icons::view(
            if id == "private" {
                &icons::LOCK
            } else {
                &icons::SPARK
            },
            14.0,
            shades.ink,
        ));
    let radio_dot = row()
        .size(16.0, 16.0)
        .shrink_by(0.0)
        .radius(8.0)
        .center()
        .border(
            if selected { 5.0 } else { 1.5 },
            if selected { theme.accent } else { theme.border },
        );
    let head = focusable(row(), theme)
        .key(format!("prefs-utility-sec-{id}"))
        .w_full()
        .padding(space::M)
        .gap(space::S + 2.0)
        .items_start()
        .radius(radius::L)
        .role("radio")
        .label(title.to_owned())
        .hover_fill(theme.fg.alpha(0.03))
        .on_press(move |s: &mut State| {
            if let Some(d) = s.preferences.session.as_mut().map(|ses| &mut ses.draft) {
                d.pick_utility_section(id);
            }
        })
        .child(tile)
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(space::HAIR)
                .child(
                    text(title.to_owned())
                        .font(theme.text(size::UI, 600.0))
                        .color(theme.fg),
                )
                .child(
                    text(about.to_owned())
                        .font(theme.text(size::SMALL, 400.0))
                        .color(theme.muted)
                        .wrap()
                        .w_full(),
                ),
        )
        .child(radio_dot);

    let mut card = col()
        .w_full()
        .radius(radius::XL)
        .fill(if selected {
            theme.accent.alpha(0.06)
        } else {
            theme.fg.alpha(0.025)
        })
        .border(
            1.0,
            if selected {
                theme.accent.alpha(0.65)
            } else {
                theme.hairline
            },
        )
        .child(head);

    if selected {
        let saved_utility = s.overview.store.utility().data;
        let saved_model = saved_utility.and_then(|u| {
            if id == "private" {
                u.private.as_deref()
            } else {
                u.general.as_deref()
            }
        });
        let unset = saved_utility.is_some_and(|u| {
            if id == "private" {
                u.private.is_none()
            } else {
                u.general.is_none() && u.general_off
            }
        });
        let own = draft.compactor_model.as_deref();
        let used = own.or(saved_model);

        let models = s.overview.store.models().data.unwrap_or_default();
        let label = match own {
            Some(m) => crate::model::overview::text::model_name(m, models),
            None => match saved_model {
                Some(m) => format!(
                    "Default: {}",
                    crate::model::overview::text::model_name(m, models)
                ),
                None if id == "general" && !unset => "Default: your default model".to_owned(),
                None => "Default: not set".to_owned(),
            },
        };
        let mut picker_row = row().w_full().gap(space::S).center_y().child(
            focusable(row(), theme)
                .key(PICKER_ANCHOR.to_owned())
                .grow(1.0)
                .min_w(0.0)
                .h(36.0)
                .px(space::M)
                .gap(space::S)
                .center_y()
                .radius(radius::L)
                .fill(theme.canvas)
                .border(1.0, theme.border)
                .hover_fill(theme.fg.alpha(0.04))
                .role("button")
                .label(format!("Utility model: {label}"))
                .on_press(|s: &mut State, tx: &mut Tx| {
                    offer(s);
                    picker::open(s, picker_host(), PICKER_ANCHOR, tx);
                })
                .child(
                    text(label)
                        .font(theme.text(size::UI, 500.0))
                        .color(theme.fg)
                        .grow(1.0)
                        .min_w(0.0)
                        .truncate(),
                )
                .child(icons::view(&icons::CHEVRON_DOWN, 13.0, theme.muted)),
        );
        if own.is_some() {
            picker_row = picker_row.child(
                kit::small_button(
                    theme,
                    "prefs-utility-clear",
                    None,
                    "Use default",
                    Look::Quiet,
                    |s: &mut State| {
                        if let Some(d) = s.preferences.session.as_mut().map(|ses| &mut ses.draft) {
                            d.compactor_model = None;
                        }
                    },
                )
                .h(34.0),
            );
        }

        let mut detail = col()
            .w_full()
            .px(space::M)
            .pb(space::M)
            .gap(space::S)
            .child(picker_row);
        if own.is_some() {
            detail = detail.child(
                text(format!(
                    "For notes and shortening only. Handoffs and combining use the {} model from Settings{}.",
                    if id == "private" { "Private" } else { "General" },
                    if unset { "; none is set, so they wait" } else { "" }
                ))
                .font(theme.text(size::SMALL, 400.0))
                .color(theme.muted)
                .wrap()
                .w_full(),
            );
        }
        if let Some(m) = own
            && id == "private"
            && records_text(m)
        {
            detail = detail.child(kit::notice(
                theme,
                "prefs-utility-records-warn",
                Tone::Warn,
                "This model records what it is sent. Choose another for a Private bot.",
            ));
        } else if id == "private"
            && let Some(m) = used
            && is_free_model(m)
            && !records_text(m)
        {
            detail = detail.child(kit::notice(
                theme,
                "prefs-utility-free-warn",
                Tone::Warn,
                FREE_PRIVATE_WARNING,
            ));
        }
        if unset && own.is_none() {
            detail = detail.child(kit::notice(
                theme,
                "prefs-utility-unset-warn",
                Tone::Warn,
                format!(
                    "No {} utility model is set, so this bot's notes and shortening wait. Choose one in Settings.",
                    if id == "private" { "Private" } else { "General" }
                ),
            ));
        }
        card = card.child(detail);
    }

    card
}

/// `width` is the window's: on a phone the slider takes what the card leaves.
pub fn view(s: &State, ses: &OpenSession, draft: &BotDraft, theme: &Theme, width: f32) -> El {
    let slider = if width < kit::SETTINGS_PHONE_BREAK {
        (width - 2.0 * (22.0 + space::L)).min(360.0)
    } else {
        360.0
    };
    let p = ses;
    let snapped = snap_auto_compact_tokens(Some(draft.auto_compact_tokens));
    let stop_idx = ((snapped - AUTO_COMPACT_MIN) / AUTO_COMPACT_STEP) as usize;
    // A saved value between the steps is shown as it is, with where the slider stands.
    let threshold = if draft.auto_compact_tokens == snapped {
        format!("{} tokens", format_tokens(snapped))
    } else {
        format!(
            "{} tokens (slider: {})",
            format_tokens(draft.auto_compact_tokens),
            format_tokens(snapped)
        )
    };

    let cards = col()
        .w_full()
        .padding(space::L)
        .gap(space::M)
        .child(section_card(
            s,
            draft,
            theme,
            "general",
            "General",
            "Everyday work. Fine if the provider keeps the text.",
            Tone::Unread,
        ))
        .child(section_card(
            s,
            draft,
            theme,
            "private",
            "Private",
            "Text you don't want recorded or trained on. Never uses General.",
            Tone::Accent,
        ))
        .child(
            text("It shortens the chat and writes notes and handoffs. The chat itself still goes to the chat's model.")
                .font(theme.text(size::SMALL, 400.0))
                .color(theme.muted)
                .wrap()
                .w_full(),
        );

    let slider_row = col()
        .w_full()
        .padding(space::L)
        .gap(space::S)
        .child(
            row()
                .w_full()
                .center_y()
                .child(
                    text("Shorten a chat when it reaches")
                        .font(theme.text(size::UI, 500.0))
                        .color(theme.fg)
                        .grow(1.0)
                        .min_w(0.0),
                )
                .child(
                    text(threshold)
                        .font(theme.text(size::UI, 600.0))
                        .color(theme.fg),
                ),
        )
        .child(kit::step_slider(
            theme,
            "prefs-auto-compact-slider",
            slider,
            SLIDER_STOPS,
            Some(stop_idx),
            "Auto-compact threshold",
            |s: &mut State, stop, _| {
                if let Some(d) = s.preferences.session.as_mut().map(|ses| &mut ses.draft) {
                    d.auto_compact_tokens = AUTO_COMPACT_MIN + (stop as u64) * AUTO_COMPACT_STEP;
                    d.auto_compact_edited = true;
                }
            },
        ))
        .child(
            row()
                .w_full()
                .max_w(slider)
                .child(
                    text(format_tokens(AUTO_COMPACT_MIN))
                        .font(theme.text(size::TINY, 400.0))
                        .color(theme.faint)
                        .grow(1.0),
                )
                .child(
                    text(format_tokens(AUTO_COMPACT_MAX))
                        .font(theme.text(size::TINY, 400.0))
                        .color(theme.faint),
                ),
        );

    let turns_row = kit::setting_row(
        theme,
        "Keep recent turns",
        Some("The latest turns stay word for word (1–20)."),
        Some(col().w(96.0).child(kit::text_field(
            theme,
            TextField {
                key: "prefs-keep-turns",
                label: None,
                value: &p.fields.keep_turns,
                placeholder: "3",
                hint: None,
                error: None,
                max_len: Some(2),
                mono: false,
                disabled: p.saving,
                edit: |s: &mut State| {
                    &mut s.preferences.session.as_mut().unwrap().fields.keep_turns
                },
                changed: |s: &mut State, _| s.preferences.sync_draft_from_fields(),
            },
        ))),
    );

    col()
        .w_full()
        .gap(space::XL)
        .child(kit::section_header(
            theme,
            "Utility model",
            Some("The model that works in the background for this bot, and when long chats are shortened."),
        ))
        .child(kit::settings_group(theme, "General or Private", None, vec![cards]))
        .child(kit::settings_group(
            theme,
            "Shortening long chats",
            None,
            vec![slider_row, turns_row],
        ))
}
