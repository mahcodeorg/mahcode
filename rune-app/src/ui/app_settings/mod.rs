//! Global Settings window/overlay: navigation, filter, phone layout, and pages.

mod about;
mod appearance;
mod general;

use rune::{El, TextEdit, col, row, text};

use super::State;
use super::kit::{self, NavGroup, NavItem, Search, SettingsShell, Theme, Tone, icons, size, space};
use crate::model::app_prefs::{self, SectionMeta, SettingsSection};

/// State for the global Settings dialog.
#[derive(Default)]
pub struct AppSettingsState {
    pub open: bool,
    pub section: SettingsSection,
    pub phone_menu: bool,
    pub filter: TextEdit,
}

fn nav_visual(id: SettingsSection) -> (&'static rune::Icon, Tone) {
    match id {
        SettingsSection::General => (&icons::SETTINGS, Tone::Accent),
        SettingsSection::Appearance => (&icons::PALETTE, Tone::Accent),
        SettingsSection::Keyboard => (&icons::BRACES, Tone::Warn),
        SettingsSection::Models => (&icons::SPARK, Tone::Accent),
        SettingsSection::Utility => (&icons::CHIP, Tone::Success),
        SettingsSection::Speech => (&icons::MESSAGE, Tone::Warn),
        SettingsSection::Permissions => (&icons::SHIELD, Tone::Success),
        SettingsSection::Automations => (&icons::CALENDAR, Tone::Unread),
        SettingsSection::Mcp => (&icons::PLUG, Tone::Accent),
        SettingsSection::Telegram => (&icons::PLANE, Tone::Unread),
        SettingsSection::Server => (&icons::EXTERNAL, Tone::Unread),
        SettingsSection::Devices => (&icons::USER, Tone::Success),
        SettingsSection::Quota => (&icons::GAUGE, Tone::Danger),
        SettingsSection::About => (&icons::REASONING, Tone::Neutral),
    }
}

pub fn view(s: &State, theme: &Theme, width: f32, _height: f32) -> Option<El> {
    if !s.app_settings.open {
        return None;
    }
    let phone = width < kit::SETTINGS_PHONE_BREAK;
    let filtered = app_prefs::filter_groups(&s.app_settings.filter.text);

    let item_lists: Vec<Vec<NavItem<'_, SettingsSection>>> = filtered
        .iter()
        .map(|g| {
            g.sections
                .iter()
                .map(|sec| {
                    let (icon, tone) = nav_visual(sec.id);
                    NavItem {
                        id: sec.id,
                        label: sec.label,
                        icon,
                        tone,
                    }
                })
                .collect()
        })
        .collect();
    let groups: Vec<NavGroup<'_, SettingsSection>> = filtered
        .iter()
        .zip(item_lists.iter())
        .map(|(g, items)| NavGroup {
            heading: Some(g.heading),
            items: items.as_slice(),
        })
        .collect();

    let search = kit::search_field(
        theme,
        Search {
            key: "app-settings-filter",
            value: &s.app_settings.filter,
            placeholder: "Filter…",
            autofocus: false,
        },
        |st: &mut State| &mut st.app_settings.filter,
        |_, _| {},
    );

    let header = if phone {
        row()
            .w_full()
            .gap(space::M)
            .center_y()
            .child(
                text("Settings")
                    .font(theme.text(size::BODY, 600.0))
                    .color(theme.fg),
            )
            .child(col().grow(1.0).min_w(0.0).child(search))
    } else {
        col()
            .w_full()
            .gap(space::M)
            .child(
                text("Settings")
                    .font(theme.text(size::BODY, 600.0))
                    .color(theme.fg),
            )
            .child(search)
    };

    let active = s.app_settings.section;
    let meta = app_prefs::section_meta(active);
    let page = match active {
        SettingsSection::General => general::view(s, theme, phone),
        SettingsSection::Appearance => appearance::view(s, theme, phone),
        SettingsSection::About => about::view(s, theme, phone),
        _ => placeholder(theme, meta, phone),
    };

    let content = col()
        .key(format!("app-settings-page-{active:?}"))
        .w_full()
        .child(page);

    Some(kit::settings_shell(
        theme,
        SettingsShell {
            key: "app-settings",
            aria_label: "Settings",
            header,
            groups: &groups,
            active,
            phone,
            phone_menu: s.app_settings.phone_menu,
            phone_context: "Settings",
            close_disabled: false,
            footer: None,
            content,
        },
        State::select_app_settings_section,
        |st: &mut State| {
            st.app_settings.phone_menu = true;
        },
        State::close_app_settings,
    ))
}

fn placeholder(theme: &Theme, meta: SectionMeta, phone: bool) -> El {
    col()
        .w_full()
        .gap(kit::space::XL)
        .child(kit::section_header_opt(theme, meta.label, None, !phone))
        .child(kit::notice(
            theme,
            "app-settings-placeholder",
            Tone::Neutral,
            format!("{} is not yet in this app.", meta.label),
        ))
}
