//! Devices & relay settings page, matching `DevicesSection.tsx`.

use chrono::Utc;
use rune::{El, col, row, text};

use crate::model::overview::text::{ago, parse_time};
use crate::model::settings::devices::RelayDevice;
use crate::model::settings::types::{Command, RelayStatus, Reply};
use crate::ui::State;
use crate::ui::kit::{self, Confirm, Theme, Tone, focusable, icons, radius, size, space};

#[derive(Default)]
pub struct DevicesSettingsState {
    pub devices: Option<Vec<RelayDevice>>,
    pub relay: Option<RelayStatus>,
    pub loading: bool,
    pub error: Option<String>,
    pub revoking: Option<String>,
    pub confirm_revoke: Option<RelayDevice>,
    pub seq: u64,
}

impl State {
    pub fn load_devices_settings(&mut self) {
        let dev = &mut self.app_settings.devices;
        dev.loading = true;
        dev.revoking = None;
        dev.error = None;
        dev.seq = dev.seq.wrapping_add(1);
        let seq = dev.seq;
        self.preferences
            .send_global(Command::LoadDevicesSettings { seq });
    }

    pub fn invalidate_devices_requests(&mut self) {
        let dev = &mut self.app_settings.devices;
        dev.seq = dev.seq.wrapping_add(1);
        dev.loading = false;
        dev.revoking = None;
        dev.confirm_revoke = None;
    }

    pub(super) fn revoke_relay_device(&mut self, id: String) {
        let dev = &mut self.app_settings.devices;
        dev.seq = dev.seq.wrapping_add(1);
        let seq = dev.seq;
        dev.revoking = Some(id.clone());
        dev.loading = false;
        dev.error = None;
        dev.confirm_revoke = None;
        self.preferences
            .send_global(Command::RevokeRelayDevice { seq, id });
    }
}

fn state_label(state: &str) -> &str {
    match state {
        "disabled" => "Not configured",
        "connecting" => "Connecting",
        "online" => "Online",
        "offline" => "Offline",
        "credential_rejected" => "Credentials rejected",
        other => other,
    }
}

fn relay_group(theme: &Theme, status: &RelayStatus) -> El {
    let mut items = vec![kit::setting_row(
        theme,
        "Status",
        status.last_error.as_deref(),
        Some(
            text(state_label(&status.state))
                .font(theme.text(size::SMALL, 400.0))
                .color(theme.muted),
        ),
    )];
    if let Some(url) = status.relay_url.as_deref().filter(|s| !s.is_empty()) {
        items.push(kit::setting_row(
            theme,
            "Relay URL",
            None,
            Some(
                text(url.to_owned())
                    .font(theme.mono(size::SMALL))
                    .color(theme.muted)
                    .truncate(),
            ),
        ));
    }
    if let Some(machine) = status.machine_name.as_deref().filter(|s| !s.is_empty()) {
        items.push(kit::setting_row(
            theme,
            "Machine name",
            None,
            Some(
                text(machine.to_owned())
                    .font(theme.text(size::SMALL, 400.0))
                    .color(theme.muted)
                    .truncate(),
            ),
        ));
    }
    kit::settings_group(theme, "Relay", None, items).key("app-settings-devices-relay-group")
}

fn device_row(theme: &Theme, device: &RelayDevice, revoking: bool, idx: usize) -> El {
    let mut title_row = row().w_full().gap(space::S).center_y().child(
        text(device.name.clone())
            .font(theme.text(size::CARD, 500.0))
            .color(theme.fg)
            .truncate()
            .min_w(0.0),
    );
    if device.current {
        let shades = theme.shades(Tone::Accent);
        title_row = title_row.child(
            row()
                .px(space::XS + 2.0)
                .py(1.0)
                .radius(radius::S)
                .fill(shades.pill)
                .shrink_by(0.0)
                .child(
                    text("this device")
                        .font(theme.text(size::TINY, 500.0))
                        .color(shades.ink),
                ),
        );
    }

    let seen = device
        .last_seen_rfc3339()
        .as_deref()
        .and_then(parse_time)
        .map(|at| ago(at, Utc::now()));
    let subtitle = match seen {
        Some(rel) => format!("{} · {} · seen {rel}", device.platform, device.fingerprint),
        None => format!("{} · {}", device.platform, device.fingerprint),
    };

    let info = col()
        .grow(1.0)
        .min_w(0.0)
        .gap(space::HAIR)
        .child(title_row)
        .child(
            text(subtitle)
                .font(theme.text(size::TINY, 400.0))
                .color(theme.muted)
                .truncate()
                .w_full(),
        );

    let dev_clone = device.clone();
    let revoke_btn = if revoking {
        row()
            .key(format!("app-settings-devices-revoke-{idx}"))
            .size(28.0, 28.0)
            .shrink_by(0.0)
            .center()
            .role("button")
            .label(format!("Revoke {}", device.name))
            .disabled(true)
            .child(icons::view(&icons::TRASH, 15.0, theme.muted.alpha(0.35)))
    } else {
        focusable(row(), theme)
            .key(format!("app-settings-devices-revoke-{idx}"))
            .size(28.0, 28.0)
            .shrink_by(0.0)
            .radius(radius::S)
            .center()
            .role("button")
            .label(format!("Revoke {}", device.name))
            .hover(theme.fg.alpha(0.06))
            .on_press(move |s: &mut State| {
                s.app_settings.devices.confirm_revoke = Some(dev_clone.clone());
            })
            .child(icons::view(&icons::TRASH, 15.0, theme.muted))
    };

    row()
        .key(format!("app-settings-devices-row-{idx}"))
        .w_full()
        .px(space::L)
        .py(space::M)
        .gap(space::M)
        .center_y()
        .child(
            row()
                .grow(1.0)
                .min_w(0.0)
                .gap(space::M)
                .center_y()
                .child(icons::view(&icons::SMARTPHONE, 16.0, theme.muted))
                .child(info),
        )
        .child(revoke_btn)
}

pub fn view(s: &State, theme: &Theme, phone: bool) -> El {
    let dev = &s.app_settings.devices;
    let mut page = col().w_full().gap(space::XL).child(kit::section_header_opt(
        theme,
        "Devices & relay",
        Some("The relay link of this daemon and the devices paired to it."),
        !phone,
    ));

    if let Some(status) = dev.relay.as_ref() {
        page = page.child(relay_group(theme, status));
    }

    if let Some(err) = dev.error.as_deref() {
        page = page.child(kit::notice(
            theme,
            "app-settings-devices-error",
            Tone::Danger,
            err.to_owned(),
        ));
        if dev.devices.is_none() {
            page = page.child(
                row()
                    .key("app-settings-devices-retry-row")
                    .items_start()
                    .child(kit::button(
                        theme,
                        "app-settings-devices-retry",
                        "Retry",
                        |s: &mut State| {
                            s.load_devices_settings();
                        },
                    )),
            );
        }
    }

    let items: Vec<El> = match dev.devices.as_deref() {
        None if dev.error.is_none() => vec![
            row()
                .key("app-settings-devices-loading")
                .px(space::L)
                .py(space::M + 2.0)
                .gap(space::S)
                .center_y()
                .child(kit::spinner_ring(
                    theme,
                    14.0,
                    theme.muted,
                    !theme.avatar_motion,
                ))
                .child(
                    text("Loading…")
                        .font(theme.text(size::SMALL, 400.0))
                        .color(theme.muted),
                ),
        ],
        None => Vec::new(),
        Some([]) => vec![
            text("No devices are paired.")
                .key("app-settings-devices-empty")
                .font(theme.text(size::SMALL, 400.0))
                .color(theme.muted)
                .px(space::L)
                .py(space::M + 2.0),
        ],
        Some(list) => list
            .iter()
            .enumerate()
            .map(|(i, d)| device_row(theme, d, dev.revoking.as_deref() == Some(d.id.as_str()), i))
            .collect(),
    };

    page.child(
        kit::settings_group(theme, "Paired devices", None, items)
            .key("app-settings-devices-list-group"),
    )
}

pub fn overlays(s: &State, theme: &Theme) -> Vec<El> {
    let Some(device) = s.app_settings.devices.confirm_revoke.as_ref() else {
        return Vec::new();
    };
    let message = if device.current {
        "Revoke this device? It loses access immediately and must be paired again.".to_owned()
    } else {
        format!(
            "Revoke \"{}\" ({})? It loses access immediately.",
            device.name, device.fingerprint
        )
    };
    let id = device.id.clone();
    vec![kit::confirm(
        theme,
        Confirm {
            key: "app-settings-devices-confirm-revoke",
            title: "Revoke device?",
            message,
            confirm: "Revoke",
            busy: s.app_settings.devices.revoking.as_deref() == Some(id.as_str()),
            error: None,
        },
        |s: &mut State| s.app_settings.devices.confirm_revoke = None,
        move |s: &mut State| s.revoke_relay_device(id.clone()),
    )]
}

pub(in crate::ui) fn apply_reply(s: &mut State, reply: Reply) -> Option<Reply> {
    match reply {
        Reply::DevicesSettingsLoaded {
            seq,
            devices,
            relay,
        } => {
            let dev = &mut s.app_settings.devices;
            if seq != dev.seq || !s.app_settings.open {
                return None;
            }
            dev.loading = false;
            match devices {
                Ok(list) => {
                    dev.devices = Some(list);
                    dev.error = None;
                }
                Err(err) => {
                    dev.error = Some(err.message);
                }
            }
            if let Ok(status) = relay {
                dev.relay = Some(status);
            }
            None
        }
        Reply::RelayDeviceRevoked { seq, id, result } => {
            let dev = &mut s.app_settings.devices;
            if seq != dev.seq {
                return None;
            }
            dev.revoking = None;
            dev.seq = dev.seq.wrapping_add(1);
            match result {
                Ok(()) => {
                    if let Some(list) = &mut dev.devices {
                        list.retain(|d| d.id != id);
                    }
                    dev.error = None;
                }
                Err(err) => {
                    dev.error = Some(err.message);
                }
            }
            None
        }
        other => Some(other),
    }
}
