//! Utility models settings page, matching `UtilityModelsSection.tsx`.

use rune::{El, Tx, col, row, text};

use super::utility_card::{Panel, UTILITY_INTRO, panel_view};
use super::utility_why::why_it_matters;
use super::{UtilityArea, UtilitySection};
use crate::model::api::UtilityModelsPatch;
use crate::model::overview::types::UtilityModels;
use crate::model::picker::Catalog;
use crate::model::settings::draft::{is_native_model, records_text};
use crate::ui::State;
use crate::ui::kit::{self, Segment, Select, SelectOption, Theme, Tone, picker, size, space};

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
            .child(col().grow(1.0).min_w(0.0).child(general_panel.grow(1.0)))
            .child(col().grow(1.0).min_w(0.0).child(private_panel.grow(1.0)))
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
