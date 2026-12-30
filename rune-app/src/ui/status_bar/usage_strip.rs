//! Compact usage quota strip in the status bar (`UsageStrip.tsx`).

use rune::{Color, Cursor, El, el, row, text};

use crate::model::settings::types::UsageOverview;
use crate::model::sidebar::types::{UsageMode, UsagePrefs};
use crate::model::status_bar::{
    QuotaTone, display_fraction, format_quota_percent, headline_window, ordered_providers,
    quota_tone,
};
use crate::ui::State;
use crate::ui::app_settings::quota::provider_mark;
use crate::ui::kit::{Theme, focusable, icons, radius, size, space};

pub const STRIP_KEY: &str = "status-bar-usage-strip";

pub fn tone_color(theme: &Theme, tone: QuotaTone) -> Color {
    match tone {
        QuotaTone::Ok => theme.fg,
        QuotaTone::Warn => theme.warn,
        QuotaTone::Danger => theme.danger,
    }
}

pub fn bar_color(theme: &Theme, tone: QuotaTone) -> Color {
    match tone {
        QuotaTone::Ok => theme.accent,
        QuotaTone::Warn => theme.warn,
        QuotaTone::Danger => theme.danger,
    }
}

pub fn view(s: &State, theme: &Theme, overview: &UsageOverview, prefs: &UsagePrefs) -> El {
    let visible = ordered_providers(overview, prefs);
    let mode_label = match prefs.mode {
        UsageMode::Left => "Left",
        UsageMode::Used => "Used",
    };

    let mut strip = row()
        .key(STRIP_KEY)
        .h(20.0)
        .px(space::XS)
        .gap(space::S - 2.0)
        .center_y()
        .radius(radius::S)
        .cursor(Cursor::Pointer)
        .role("button")
        .label("Usage quota")
        .hover_fill(theme.fg.alpha(0.08))
        .on_press(|st: &mut State| st.toggle_usage_popover())
        .child(
            text(mode_label)
                .font(theme.text(size::TINY, 400.0))
                .color(theme.muted),
        );

    for provider in visible {
        let failed = provider.status == "refresh_failed" || provider.status == "sign_in_required";
        let value_el = if failed {
            text("⚠")
                .font(theme.text(size::TINY, 500.0))
                .color(theme.warn)
        } else if let Some(hw) = headline_window(provider) {
            let shown = display_fraction(hw.used_fraction, prefs.mode);
            let pct = format_quota_percent(shown);
            let color = tone_color(theme, quota_tone(hw.used_fraction));
            text(pct).font(theme.mono(size::TINY)).color(color)
        } else {
            text("—").font(theme.mono(size::TINY)).color(theme.muted)
        };

        strip = strip.child(
            row()
                .key(format!("status-bar-provider-{}", provider.id))
                .gap(space::XS)
                .center_y()
                .child(provider_mark(theme, &provider.id, &provider.label))
                .child(value_el),
        );
    }

    let refreshing = !s.status_bar.usage_refreshing.is_empty();
    let mut refresh_btn = row()
        .key("status-bar-usage-refresh-all")
        .size(16.0, 16.0)
        .shrink_by(0.0)
        .center()
        .radius(radius::S)
        .role("button")
        .label("Refresh all usage")
        .disabled(refreshing)
        .child(icons::view(
            &icons::REFRESH_CW,
            11.0,
            if refreshing {
                theme.muted.alpha(0.45)
            } else {
                theme.muted
            },
        ));
    if !refreshing {
        refresh_btn = refresh_btn
            .cursor(Cursor::Pointer)
            .hover_fill(theme.fg.alpha(0.10))
            .on_press(|st: &mut State| st.refresh_all_usage());
    }
    // The button is part of the strip, so the popover hangs from it and the hover zone holds it.
    strip.child(focusable(refresh_btn, theme))
}

pub fn thin_bar(theme: &Theme, width: f32, height: f32, used: f64, shown: f64) -> El {
    let pct = shown.clamp(0.0, 1.0) as f32;
    let fill_w = (width * pct).round().max(0.0);
    let color = bar_color(theme, quota_tone(used));
    row()
        .w(width)
        .h(height)
        .shrink_by(0.0)
        .radius(radius::PILL)
        .fill(theme.fg.alpha(0.10))
        .child(el().w(fill_w).h(height).radius(radius::PILL).fill(color))
}
