//! Utility models settings page, matching `UtilityModelsSection.tsx` and `UtilityPanel.tsx`.

use rune::{El, Tx, col, el, row, text};

use super::{UtilityArea, UtilitySection};
use crate::model::api::UtilityModelsPatch;
use crate::model::model_label;
use crate::model::overview::types::UtilityModels;
use crate::model::picker::Catalog;
use crate::model::settings::draft::{is_free_model, is_native_model, records_text};
use crate::model::types::Model;
use crate::ui::State;
use crate::ui::kit::{
    self, Look, Segment, Select, SelectOption, Theme, Tone, focusable, icons, picker, radius, size,
    space,
};

pub(crate) const UTILITY_INTRO: &str = "A utility model is a second model that works in the background; your chat itself still goes to the chat\u{2019}s own model.";
const WHY_CLOSE: &str = "A weak model can lose or garble details, and your bot then works from those. A good one keeps what matters.";
const FREE_PRIVATE_WARNING: &str = "This is a free model reached through a gateway and may record text. Check its terms, or choose another for Private.";

const WHY_POINTS: &[(&str, &str, &rune::Icon)] = &[
    (
        "Long chats keep going.",
        "It shortens them.",
        &icons::MESSAGE,
    ),
    (
        "Your bot remembers.",
        "It writes the bot\u{2019}s notes.",
        &icons::REASONING,
    ),
    (
        "You pick up where you left off.",
        "It writes the handoff to a fresh chat or another model.",
        &icons::BRANCH,
    ),
];

fn anchor_key(section: UtilitySection) -> &'static str {
    match section {
        UtilitySection::General => "app-settings-utility-general-btn",
        UtilitySection::Private => "app-settings-utility-private-btn",
    }
}

fn area_for(section: UtilitySection) -> UtilityArea {
    match section {
        UtilitySection::General => UtilityArea::General,
        UtilitySection::Private => UtilityArea::Private,
    }
}

fn patch_model(section: UtilitySection, model: Option<String>) -> UtilityModelsPatch {
    match section {
        UtilitySection::General => UtilityModelsPatch {
            general: Some(model),
            ..Default::default()
        },
        UtilitySection::Private => UtilityModelsPatch {
            private: Some(model),
            ..Default::default()
        },
    }
}

pub fn picker_data(s: &State) -> picker::Data<'_> {
    let value = s.app_settings.utility_picker_section.and_then(|sec| {
        let saved = s.app_settings.utility_models.as_ref()?;
        match sec {
            UtilitySection::General => saved.general.as_deref(),
            UtilitySection::Private => saved.private.as_deref(),
        }
    });
    picker::Data {
        catalog: Catalog {
            models: &s.app_settings.utility_choices,
            favorites: s.favorites.as_deref(),
            engines: &s.engines,
        },
        value,
    }
}

pub fn picker_host() -> picker::Host<State> {
    picker::Host {
        state: |s| &mut s.app_settings.utility_picker,
        data: picker_data,
        change: |s, id, _| {
            if let Some(sec) = s.app_settings.utility_picker_section {
                s.save_utility_models(area_for(sec), patch_model(sec, Some(id)));
            }
        },
        favorite: State::toggle_favorite,
    }
}

fn open_picker(s: &mut State, section: UtilitySection, tx: &mut Tx) {
    let current = s
        .app_settings
        .utility_models
        .as_ref()
        .and_then(|u| match section {
            UtilitySection::General => u.general.clone(),
            UtilitySection::Private => u.private.clone(),
        });
    s.app_settings.utility_picker_section = Some(section);
    s.app_settings.utility_choices = s
        .choices
        .iter()
        .filter(|m| {
            let base = m.id.split('#').next().unwrap_or_default();
            current
                .as_deref()
                .and_then(|cur| cur.split('#').next())
                .is_some_and(|cur| cur == base)
                || (is_native_model(&m.id)
                    && !(section == UtilitySection::Private && records_text(&m.id)))
        })
        .cloned()
        .collect();
    picker::open(s, picker_host(), anchor_key(section), tx);
}

pub(crate) fn section_models(section: UtilitySection, models: &[Model]) -> Vec<&Model> {
    models
        .iter()
        .filter(|m| {
            is_native_model(&m.id) && !(section == UtilitySection::Private && records_text(&m.id))
        })
        .collect()
}

pub(crate) fn suggestions(
    section: UtilitySection,
    models: &[Model],
    free: &[String],
) -> Vec<String> {
    let usable = section_models(section, models);
    if section == UtilitySection::General {
        let mut out: Vec<String> = usable
            .iter()
            .filter(|m| !m.id.starts_with("kilo/"))
            .take(2)
            .map(|m| m.id.clone())
            .collect();
        for id in free
            .iter()
            .filter(|id| usable.iter().any(|m| &m.id == *id))
            .take(2)
        {
            if !out.contains(id) {
                out.push(id.clone());
            }
        }
        return out;
    }
    usable
        .into_iter()
        .filter(|m| !is_free_model(&m.id) && !privacy_note(&m.id).1)
        .take(3)
        .map(|m| m.id.clone())
        .collect()
}

fn privacy_note(model: &str) -> (String, bool) {
    if model.starts_with("kilo/nvidia/") && model.ends_with(":free") {
        return (
            "Text is sent to Kilo and on to NVIDIA. NVIDIA offers this model as a free trial: it records what is sent, may use it to improve its products, and asks you not to send personal or confidential information. Not for private or work code.".into(),
            true,
        );
    }
    if model.starts_with("kilo/kilo-auto/") && records_text(model) {
        return (
            "Text is sent to Kilo, which passes it to one of several companies\u{2019} free models, NVIDIA\u{2019}s among them, and the choice changes. Kilo says they may log it and use it to improve their services. Not for private or work code.".into(),
            true,
        );
    }
    if model.starts_with("kilo/") {
        return (
            "Text is sent to Kilo and to the company running the model. Free services may record it. Not for private or work code.".into(),
            true,
        );
    }
    let (provider, slug) = model.split_once('/').unwrap_or((model, ""));
    if provider == "opencode-go"
        && (slug.starts_with("deepseek-v4.1-flash") || slug.starts_with("deepseek-v4-pro"))
        && !slug.contains("fast")
    {
        return (
            "OpenCode Go lists zero retention for this model, under an agreement it renews monthly. Its pages do not say whether text is used for training.".into(),
            false,
        );
    }
    if provider == "deepseek" {
        return (
            "DeepSeek\u{2019}s privacy policy says it may use text to train and improve its models, stores data in China, and gives no fixed time for keeping it.".into(),
            true,
        );
    }
    (
        format!("Text is sent to your \u{201c}{provider}\u{201d} provider, under its terms."),
        false,
    )
}

fn empty_text(section: UtilitySection, general_off: bool) -> &'static str {
    match section {
        UtilitySection::Private => {
            "Private work waits: no shortening and no notes until you choose."
        }
        UtilitySection::General if general_off => {
            "Until you choose, long chats of General bots aren\u{2019}t shortened and they keep no notes."
        }
        UtilitySection::General => {
            "Your default model does this work, if you chose one. Otherwise long chats of General bots aren\u{2019}t shortened and they keep no notes."
        }
    }
}

pub(crate) fn why_it_matters(theme: &Theme, phone: bool) -> El {
    let mut points = if phone {
        col().w_full().gap(space::S)
    } else {
        row().w_full().gap(space::M)
    };
    for &(lead, rest, icon) in WHY_POINTS {
        let item = row()
            .gap(space::S)
            .items_start()
            .child(icons::view(icon, 15.0, theme.accent))
            .child(
                col()
                    .grow(1.0)
                    .min_w(0.0)
                    .gap(space::HAIR)
                    .child(
                        text(lead)
                            .font(theme.text(size::SMALL, 600.0))
                            .color(theme.fg)
                            .wrap()
                            .w_full(),
                    )
                    .child(
                        text(rest)
                            .font(theme.text(size::SMALL, 400.0))
                            .color(theme.muted)
                            .wrap()
                            .w_full(),
                    ),
            );
        points = points.child(if phone {
            item.w_full()
        } else {
            item.grow(1.0).min_w(0.0)
        });
    }

    col()
        .key("app-settings-utility-why")
        .w_full()
        .gap(space::S)
        .padding(space::M)
        .radius(radius::XL)
        .fill(theme.accent.alpha(0.06))
        .border(1.0, theme.accent.alpha(0.25))
        .child(
            text("Why it matters")
                .font(theme.text(size::UI, 600.0))
                .color(theme.fg),
        )
        .child(points)
        .child(el().w_full().h(1.0).fill(theme.accent.alpha(0.15)))
        .child(
            text(WHY_CLOSE)
                .font(theme.text(size::SMALL, 400.0))
                .color(theme.muted)
                .wrap()
                .w_full(),
        )
}

fn area_note(s: &State, theme: &Theme, area: UtilityArea) -> Option<El> {
    if let Some((err_area, msg)) = &s.app_settings.utility_error
        && *err_area == area
    {
        return Some(kit::notice(
            theme,
            &format!("app-settings-utility-err-{area:?}"),
            Tone::Danger,
            msg.clone(),
        ));
    }
    if s.app_settings.utility_status == Some(area) {
        return Some(
            text("Saved.")
                .key(format!("app-settings-utility-saved-{area:?}"))
                .font(theme.text(size::SMALL, 500.0))
                .color(theme.success)
                .px(space::XS),
        );
    }
    None
}

/// What a General or Private card shows. The Settings page and the first-start guide share it.
pub(crate) struct Panel<'a> {
    pub section: UtilitySection,
    /// Start of the card's element keys.
    pub prefix: &'a str,
    pub value: Option<&'a str>,
    pub models: &'a [Model],
    /// Free models that answer without a key, best first.
    pub free: &'a [String],
    pub loaded: bool,
    pub disabled: bool,
    /// What happens with no model, and whether that means work is waiting.
    pub empty: (String, bool),
    /// Lines under the note about the chosen model.
    pub extra: Option<El>,
}

impl Panel<'_> {
    pub fn anchor(&self) -> String {
        format!("{}-{}-btn", self.prefix, self.section.as_str())
    }
}

fn panel(s: &State, theme: &Theme, section: UtilitySection, saved: Option<&UtilityModels>) -> El {
    let loaded = s.app_settings.utility_loaded;
    let general_off = saved.is_some_and(|u| u.general_off);
    let spec = Panel {
        section,
        prefix: "app-settings-utility",
        value: saved.and_then(|u| match section {
            UtilitySection::General => u.general.as_deref(),
            UtilitySection::Private => u.private.as_deref(),
        }),
        models: &s.models,
        free: saved.map_or(&[][..], |u| &u.free_models),
        loaded,
        disabled: !loaded || s.app_settings.utility_saving,
        empty: (
            empty_text(section, general_off).to_owned(),
            section == UtilitySection::Private || general_off,
        ),
        extra: None,
    };
    panel_view(
        theme,
        spec,
        move |st: &mut State, tx: &mut Tx| open_picker(st, section, tx),
        move |st: &mut State, model: Option<String>| {
            st.save_utility_models(area_for(section), patch_model(section, model));
        },
    )
}

pub(crate) fn panel_view(
    theme: &Theme,
    spec: Panel<'_>,
    open: impl Fn(&mut State, &mut Tx) + Clone + 'static,
    set: impl Fn(&mut State, Option<String>) + Clone + 'static,
) -> El {
    let anchor = spec.anchor();
    let Panel {
        section,
        prefix,
        value,
        models,
        free,
        loaded,
        disabled,
        empty,
        extra,
    } = spec;
    let tone = match section {
        UtilitySection::General => Tone::Accent,
        UtilitySection::Private => Tone::Success,
    };
    let shades = theme.shades(tone);
    let icon = match section {
        UtilitySection::General => &icons::SPARK,
        UtilitySection::Private => &icons::LOCK,
    };
    let tagline = match section {
        UtilitySection::General => "Everyday background work.",
        UtilitySection::Private => "For sensitive text. Never uses General.",
    };
    let usable = section_models(section, models);

    let header = row()
        .w_full()
        .gap(space::M)
        .center_y()
        .child(
            row()
                .size(30.0, 30.0)
                .shrink_by(0.0)
                .radius(radius::S)
                .center()
                .fill(shades.pill)
                .border(1.0, shades.pill_border)
                .child(icons::view(icon, 15.0, shades.ink)),
        )
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(space::HAIR)
                .child(
                    text(section.label())
                        .font(theme.text(size::CARD, 600.0))
                        .color(theme.fg),
                )
                .child(
                    text(tagline)
                        .font(theme.text(size::SMALL, 400.0))
                        .color(theme.muted)
                        .wrap()
                        .w_full(),
                ),
        );

    let control = if !usable.is_empty() || value.is_some() {
        let label = value
            .map(|id| model_label::label(Some(id), models).0)
            .unwrap_or_else(|| "Choose a model".to_owned());
        let mut btn = focusable(row(), theme)
            .key(anchor.clone())
            .grow(1.0)
            .min_w(0.0)
            .h(36.0)
            .px(space::M)
            .gap(space::S)
            .center_y()
            .radius(radius::L)
            .fill(theme.fg.alpha(0.045))
            .border(1.0, theme.border)
            .role("button")
            .label(format!("{} model: {label}", section.label()))
            .child(
                text(label)
                    .font(theme.text(size::UI, if value.is_some() { 500.0 } else { 400.0 }))
                    .color(if value.is_some() {
                        theme.fg
                    } else {
                        theme.muted
                    })
                    .grow(1.0)
                    .min_w(0.0)
                    .truncate(),
            )
            .child(icons::view(&icons::CHEVRON_DOWN, 13.0, theme.muted));
        btn = if disabled {
            btn.disabled(true).opacity(0.5)
        } else {
            btn.hover_fill(theme.fg.alpha(0.07)).on_press(open)
        };
        let mut line = row().w_full().gap(space::S).center_y().child(btn);
        if value.is_some() {
            let set = set.clone();
            let mut clear = kit::small_button(
                theme,
                &format!("{prefix}-{}-clear", section.as_str()),
                None,
                "Clear",
                Look::Quiet,
                move |st: &mut State| set(st, None),
            );
            if disabled {
                clear = clear.disabled(true).opacity(0.5);
            }
            line = line.child(clear);
        }
        line
    } else {
        let msg = match section {
            UtilitySection::Private => {
                "Add a model from a provider you have a key for, or one on your own computer, to use it here."
            }
            UtilitySection::General => {
                "No model is available yet. Add one under Models & providers."
            }
        };
        row().w_full().child(
            text(msg)
                .font(theme.text(size::SMALL, 400.0))
                .color(theme.muted)
                .wrap()
                .w_full(),
        )
    };

    let mut status_col = col().w_full().gap(space::XS);
    if value.is_none() && loaded {
        let (words, waiting) = empty;
        status_col = status_col.child(
            text(words)
                .font(theme.text(size::SMALL, 400.0))
                .color(if waiting { theme.warn } else { theme.muted })
                .wrap()
                .w_full(),
        );
    } else if let Some(id) = value {
        let (note_text, keeps) = privacy_note(id);
        let warn_color = section == UtilitySection::Private && keeps;
        status_col = status_col.child(
            text(note_text)
                .font(theme.text(size::SMALL, 400.0))
                .color(if warn_color { theme.warn } else { theme.muted })
                .wrap()
                .w_full(),
        );
        if section == UtilitySection::Private && is_free_model(id) {
            status_col = status_col.child(
                text(FREE_PRIVATE_WARNING)
                    .font(theme.text(size::SMALL, 400.0))
                    .color(theme.warn)
                    .wrap()
                    .w_full(),
            );
        }
    }

    status_col = status_col.children(extra);
    let offered = suggestions(section, models, free);
    let mut chips_block = col().w_full().gap(space::XS);
    if !offered.is_empty() {
        let mut chips = row().w_full().flex_wrap().gap(space::XS);
        for (idx, id) in offered.into_iter().enumerate() {
            let active = value == Some(id.as_str());
            let short = model_label::label(Some(&id), models).0;
            let label = if records_text(&id) {
                format!("{short} \u{00b7} records text")
            } else {
                short
            };
            let next_val = if active { None } else { Some(id.clone()) };
            let mut chip = focusable(row(), theme)
                .key(format!("{prefix}-{}-chip-{idx}", section.as_str()))
                .h(28.0)
                .px(space::M)
                .gap(space::XS)
                .center_y()
                .radius(radius::PILL)
                .border(1.0, if active { theme.accent } else { theme.border })
                .fill(if active {
                    theme.accent.alpha(0.10)
                } else {
                    theme.fg.alpha(0.02)
                })
                .role("button")
                .label(label.clone())
                .children(active.then(|| icons::view(&icons::TICK, 12.0, theme.fg)))
                .child(
                    text(label)
                        .font(theme.text(size::SMALL, 400.0))
                        .color(if active { theme.fg } else { theme.muted })
                        .truncate(),
                );
            chip = if disabled {
                chip.disabled(true).opacity(0.5)
            } else {
                let set = set.clone();
                chip.hover_fill(theme.fg.alpha(0.06))
                    .on_press(move |st: &mut State| set(st, next_val.clone()))
            };
            chips = chips.child(chip);
        }
        chips_block = chips_block
            .child(
                text("Suggested")
                    .font(theme.text(size::TINY, 500.0))
                    .color(theme.muted),
            )
            .child(chips);
    }

    let good_for: &[&str] = match section {
        UtilitySection::General => &["Coding", "Public", "Everyday"],
        UtilitySection::Private => &["Family", "Health", "Money", "Client work"],
    };
    let mut good_row = row().w_full().flex_wrap().gap(space::XS);
    for use_case in good_for {
        good_row = good_row.child(kit::chip(theme, use_case));
    }
    let choose_text = match section {
        UtilitySection::General => {
            "Free or cheap is fine, even if the provider keeps or learns from the text. Quality still matters."
        }
        UtilitySection::Private => {
            "Pick a provider whose terms you trust, or a model on your own computer. mahcode can\u{2019}t check what a provider does."
        }
    };

    col()
        .key(format!("{prefix}-panel-{}", section.as_str()))
        .w_full()
        .gap(space::M)
        .padding(space::L)
        .radius(radius::XL)
        .fill(theme.fg.alpha(0.025))
        .border(1.0, theme.border)
        .child(header)
        .child(control)
        .child(status_col)
        .children((!offered_empty(models, section, free)).then_some(chips_block))
        .child(
            col()
                .w_full()
                .gap(space::S)
                .pt(space::S)
                .border_sides([1.0, 0.0, 0.0, 0.0], theme.hairline)
                .child(good_row)
                .child(
                    text(choose_text)
                        .font(theme.text(size::SMALL, 400.0))
                        .color(theme.muted)
                        .wrap()
                        .w_full(),
                ),
        )
}

fn offered_empty(models: &[Model], section: UtilitySection, free: &[String]) -> bool {
    suggestions(section, models, free).is_empty()
}

fn section_from_str(v: Option<&str>) -> UtilitySection {
    match v {
        Some("private") => UtilitySection::Private,
        _ => UtilitySection::General,
    }
}

fn limit_choices(current: u32) -> Vec<u32> {
    let mut choices: Vec<u32> = (1..=10).collect();
    if !choices.contains(&current) {
        choices.push(current);
    }
    choices
}

pub fn view(s: &State, theme: &Theme, phone: bool) -> El {
    let saved = s.app_settings.utility_models.as_ref();
    let loaded = s.app_settings.utility_loaded;
    let saving = s.app_settings.utility_saving;

    let general_panel = panel(s, theme, UtilitySection::General, saved);
    let private_panel = panel(s, theme, UtilitySection::Private, saved);
    let panels = if phone {
        col()
            .w_full()
            .gap(space::M)
            .child(general_panel)
            .child(private_panel)
    } else {
        row()
            .w_full()
            .gap(space::M)
            .items_start()
            .child(col().grow(1.0).min_w(0.0).child(general_panel))
            .child(col().grow(1.0).min_w(0.0).child(private_panel))
    };

    let seg_options = [
        Segment::new(UtilitySection::General, "General"),
        Segment::new(UtilitySection::Private, "Private"),
    ];
    let proj_val = section_from_str(saved.and_then(|u| u.new_project_bots.as_deref()));
    let pers_val = section_from_str(saved.and_then(|u| u.new_personal_bots.as_deref()));

    let mut proj_ctrl = col().w(196.0).child(kit::segmented(
        theme,
        "app-settings-utility-proj-default",
        "New project bots use",
        &seg_options,
        proj_val,
        |st: &mut State, sec| {
            st.save_utility_models(
                UtilityArea::Defaults,
                UtilityModelsPatch {
                    new_project_bots: Some(sec.as_str().to_owned()),
                    ..Default::default()
                },
            );
        },
    ));
    let mut pers_ctrl = col().w(196.0).child(kit::segmented(
        theme,
        "app-settings-utility-pers-default",
        "New personal bots use",
        &seg_options,
        pers_val,
        |st: &mut State, sec| {
            st.save_utility_models(
                UtilityArea::Defaults,
                UtilityModelsPatch {
                    new_personal_bots: Some(sec.as_str().to_owned()),
                    ..Default::default()
                },
            );
        },
    ));
    if !loaded {
        proj_ctrl = proj_ctrl.disabled(true).opacity(0.5);
        pers_ctrl = pers_ctrl.disabled(true).opacity(0.5);
    }

    let defaults_group = kit::settings_group(
        theme,
        "Defaults for new bots",
        None,
        vec![
            kit::setting_row(theme, "New project bots use", None, Some(proj_ctrl)),
            kit::setting_row(theme, "New personal bots use", None, Some(pers_ctrl)),
        ],
    );

    let limit_group = s.app_settings.utility_concurrency.map(|limit| {
        let choices = limit_choices(limit);
        let labels: Vec<String> = choices.iter().map(|n| n.to_string()).collect();
        let options: Vec<SelectOption<'_>> = labels
            .iter()
            .map(|l| SelectOption {
                value: l.as_str(),
                label: l.as_str(),
            })
            .collect();
        let current = limit.to_string();
        kit::settings_group(
            theme,
            "Parallel calls",
            None,
            vec![kit::setting_row(
                theme,
                "Parallel utility calls",
                Some("How many compactions, summaries, titles and other utility model calls run at once. The rest wait their turn. Chat turns are never limited."),
                Some(kit::select(
                    theme,
                    Select {
                        key: "app-settings-utility-limit",
                        label: "Parallel utility calls",
                        options: &options,
                        current: &current,
                        open: s.app_settings.utility_limit_open,
                        disabled: !loaded || saving,
                        error: false,
                    },
                    |st: &mut State| {
                        st.app_settings.utility_limit_open = !st.app_settings.utility_limit_open;
                    },
                )),
            )],
        )
    });

    col()
        .w_full()
        .gap(space::XL)
        .child(kit::section_header_opt(
            theme,
            "Utility models",
            Some(UTILITY_INTRO),
            !phone,
        ))
        .children(area_note(s, theme, UtilityArea::Load))
        .child(why_it_matters(theme, phone))
        .child(
            col()
                .key("app-settings-utility-panels-sec")
                .w_full()
                .gap(space::S)
                .child(panels)
                .children(area_note(s, theme, UtilityArea::General))
                .children(area_note(s, theme, UtilityArea::Private)),
        )
        .child(
            col()
                .key("app-settings-utility-defaults-sec")
                .w_full()
                .gap(space::S)
                .child(defaults_group)
                .children(area_note(s, theme, UtilityArea::Defaults)),
        )
        .children(limit_group.map(|g| {
            col()
                .key("app-settings-utility-limit-sec")
                .w_full()
                .gap(space::S)
                .child(g)
                .children(area_note(s, theme, UtilityArea::Limit))
        }))
}

pub fn overlays(s: &State, theme: &Theme, width: f32, height: f32, phone: bool) -> Option<El> {
    if s.app_settings.utility_picker.open
        && let Some(section) = s.app_settings.utility_picker_section
    {
        return Some(kit::picker::view(
            theme,
            &s.app_settings.utility_picker,
            picker_data(s),
            picker_host(),
            kit::picker::Frame {
                anchor: anchor_key(section),
                width: kit::picker::frame_width(width, phone),
                window_height: height,
                sheet: phone,
            },
        ));
    }
    if s.app_settings.utility_limit_open
        && let Some(limit) = s.app_settings.utility_concurrency
    {
        let choices = limit_choices(limit);
        let labels: Vec<String> = choices.iter().map(|n| n.to_string()).collect();
        let options: Vec<SelectOption<'_>> = labels
            .iter()
            .map(|l| SelectOption {
                value: l.as_str(),
                label: l.as_str(),
            })
            .collect();
        let current = limit.to_string();
        return Some(kit::select_menu(
            theme,
            "app-settings-utility-limit",
            &options,
            &current,
            110.0,
            move |st: &mut State, idx| {
                if let Some(&next) = choices.get(idx) {
                    st.save_utility_concurrency(next);
                }
            },
            |st: &mut State| {
                st.app_settings.utility_limit_open = false;
            },
        ));
    }
    None
}
