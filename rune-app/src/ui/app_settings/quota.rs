//! Quota settings page, matching `QuotaTab.tsx` and `UsageSettings.tsx`.

use std::sync::OnceLock;

use rune::{Color, El, Icon, Pixels, SurfaceFit, Tx, col, el, row, text};

use crate::model::picker::Catalog;
use crate::model::settings::quota::{
    is_selectable_warmup_model, is_warmup_dirty, normalize_model_value, resolve_settings_providers,
};
use crate::model::sidebar::types::UsageMode;
use crate::ui::State;
use crate::ui::kit::{
    self, Look, Segment, Theme, Tone, focusable, icons, picker, radius, size, space,
};

const WARMUP_ANCHOR_KEY: &str = "app-settings-quota-warmup-model-btn";

pub fn picker_data(s: &State) -> picker::Data<'_> {
    picker::Data {
        catalog: Catalog {
            models: &s.app_settings.warmup_choices,
            favorites: s.favorites.as_deref(),
            engines: &s.engines,
        },
        value: s.app_settings.warmup_draft.model.as_deref(),
    }
}

pub fn picker_host() -> picker::Host<State> {
    picker::Host {
        state: |s| &mut s.app_settings.warmup_picker,
        data: picker_data,
        change: |s, id, _| s.set_warmup_model(Some(id)),
        favorite: State::toggle_favorite,
    }
}

fn open_warmup_picker(s: &mut State, tx: &mut Tx) {
    s.app_settings.warmup_choices = s
        .choices
        .iter()
        .filter(|m| is_selectable_warmup_model(&m.id))
        .cloned()
        .collect();
    if s.app_settings.warmup_choices.is_empty() {
        s.app_settings.warmup_choices = s
            .app_settings
            .models_catalog
            .iter()
            .filter(|m| is_selectable_warmup_model(&m.id))
            .map(|m| crate::model::types::Model {
                id: m.id.clone(),
                name: m.name.clone(),
                provider: m.provider.clone(),
                context_window: m.context_window_tokens,
                reasoning: m.reasoning,
                ..Default::default()
            })
            .collect();
    }
    picker::open(s, picker_host(), WARMUP_ANCHOR_KEY, tx);
}

fn antigravity_pixels() -> Option<&'static Pixels> {
    static PIXELS: OnceLock<Option<Pixels>> = OnceLock::new();
    PIXELS
        .get_or_init(|| {
            let bytes = include_bytes!("../../../assets/google-antigravity-icon.png");
            let (w, h, rgba) = rune::image::raster_rgba_contain(
                bytes,
                64,
                64,
                rune::image::ImageLimits::default(),
            )
            .ok()?;
            Some(Pixels::from_rgba(w, h, rgba))
        })
        .as_ref()
}

pub(in crate::ui) fn provider_mark(theme: &Theme, id: &str, label: &str) -> El {
    let boxed = row()
        .key(format!("app-settings-usage-mark-{id}"))
        .size(16.0, 16.0)
        .shrink_by(0.0)
        .center();
    match id {
        "claude" | "claude-code" => boxed.child(icons::view(
            &icons::PROVIDER_CLAUDE,
            15.0,
            Color::srgb_u8(217, 119, 87),
        )),
        "codex" => boxed.child(icons::view(&icons::PROVIDER_CODEX, 15.0, theme.fg)),
        "antigravity" => {
            if let Some(pixels) = antigravity_pixels() {
                boxed.child(el().size(16.0, 16.0).pixels_fit(pixels, SurfaceFit::Fit))
            } else {
                boxed
            }
        }
        _ => {
            let initial = label.chars().next().unwrap_or('?').to_ascii_uppercase();
            boxed
                .radius(5.0)
                .border(1.0, theme.border)
                .fill(theme.fg.alpha(0.04))
                .child(
                    text(initial.to_string())
                        .font(theme.text(9.0, 600.0))
                        .color(theme.muted),
                )
        }
    }
}

fn disabled_icon_button(theme: &Theme, key: &str, icon: &'static Icon, label: &str) -> El {
    row()
        .key(key.to_owned())
        .size(28.0, 28.0)
        .shrink_by(0.0)
        .radius(radius::S)
        .center()
        .role("button")
        .label(label.to_owned())
        .disabled(true)
        .child(icons::view(icon, 14.0, theme.muted.alpha(0.35)))
}

fn usage_section(s: &State, theme: &Theme, phone: bool) -> El {
    let prefs = &s.sidebar.store.ui_state.prefs.usage;
    let providers = resolve_settings_providers(
        &prefs.order,
        s.app_settings
            .usage_overview
            .as_ref()
            .map(|o| o.providers.as_slice())
            .unwrap_or(&[]),
    );

    let mode_options = [
        Segment::new(UsageMode::Used, "Used"),
        Segment::new(UsageMode::Left, "Left"),
    ];
    let mode_control = kit::segmented(
        theme,
        "app-settings-usage-mode",
        "Default mode",
        &mode_options,
        prefs.mode,
        State::set_usage_mode,
    );

    let mode_row = if phone {
        col()
            .w_full()
            .px(space::L)
            .py(space::M + 2.0)
            .gap(space::S)
            .child(
                col()
                    .w_full()
                    .gap(space::HAIR)
                    .child(
                        text("Default mode")
                            .font(theme.text(size::CARD, 500.0))
                            .color(theme.fg)
                            .wrap()
                            .w_full(),
                    )
                    .child(
                        text("Choose whether quota bars and percentages show usage consumed or remaining.")
                            .font(theme.text(size::SMALL, 400.0))
                            .color(theme.muted)
                            .wrap()
                            .w_full(),
                    ),
            )
            .child(col().w_full().child(mode_control))
    } else {
        kit::setting_row(
            theme,
            "Default mode",
            Some("Choose whether quota bars and percentages show usage consumed or remaining."),
            Some(col().w(160.0).child(mode_control)),
        )
    };

    let mut rows = vec![mode_row];
    let total = providers.len();
    for (idx, provider) in providers.into_iter().enumerate() {
        let visible = !prefs.hidden.iter().any(|id| id == &provider.id);
        let is_first = idx == 0;
        let is_last = idx + 1 == total;
        let id_up = provider.id.clone();
        let id_down = provider.id.clone();
        let id_toggle = provider.id.clone();

        let mut name_row = row()
            .grow(1.0)
            .min_w(0.0)
            .gap(space::S)
            .center_y()
            .child(provider_mark(theme, &provider.id, &provider.label))
            .child(
                text(provider.label.clone())
                    .font(theme.text(size::CARD, 500.0))
                    .color(theme.fg)
                    .truncate(),
            );
        if provider.status == "not_configured" {
            name_row = name_row.child(kit::status(theme, Tone::Neutral, "Not configured"));
        }

        let up_key = format!("app-settings-usage-up-{}", provider.id);
        let up_label = format!("Move {} up", provider.label);
        let up_btn = if is_first {
            disabled_icon_button(theme, &up_key, &icons::ARROW_UP, &up_label)
        } else {
            kit::icon_button(
                theme,
                &up_key,
                &icons::ARROW_UP,
                &up_label,
                move |st: &mut State| st.move_usage_provider(&id_up, -1),
            )
        };

        let down_key = format!("app-settings-usage-down-{}", provider.id);
        let down_label = format!("Move {} down", provider.label);
        let down_btn = if is_last {
            disabled_icon_button(theme, &down_key, &icons::ARROW_DOWN, &down_label)
        } else {
            kit::icon_button(
                theme,
                &down_key,
                &icons::ARROW_DOWN,
                &down_label,
                move |st: &mut State| st.move_usage_provider(&id_down, 1),
            )
        };

        let toggle = kit::switch(
            theme,
            &format!("app-settings-usage-show-{}", provider.id),
            &format!("Show {}", provider.label),
            visible,
            false,
            move |st: &mut State| st.toggle_usage_provider(&id_toggle),
        );

        let controls = row()
            .shrink_by(0.0)
            .gap(space::XS)
            .center_y()
            .child(up_btn)
            .child(down_btn)
            .child(toggle);

        rows.push(
            row()
                .key(format!("app-settings-usage-provider-{}", provider.id))
                .w_full()
                .px(space::L)
                .py(space::M)
                .gap(space::M)
                .center_y()
                .child(name_row)
                .child(controls),
        );
    }

    let saving_aside = s.app_settings.ui_state_saving.then(|| {
        text("Saving…")
            .font(theme.text(size::TINY, 500.0))
            .color(theme.muted)
    });

    kit::settings_group(theme, "Usage panel", saving_aside, rows).key("app-settings-quota-usage")
}

fn warmup_section(s: &State, theme: &Theme, phone: bool) -> El {
    let dirty = is_warmup_dirty(&s.app_settings.warmup_saved, &s.app_settings.warmup_draft);
    let busy = s.app_settings.warmup_loading || s.app_settings.warmup_saving;
    let save_label = if s.app_settings.warmup_saving {
        "Saving…"
    } else if dirty {
        "Save changes"
    } else {
        "Saved"
    };
    let save_btn = if !dirty || busy {
        super::disabled_small_button(theme, "app-settings-quota-warmup-save", None, save_label)
    } else {
        kit::small_button(
            theme,
            "app-settings-quota-warmup-save",
            None,
            save_label,
            Look::Accent,
            State::save_quota_warmup,
        )
    };

    let head = row()
        .w_full()
        .px(space::XS)
        .center_y()
        .child(
            text("WEEKLY QUOTA WARM-UP")
                .font(theme.text(size::TINY, 650.0))
                .color(theme.muted)
                .grow(1.0)
                .min_w(0.0),
        )
        .child(save_btn);

    let switch_el = kit::switch(
        theme,
        "app-settings-quota-warmup-enabled",
        "Warm up after weekly reset",
        s.app_settings.warmup_draft.enabled,
        busy,
        State::toggle_warmup_enabled,
    );
    let enabled_row = kit::setting_row(
        theme,
        "Warm up after weekly reset",
        Some(
            "One minute after a weekly quota resets, send a tiny prompt through the Antigravity CLI so the new cycle starts counting right away. Off by default.",
        ),
        Some(switch_el),
    );

    let selected = normalize_model_value(s.app_settings.warmup_draft.model.as_deref());
    let model_text = selected
        .as_deref()
        .map(|id| crate::model::model_label::label(Some(id), &s.models).0)
        .unwrap_or_else(|| "CLI default".to_owned());

    let mut picker_btn = focusable(row(), theme)
        .key(WARMUP_ANCHOR_KEY)
        .h(34.0)
        .w(if phone { 180.0 } else { 200.0 })
        .px(space::M)
        .gap(space::S)
        .center_y()
        .radius(radius::M)
        .fill(theme.canvas)
        .border(
            1.0,
            if s.app_settings.warmup_picker.open {
                theme.accent.alpha(0.6)
            } else {
                theme.border
            },
        )
        .hover_fill(theme.fg.alpha(0.04))
        .role("button")
        .label("Warm-up model")
        .on_press(open_warmup_picker)
        .child(
            text(model_text)
                .font(theme.text(size::UI, 450.0))
                .color(if selected.is_some() {
                    theme.fg
                } else {
                    theme.muted
                })
                .grow(1.0)
                .min_w(0.0)
                .truncate(),
        )
        .child(icons::view(&icons::CHEVRONS_UP_DOWN, 14.0, theme.muted));
    if busy {
        picker_btn = picker_btn.disabled(true);
    }

    let mut model_controls = row().gap(space::XS + 2.0).center_y().child(picker_btn);
    if selected.is_some() {
        let mut clear_btn = kit::small_button(
            theme,
            "app-settings-quota-warmup-clear",
            None,
            "Clear",
            Look::Quiet,
            |st: &mut State| st.set_warmup_model(None),
        );
        if busy {
            clear_btn = clear_btn.disabled(true);
        }
        model_controls = model_controls.child(clear_btn);
    }

    let model_row = if phone {
        col()
            .w_full()
            .px(space::L)
            .py(space::M + 2.0)
            .gap(space::S)
            .child(
                col()
                    .w_full()
                    .gap(space::HAIR)
                    .child(
                        text("Warm-up model")
                            .font(theme.text(size::CARD, 500.0))
                            .color(theme.fg)
                            .wrap()
                            .w_full(),
                    )
                    .child(
                        text("Preferred Antigravity model for the warm-up prompt. Leave empty to use the CLI default; other resetting quota groups automatically use a matching Antigravity model.")
                            .font(theme.text(size::SMALL, 400.0))
                            .color(theme.muted)
                            .wrap()
                            .w_full(),
                    ),
            )
            .child(model_controls)
    } else {
        kit::setting_row(
            theme,
            "Warm-up model",
            Some(
                "Preferred Antigravity model for the warm-up prompt. Leave empty to use the CLI default; other resetting quota groups automatically use a matching Antigravity model.",
            ),
            Some(model_controls),
        )
    };

    let card = col()
        .w_full()
        .radius(radius::XL)
        .fill(theme.fg.alpha(0.028))
        .border(1.0, theme.hairline)
        .child(enabled_row)
        .child(el().w_full().h(1.0).fill(theme.hairline))
        .child(model_row);

    let mut sec = col()
        .key("app-settings-quota-warmup")
        .w_full()
        .gap(space::S)
        .child(head);

    if let Some(err) = s.app_settings.warmup_error.as_deref() {
        sec = sec.child(
            row()
                .key("app-settings-quota-warmup-error-row")
                .w_full()
                .gap(space::M)
                .center_y()
                .child(col().grow(1.0).min_w(0.0).child(kit::notice(
                    theme,
                    "app-settings-quota-warmup-error",
                    Tone::Danger,
                    err.to_owned(),
                )))
                .child(kit::button(
                    theme,
                    "app-settings-quota-warmup-retry",
                    "Try again",
                    State::retry_quota_settings,
                )),
        );
    }

    sec.child(card)
}

pub fn view(s: &State, theme: &Theme, phone: bool) -> El {
    let mut page = col().w_full().gap(space::XL).child(kit::section_header_opt(
        theme,
        "Quota",
        Some("Configure the usage panel and automatic weekly quota warm-up."),
        !phone,
    ));

    let loading = (s.app_settings.usage_loading && s.app_settings.usage_overview.is_none())
        || (s.app_settings.warmup_loading && !s.app_settings.warmup_loaded);
    if loading {
        return page.child(kit::notice(
            theme,
            "app-settings-quota-loading",
            Tone::Neutral,
            "Loading quota settings…",
        ));
    }

    if let Some(err) = s
        .app_settings
        .ui_state_error
        .as_deref()
        .or(s.app_settings.usage_error.as_deref())
    {
        page = page.child(
            row()
                .key("app-settings-quota-error-row")
                .w_full()
                .gap(space::M)
                .center_y()
                .child(col().grow(1.0).min_w(0.0).child(kit::notice(
                    theme,
                    "app-settings-quota-error",
                    Tone::Danger,
                    err.to_owned(),
                )))
                .child(kit::button(
                    theme,
                    "app-settings-quota-retry",
                    "Try again",
                    State::retry_quota_settings,
                )),
        );
    }

    page.child(usage_section(s, theme, phone))
        .child(warmup_section(s, theme, phone))
}

pub fn overlays(s: &State, theme: &Theme, width: f32, height: f32, phone: bool) -> Option<El> {
    if !s.app_settings.warmup_picker.open {
        return None;
    }
    Some(kit::picker::view(
        theme,
        &s.app_settings.warmup_picker,
        picker_data(s),
        picker_host(),
        kit::picker::Frame {
            anchor: WARMUP_ANCHOR_KEY,
            width: kit::picker::frame_width(width, phone),
            window_height: height,
            sheet: phone,
        },
    ))
}
