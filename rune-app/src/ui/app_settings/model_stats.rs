//! Model stats settings group (Artificial Analysis API key, global toggle, refresh interval).

use rune::{El, TextEdit, col, row, text};

use super::super::kit::{self, Look, Select, SelectOption, TextField, Theme, Tone, space};
use super::super::state::State;
use crate::model::model_stats::{ModelStatsResponse, ModelStatsSettingsPatch, RefreshInterval};

pub struct ModelStatsSettingsUi {
    pub data: Option<ModelStatsResponse>,
    pub loaded: bool,
    pub saving: bool,
    pub refreshing: bool,
    pub error: Option<String>,
    pub key_input: TextEdit,
    pub interval_open: bool,
}

impl Default for ModelStatsSettingsUi {
    fn default() -> Self {
        Self {
            data: None,
            loaded: false,
            saving: false,
            refreshing: false,
            error: None,
            key_input: TextEdit::default().secure(),
            interval_open: false,
        }
    }
}

fn interval_options() -> Vec<SelectOption<'static>> {
    RefreshInterval::ALL
        .iter()
        .map(|i| SelectOption {
            value: i.as_str(),
            label: i.label(),
        })
        .collect()
}

fn fmt_status_line(stats: &ModelStatsResponse, refreshing: bool) -> String {
    if refreshing {
        return "Refreshing benchmark data…".to_owned();
    }
    if !stats.enabled {
        return "Stats disabled".to_owned();
    }
    let count = stats.models.len();
    let updated = match stats.fetched_at.as_deref() {
        Some(raw) => {
            if let Ok(dt) = chrono::DateTime::parse_from_rfc3339(raw) {
                let secs = (chrono::Utc::now() - dt.with_timezone(&chrono::Utc))
                    .num_seconds()
                    .max(0);
                if secs < 60 {
                    "Updated just now".to_owned()
                } else if secs < 3600 {
                    format!("Updated {}m ago", secs / 60)
                } else if secs < 86_400 {
                    format!("Updated {}h ago", secs / 3600)
                } else {
                    format!("Updated {}d ago", secs / 86_400)
                }
            } else {
                format!("Updated {raw}")
            }
        }
        None => "Not fetched yet".to_owned(),
    };
    if count > 0 {
        format!("{updated} · {count} models")
    } else {
        updated
    }
}

/// The "Models & providers" page, hosting the Model stats group.
pub fn models_page(s: &State, theme: &Theme, phone: bool) -> El {
    col()
        .w_full()
        .gap(space::XL)
        .child(kit::section_header_opt(
            theme,
            "Models & providers",
            Some("Configure model providers and optional benchmark stats."),
            !phone,
        ))
        .child(group(s, theme, phone))
}

/// The "Model stats" settings group.
pub fn group(s: &State, theme: &Theme, phone: bool) -> El {
    let ui = &s.app_settings.model_stats;
    let stats = ui.data.as_ref();
    let loaded = ui.loaded;
    let saving = ui.saving;
    let refreshing = ui.refreshing;

    let has_settings_key = stats.is_some_and(|d| d.has_settings_key);
    let has_global_key = stats.is_some_and(|d| d.has_global_key);
    let enabled = stats.is_some_and(|d| d.enabled);
    let interval = stats.map_or(RefreshInterval::SixHours, |d| d.refresh_interval);

    let key_placeholder = if has_settings_key {
        "Key saved"
    } else {
        "Enter API key"
    };
    let key_hint = if has_settings_key {
        "Key saved on daemon (write-only). Enter a new key to replace."
    } else {
        "Stored securely on the daemon; never shown after saving."
    };
    let has_draft_key = !ui.key_input.text.trim().is_empty();

    let mut key_actions = row()
        .w_full()
        .gap(space::S)
        .center_y()
        .child(col().grow(1.0).min_w(0.0).child(kit::text_field(
            theme,
            TextField {
                key: "app-settings-model-stats-key",
                label: None,
                value: &ui.key_input,
                placeholder: key_placeholder,
                hint: None,
                error: None,
                mono: true,
                disabled: !loaded || saving,
                max_len: Some(512),
                edit: |st: &mut State| &mut st.app_settings.model_stats.key_input,
                changed: |_, _| {},
            },
        )))
        .child(
            kit::small_button(
                theme,
                "app-settings-model-stats-save-key",
                None,
                if saving { "Saving…" } else { "Save" },
                if has_draft_key {
                    Look::Accent
                } else {
                    Look::Quiet
                },
                |st: &mut State| {
                    let key = st.app_settings.model_stats.key_input.text.trim().to_owned();
                    if key.is_empty() {
                        return;
                    }
                    st.save_model_stats_settings(ModelStatsSettingsPatch {
                        api_key: Some(key),
                        ..Default::default()
                    });
                },
            )
            .disabled(!loaded || saving || !has_draft_key),
        );

    if has_settings_key {
        key_actions = key_actions.child(
            kit::small_button(
                theme,
                "app-settings-model-stats-remove-key",
                None,
                "Remove",
                Look::Danger,
                |st: &mut State| {
                    st.save_model_stats_settings(ModelStatsSettingsPatch {
                        api_key: Some(String::new()),
                        ..Default::default()
                    });
                },
            )
            .disabled(!loaded || saving),
        );
    }

    let switch_disabled = !loaded || saving || !has_global_key || has_settings_key;
    let switch_hint = if has_settings_key {
        "Always on while a key is saved in Settings."
    } else if has_global_key {
        "A global key is set on the daemon. Turn on to show stats in the model picker."
    } else {
        "Add an API key above or set ARTIFICIAL_ANALYSIS_API_KEY on the daemon."
    };

    let options = interval_options();
    let select_ctrl = kit::select(
        theme,
        Select {
            key: "app-settings-model-stats-interval",
            label: "Refresh frequency",
            options: &options,
            current: interval.as_str(),
            open: ui.interval_open,
            disabled: !loaded || saving,
            error: false,
        },
        |st: &mut State| {
            st.app_settings.model_stats.interval_open = !st.app_settings.model_stats.interval_open;
        },
    );

    let status_text = stats
        .map(|d| fmt_status_line(d, refreshing))
        .unwrap_or_else(|| "Loading…".to_owned());

    let refresh_row = row()
        .gap(space::S)
        .center_y()
        .child(
            text(status_text)
                .font(theme.text(kit::size::SMALL, 400.0))
                .color(theme.muted)
                .truncate(),
        )
        .child(
            kit::small_button(
                theme,
                "app-settings-model-stats-refresh",
                None,
                if refreshing {
                    "Refreshing…"
                } else {
                    "Refresh now"
                },
                Look::Quiet,
                |st: &mut State| st.refresh_model_stats(),
            )
            .disabled(!loaded || saving || refreshing || !enabled),
        );

    let card = kit::settings_group(
        theme,
        "Model stats",
        None,
        vec![
            kit::setting_row(
                theme,
                "API key",
                Some(key_hint),
                Some(
                    col()
                        .w(if phone { 220.0 } else { 300.0 })
                        .child(key_actions),
                ),
            ),
            kit::setting_row(
                theme,
                "Show stats in model picker",
                Some(switch_hint),
                Some(kit::switch(
                    theme,
                    "app-settings-model-stats-toggle",
                    "Show stats in model picker",
                    enabled,
                    switch_disabled,
                    |st: &mut State| {
                        let current = st
                            .app_settings
                            .model_stats
                            .data
                            .as_ref()
                            .is_some_and(|d| d.enabled);
                        st.save_model_stats_settings(ModelStatsSettingsPatch {
                            enabled: Some(!current),
                            ..Default::default()
                        });
                    },
                )),
            ),
            kit::setting_row(
                theme,
                "Refresh frequency",
                Some("How often the daemon refreshes benchmark data."),
                Some(select_ctrl),
            ),
            kit::setting_row(
                theme,
                "Data status",
                Some("Data: Artificial Analysis"),
                Some(refresh_row),
            ),
        ],
    );

    let err_msg = ui
        .error
        .as_deref()
        .or_else(|| stats.and_then(|d| d.last_error.as_deref()));

    let mut out = col().w_full().gap(space::S).child(card);
    if let Some(msg) = err_msg {
        out = out.child(kit::notice_box(
            theme,
            "app-settings-model-stats-error",
            Tone::Danger,
            row()
                .w_full()
                .gap(space::S)
                .center_y()
                .child(
                    text(msg.to_owned())
                        .font(theme.text(kit::size::SMALL, 400.0))
                        .color(theme.fg)
                        .grow(1.0)
                        .min_w(0.0)
                        .wrap(),
                )
                .child(kit::small_button(
                    theme,
                    "app-settings-model-stats-retry",
                    None,
                    "Try again",
                    Look::Quiet,
                    |st: &mut State| st.refresh_model_stats(),
                )),
        ));
    }
    out
}

pub fn overlays(s: &State, theme: &Theme) -> Option<El> {
    if !s.app_settings.model_stats.interval_open {
        return None;
    }
    let current = s
        .app_settings
        .model_stats
        .data
        .as_ref()
        .map_or(RefreshInterval::SixHours, |d| d.refresh_interval);
    let options = interval_options();
    Some(kit::select_menu(
        theme,
        "app-settings-model-stats-interval",
        &options,
        current.as_str(),
        180.0,
        |st: &mut State, idx| {
            st.app_settings.model_stats.interval_open = false;
            if let Some(interval) = RefreshInterval::ALL.get(idx) {
                st.save_model_stats_settings(ModelStatsSettingsPatch {
                    refresh_interval: Some(interval.as_str().to_owned()),
                    ..Default::default()
                });
            }
        },
        |st: &mut State| {
            st.app_settings.model_stats.interval_open = false;
        },
    ))
}
