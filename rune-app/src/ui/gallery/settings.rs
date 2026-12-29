//! Gallery samples for the settings kit components in normal, focused, disabled, and error states.

use rune::{El, TextEdit, col, row, text};

use super::Gallery;
use crate::ui::kit::{
    self, NavGroup, NavItem, SaveFooter, Select, SelectOption, SettingsShell, TextArea, TextField,
    Theme, Tone, icons, size, space,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum SampleTab {
    #[default]
    General,
    Avatar,
    Utility,
}

pub struct SettingsSamples {
    pub dialog_open: bool,
    pub tab: SampleTab,
    pub phone_menu: bool,
    pub name: TextEdit,
    pub focused_field: TextEdit,
    pub disabled_field: TextEdit,
    pub error_field: TextEdit,
    pub notes: TextEdit,
    pub notes_err: TextEdit,
    pub sw_on: bool,
    pub sw_off: bool,
    pub check_on: bool,
    pub select_open: bool,
    pub select_val: usize,
}

impl Default for SettingsSamples {
    fn default() -> SettingsSamples {
        let mut focused_field = TextEdit::new("Focused value");
        focused_field.focused = true;
        SettingsSamples {
            dialog_open: false,
            tab: SampleTab::General,
            phone_menu: false,
            name: TextEdit::new("Gardener"),
            focused_field,
            disabled_field: TextEdit::new("Read only value"),
            error_field: TextEdit::new(""),
            notes: TextEdit::new("Keep the ferns moist.\nRotate pots every Monday."),
            notes_err: TextEdit::new(""),
            sw_on: true,
            sw_off: false,
            check_on: true,
            select_open: false,
            select_val: 0,
        }
    }
}

const SELECT_OPTS: &[SelectOption<'static>] = &[
    SelectOption {
        value: "cron",
        label: "Cron expression",
    },
    SelectOption {
        value: "interval",
        label: "Every interval",
    },
    SelectOption {
        value: "once",
        label: "One time",
    },
];

/// The open list of the sample select, for the window's root.
pub fn select_menu(g: &Gallery, theme: &Theme) -> Option<El> {
    let s = &g.settings;
    s.select_open.then(|| {
        kit::select_menu(
            theme,
            "gs-sel",
            SELECT_OPTS,
            SELECT_OPTS[s.select_val.min(SELECT_OPTS.len() - 1)].value,
            200.0,
            |g: &mut Gallery, idx| {
                g.settings.select_val = idx;
                g.settings.select_open = false;
            },
            |g: &mut Gallery| g.settings.select_open = false,
        )
    })
}

pub fn view(g: &Gallery, theme: &Theme) -> El {
    let s = &g.settings;
    let selected_val = SELECT_OPTS[s.select_val.min(SELECT_OPTS.len() - 1)].value;

    let text_fields = kit::settings_group(
        theme,
        "Text fields",
        None,
        vec![
            col()
                .w_full()
                .padding(space::L)
                .gap(space::M)
                .child(kit::text_field(
                    theme,
                    TextField {
                        key: "gs-name",
                        label: Some("Normal"),
                        value: &s.name,
                        placeholder: "Bot name",
                        hint: Some("Up to 48 characters."),
                        error: None,
                        max_len: Some(48),
                        mono: false,
                        disabled: false,
                        edit: |g: &mut Gallery| &mut g.settings.name,
                        changed: |_, _| {},
                    },
                ))
                .child(kit::text_field(
                    theme,
                    TextField {
                        key: "gs-focused",
                        label: Some("Focused"),
                        value: &s.focused_field,
                        placeholder: "Focused",
                        hint: None,
                        error: None,
                        max_len: None,
                        mono: false,
                        disabled: false,
                        edit: |g: &mut Gallery| &mut g.settings.focused_field,
                        changed: |_, _| {},
                    },
                ))
                .child(kit::text_field(
                    theme,
                    TextField {
                        key: "gs-disabled",
                        label: Some("Disabled"),
                        value: &s.disabled_field,
                        placeholder: "Disabled",
                        hint: Some("Cannot be edited while saving."),
                        error: None,
                        max_len: None,
                        mono: true,
                        disabled: true,
                        edit: |g: &mut Gallery| &mut g.settings.disabled_field,
                        changed: |_, _| {},
                    },
                ))
                .child(kit::text_field(
                    theme,
                    TextField {
                        key: "gs-error",
                        label: Some("Error"),
                        value: &s.error_field,
                        placeholder: "Bot name",
                        hint: None,
                        error: Some("Bot name cannot be empty."),
                        max_len: Some(48),
                        mono: false,
                        disabled: false,
                        edit: |g: &mut Gallery| &mut g.settings.error_field,
                        changed: |_, _| {},
                    },
                )),
        ],
    );

    let areas = kit::settings_group(
        theme,
        "Multi-line fields",
        None,
        vec![
            col()
                .w_full()
                .padding(space::L)
                .gap(space::M)
                .child(kit::text_area(
                    theme,
                    TextArea {
                        key: "gs-notes",
                        label: Some("Instructions (normal)"),
                        value: &s.notes,
                        placeholder: "Write instructions…",
                        hint: Some("Included in this bot's context."),
                        error: None,
                        min_h: 72.0,
                        max_h: 160.0,
                        mono: false,
                        disabled: false,
                        edit: |g: &mut Gallery| &mut g.settings.notes,
                        changed: |_, _| {},
                    },
                ))
                .child(kit::text_area(
                    theme,
                    TextArea {
                        key: "gs-notes-err",
                        label: Some("Prompt (error)"),
                        value: &s.notes_err,
                        placeholder: "Write the prompt to send…",
                        hint: None,
                        error: Some("Write the prompt to send to the bot."),
                        min_h: 56.0,
                        max_h: 120.0,
                        mono: true,
                        disabled: false,
                        edit: |g: &mut Gallery| &mut g.settings.notes_err,
                        changed: |_, _| {},
                    },
                )),
        ],
    );

    let toggles = kit::settings_group(
        theme,
        "Switches & checkboxes",
        None,
        vec![
            kit::setting_row(
                theme,
                "Enabled switch",
                Some("Click or press Space / Enter to toggle."),
                Some(kit::switch(
                    theme,
                    "gs-sw-on",
                    "Enabled switch",
                    s.sw_on,
                    false,
                    |g: &mut Gallery| g.settings.sw_on = !g.settings.sw_on,
                )),
            ),
            kit::setting_row(
                theme,
                "Off switch",
                Some("Normal unchecked state."),
                Some(kit::switch(
                    theme,
                    "gs-sw-off",
                    "Off switch",
                    s.sw_off,
                    false,
                    |g: &mut Gallery| g.settings.sw_off = !g.settings.sw_off,
                )),
            ),
            kit::setting_row(
                theme,
                "Disabled switch",
                Some("Locked while another operation runs."),
                Some(kit::switch(
                    theme,
                    "gs-sw-dis",
                    "Disabled switch",
                    true,
                    true,
                    |_: &mut Gallery| {},
                )),
            ),
            kit::checkbox_row(
                theme,
                "gs-chk-on",
                "Checkbox row",
                Some("Auto-compact after 1 hour of inactivity."),
                s.check_on,
                false,
                |g: &mut Gallery| g.settings.check_on = !g.settings.check_on,
            ),
            kit::checkbox_row(
                theme,
                "gs-chk-dis",
                "Disabled checkbox row",
                Some("Unavailable in this context."),
                false,
                true,
                |_: &mut Gallery| {},
            ),
        ],
    );

    let selects = kit::settings_group(
        theme,
        "Select",
        None,
        vec![
            kit::setting_row(
                theme,
                "Normal select",
                Some("Choose when the schedule runs."),
                Some(kit::select(
                    theme,
                    Select {
                        key: "gs-sel",
                        label: "Schedule type",
                        options: SELECT_OPTS,
                        current: selected_val,
                        open: s.select_open,
                        disabled: false,
                        error: false,
                    },
                    |g: &mut Gallery| g.settings.select_open = !g.settings.select_open,
                )),
            ),
            kit::setting_row(
                theme,
                "Disabled select",
                None,
                Some(kit::select(
                    theme,
                    Select {
                        key: "gs-sel-dis",
                        label: "Disabled select",
                        options: SELECT_OPTS,
                        current: "interval",
                        open: false,
                        disabled: true,
                        error: false,
                    },
                    |_: &mut Gallery| {},
                )),
            ),
            kit::setting_row(
                theme,
                "Error select",
                Some("Must pick a valid schedule type."),
                Some(kit::select(
                    theme,
                    Select {
                        key: "gs-sel-err",
                        label: "Error select",
                        options: SELECT_OPTS,
                        current: "cron",
                        open: false,
                        disabled: false,
                        error: true,
                    },
                    |_: &mut Gallery| {},
                )),
            ),
        ],
    );

    let notices = col()
        .w_full()
        .gap(space::S)
        .child(kit::notice(
            theme,
            "gs-notice-muted",
            Tone::Neutral,
            "Neutral notice: saved responses are read only.",
        ))
        .child(kit::notice(
            theme,
            "gs-notice-warn",
            Tone::Warn,
            "Warning notice: free gateway models may record text.",
        ))
        .child(kit::notice(
            theme,
            "gs-notice-danger",
            Tone::Danger,
            "Danger notice: could not save bot settings.",
        ));

    let footers = col()
        .w_full()
        .gap(space::S)
        .child(kit::save_footer(
            theme,
            SaveFooter {
                key: "gs-foot-clean",
                done_only: false,
                can_save: false,
                saving: false,
                busy: false,
                save_label: "Save settings",
            },
            |_: &mut Gallery| {},
            |_: &mut Gallery| {},
        ))
        .child(kit::save_footer(
            theme,
            SaveFooter {
                key: "gs-foot-dirty",
                done_only: false,
                can_save: true,
                saving: false,
                busy: false,
                save_label: "Save settings",
            },
            |_: &mut Gallery| {},
            |_: &mut Gallery| {},
        ))
        .child(kit::save_footer(
            theme,
            SaveFooter {
                key: "gs-foot-done",
                done_only: true,
                can_save: false,
                saving: false,
                busy: false,
                save_label: "Save settings",
            },
            |_: &mut Gallery| {},
            |_: &mut Gallery| {},
        ));

    col()
        .w_full()
        .gap(space::L)
        .child(kit::section_header(
            theme,
            "Settings kit",
            Some("Shell, groups, rows, fields, switches, select, notices and save footer."),
        ))
        .child(row().gap(space::S).child(kit::button(
            theme,
            "gs-open-dialog",
            "Open settings dialog sample",
            |g: &mut Gallery| g.settings.dialog_open = true,
        )))
        .child(text_fields)
        .child(areas)
        .child(toggles)
        .child(selects)
        .child(notices)
        .child(footers)
}

pub fn dialog(g: &Gallery, theme: &Theme, width: f32) -> Option<El> {
    if !g.settings.dialog_open {
        return None;
    }
    let groups = [NavGroup {
        heading: None,
        items: &[
            NavItem {
                id: SampleTab::General,
                label: "General",
                icon: &icons::FILE_TEXT,
                tone: Tone::Unread,
            },
            NavItem {
                id: SampleTab::Avatar,
                label: "Avatar",
                icon: &icons::PALETTE,
                tone: Tone::Accent,
            },
            NavItem {
                id: SampleTab::Utility,
                label: "Utility model",
                icon: &icons::CHIP,
                tone: Tone::Success,
            },
        ],
    }];
    let (title, desc) = match g.settings.tab {
        SampleTab::General => ("General", "Name and permanent context instructions."),
        SampleTab::Avatar => ("Avatar", "Choose how this bot appears in the sidebar."),
        SampleTab::Utility => (
            "Utility model",
            "Background model and context compaction settings.",
        ),
    };
    let content = col()
        .w_full()
        .gap(space::L)
        .child(kit::section_header(theme, title, Some(desc)))
        .child(kit::notice(
            theme,
            "gs-dlg-note",
            Tone::Neutral,
            "Sample page inside the reusable settings shell.",
        ));
    let header = col()
        .child(
            text("Gardener")
                .font(theme.text(size::CARD, 600.0))
                .color(theme.fg)
                .truncate(),
        )
        .child(
            text("Bot settings")
                .font(theme.text(size::TINY, 450.0))
                .color(theme.faint)
                .truncate(),
        );
    let footer = kit::save_footer(
        theme,
        SaveFooter {
            key: "gs-dlg",
            done_only: false,
            can_save: false,
            saving: false,
            busy: false,
            save_label: "Save settings",
        },
        |g: &mut Gallery| g.settings.dialog_open = false,
        |g: &mut Gallery| g.settings.dialog_open = false,
    );
    Some(kit::settings_shell(
        theme,
        SettingsShell {
            key: "gs-dlg",
            aria_label: "Bot settings",
            header,
            groups: &groups,
            active: g.settings.tab,
            phone: width < kit::SETTINGS_PHONE_BREAK,
            phone_menu: g.settings.phone_menu,
            phone_context: "Gardener",
            close_disabled: false,
            footer: Some(footer),
            content,
        },
        |g: &mut Gallery, tab| {
            g.settings.tab = tab;
            g.settings.phone_menu = false;
        },
        |g: &mut Gallery| g.settings.phone_menu = true,
        |g: &mut Gallery| g.settings.dialog_open = false,
    ))
}
