use std::env;

use gtk::gdk;
use gtk::gio;
use gtk::glib;
use gtk::prelude::*;
use webkit2gtk::{WebView, WebViewExt};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColorScheme {
    Dark,
    Light,
}

impl ColorScheme {
    pub fn is_dark(self) -> bool {
        matches!(self, Self::Dark)
    }

    pub fn background_rgba(self) -> gdk::RGBA {
        match self {
            Self::Dark => gdk::RGBA::new(0.051, 0.067, 0.090, 1.0),
            Self::Light => gdk::RGBA::new(1.0, 1.0, 1.0, 1.0),
        }
    }
}

pub fn parse_gnome_color_scheme(value: &str) -> Option<ColorScheme> {
    match value.trim() {
        "prefer-dark" => Some(ColorScheme::Dark),
        "prefer-light" => Some(ColorScheme::Light),
        _ => None,
    }
}

pub fn parse_portal_color_scheme(value: u32) -> Option<ColorScheme> {
    match value {
        1 => Some(ColorScheme::Dark),
        2 => Some(ColorScheme::Light),
        _ => None,
    }
}

pub fn parse_gtk_theme_hint(theme_name: &str) -> Option<ColorScheme> {
    let lower = theme_name.trim().to_ascii_lowercase();
    if lower.is_empty() {
        return None;
    }
    if lower.ends_with(":dark") || lower.ends_with("-dark") {
        Some(ColorScheme::Dark)
    } else if lower.ends_with(":light") || lower.ends_with("-light") {
        Some(ColorScheme::Light)
    } else {
        None
    }
}

fn read_gnome_settings() -> Option<gio::Settings> {
    let source = gio::SettingsSchemaSource::default()?;
    let schema = source.lookup("org.gnome.desktop.interface", true)?;
    if !schema.has_key("color-scheme") {
        return None;
    }
    Some(gio::Settings::new("org.gnome.desktop.interface"))
}

fn read_portal_color_scheme() -> Option<ColorScheme> {
    let conn = gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE).ok()?;
    let reply = conn
        .call_sync(
            Some("org.freedesktop.portal.Desktop"),
            "/org/freedesktop/portal/desktop",
            "org.freedesktop.portal.Settings",
            "Read",
            Some(&("org.freedesktop.appearance", "color-scheme").to_variant()),
            Some(glib::VariantTy::new("(v)").ok()?),
            gio::DBusCallFlags::NONE,
            500,
            gio::Cancellable::NONE,
        )
        .ok()?;
    let outer: glib::Variant = reply.child_value(0).get()?;
    let val: u32 = outer
        .get::<u32>()
        .or_else(|| outer.child_value(0).get::<u32>())?;
    parse_portal_color_scheme(val)
}

pub fn detect_color_scheme() -> ColorScheme {
    if let Some(settings) = read_gnome_settings()
        && let Some(scheme) = parse_gnome_color_scheme(&settings.string("color-scheme"))
    {
        return scheme;
    }
    if let Some(scheme) = read_portal_color_scheme() {
        return scheme;
    }
    if let Ok(gtk_theme) = env::var("GTK_THEME")
        && let Some(scheme) = parse_gtk_theme_hint(&gtk_theme)
    {
        return scheme;
    }
    if let Some(gtk_settings) = gtk::Settings::default()
        && gtk_settings.is_gtk_application_prefer_dark_theme()
    {
        return ColorScheme::Dark;
    }
    ColorScheme::Light
}

pub fn apply_color_scheme(webview: &WebView, scheme: ColorScheme) {
    if let Some(gtk_settings) = gtk::Settings::default() {
        gtk_settings.set_gtk_application_prefer_dark_theme(scheme.is_dark());
    }
    let bg = scheme.background_rgba();
    webview.set_background_color(&bg);
}

/// Apply current desktop color-scheme and subscribe to live theme changes.
pub fn init_and_watch_theme(webview: &WebView) {
    apply_color_scheme(webview, detect_color_scheme());

    if let Some(gnome) = read_gnome_settings() {
        let wv = webview.clone();
        gnome.connect_changed(Some("color-scheme"), move |settings, _key| {
            let scheme = parse_gnome_color_scheme(&settings.string("color-scheme"))
                .unwrap_or_else(detect_color_scheme);
            apply_color_scheme(&wv, scheme);
        });
        // Keep the GSettings object alive for the lifetime of the WebView so its
        // changed signal continues firing.
        unsafe {
            webview.set_data("mahcode-gnome-settings", gnome);
        }
    }

    if let Ok(conn) = gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE) {
        let wv = webview.clone();
        let sub_id = conn.signal_subscribe(
            Some("org.freedesktop.portal.Desktop"),
            Some("org.freedesktop.portal.Settings"),
            Some("SettingChanged"),
            Some("/org/freedesktop/portal/desktop"),
            Some("org.freedesktop.appearance"),
            gio::DBusSignalFlags::NONE,
            move |_conn, _sender, _path, _iface, _signal, params| {
                let Some(key) = params.child_value(1).get::<String>() else {
                    return;
                };
                if key != "color-scheme" {
                    return;
                }
                let variant = params.child_value(2);
                let val = variant
                    .get::<glib::Variant>()
                    .and_then(|v| v.get::<u32>())
                    .or_else(|| variant.get::<u32>());
                if let Some(scheme) = val.and_then(parse_portal_color_scheme) {
                    apply_color_scheme(&wv, scheme);
                }
            },
        );
        unsafe {
            webview.set_data("mahcode-portal-bus", (conn, sub_id));
        }
    }
}
