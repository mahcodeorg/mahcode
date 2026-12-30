//! Usage popover (`UsagePopover.tsx`) and detail card (`UsageDetailCard.tsx`).

use chrono::Utc;
use rune::{Align, Cursor, El, Icon, ScrollSpec, Shadow, Side, col, el, row, text};

use crate::model::settings::types::UsageProviderItem;
use crate::model::sidebar::types::{UsageMode, UsagePrefs};
use crate::model::status_bar::{
    display_fraction, format_quota_percent, group_summary, headline_window, ordered_providers,
    reset_in, status_text, updated_label,
};
use crate::ui::State;
use crate::ui::app_settings::quota::provider_mark;
use crate::ui::kit::{self, Popover, Theme, icons, radius, size, space};

use super::usage_strip::{STRIP_KEY, thin_bar};

pub const POPOVER_KEY: &str = "status-bar-usage-popover";
pub const POPOVER_WIDTH: f32 = 460.0;
pub const DETAIL_WIDTH: f32 = 300.0;
pub const DETAIL_KEY: &str = "status-bar-usage-detail";

/// The popover, and beside it the detail card of the provider under the pointer (or pressed).
pub fn view(s: &State, theme: &Theme, width: f32, height: f32) -> Vec<El> {
    if !s.status_bar.popover_open {
        return Vec::new();
    }
    let Some(overview) = s.app_settings.usage_overview.as_ref() else {
        return Vec::new();
    };
    let prefs = &s.sidebar.store.ui_state.prefs.usage;
    let providers = ordered_providers(overview, prefs);

    let selected_provider = s
        .status_bar
        .detail_provider
        .as_deref()
        .and_then(|id| providers.iter().copied().find(|p| p.id == id));

    // Header, rows and footer; the rows scroll when the window is too low for all of them.
    let want_h = 104.0 + 40.0 * providers.len().max(1) as f32;
    let pop_h = want_h.min((height - 80.0).max(160.0));

    let main = kit::popover(
        theme,
        Popover {
            key: POPOVER_KEY,
            anchor: STRIP_KEY,
            // Hangs from the strip's right end, as the web's `side: 'up', align: 'end'`.
            align: Align::End,
            sheet: false,
            width: POPOVER_WIDTH.min(width - 2.0 * space::S),
            height: pop_h,
        },
        |st: &mut State, _| st.close_usage_popover(),
        popover_card(s, theme, &providers, prefs),
    )
    // Pressing the card does not count as pressing outside the popover.
    .modal_accessory(DETAIL_KEY);

    let mut out = vec![main];
    if let Some(provider) = selected_provider {
        // Right of the popover when it fits, else left (the web's `placeDetailFlyout`).
        out.push(
            col()
                .key(DETAIL_KEY)
                .child(detail_card(s, theme, provider, prefs.mode))
                .anchored_fit(POPOVER_KEY, Side::Right, Align::Start, space::S),
        );
    }
    out
}

fn popover_card(
    s: &State,
    theme: &Theme,
    providers: &[&UsageProviderItem],
    prefs: &UsagePrefs,
) -> El {
    let refreshing_all = !s.status_bar.usage_refreshing.is_empty();
    let header = row()
        .w_full()
        .px(14.0)
        .py(10.0)
        .center_y()
        .justify_between()
        .border_sides([0.0, 0.0, 1.0, 0.0], theme.border.alpha(0.6))
        .child(
            row()
                .gap(6.0)
                .center_y()
                .child(
                    text("Usage")
                        .font(theme.text(size::UI, 600.0))
                        .color(theme.fg),
                )
                .child(
                    text("· all agents")
                        .font(theme.text(size::UI, 400.0))
                        .color(theme.muted),
                ),
        )
        .child(
            row()
                .gap(space::XS)
                .center_y()
                .child(icon_button_opt(
                    theme,
                    "usage-popover-refresh-all",
                    &icons::REFRESH_CW,
                    "Refresh all",
                    refreshing_all,
                    |st: &mut State| st.refresh_all_usage(),
                ))
                .child(kit::icon_button(
                    theme,
                    "usage-popover-settings",
                    &icons::SLIDERS_HORIZONTAL,
                    "Usage settings",
                    |st: &mut State| st.open_usage_settings_from_bar(),
                )),
        );

    let mut rows_col = col()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .padding(6.0)
        .gap(2.0)
        .scroll(ScrollSpec {
            stick_bottom: false,
        });
    if providers.is_empty() {
        rows_col = rows_col.child(
            row().w_full().px(10.0).py(16.0).center().child(
                text("No usage providers visible.")
                    .font(theme.text(size::SMALL, 400.0))
                    .color(theme.muted),
            ),
        );
    } else {
        for p in providers {
            rows_col = rows_col.child(provider_row(s, theme, p, prefs.mode));
        }
    }

    // "Manage accounts (coming soon)" is omitted per no-dead-buttons rule.
    let footer = col()
        .w_full()
        .padding(6.0)
        .border_sides([1.0, 0.0, 0.0, 0.0], theme.border.alpha(0.6))
        .child(
            row()
                .key("usage-popover-open-history")
                .w_full()
                .px(10.0)
                .py(8.0)
                .radius(radius::M)
                .center_y()
                .justify_between()
                .cursor(Cursor::Pointer)
                .role("button")
                .label("Usage details & history")
                .hover_fill(theme.fg.alpha(0.06))
                .on_press(|st: &mut State| st.open_usage_history())
                .child(
                    text("Usage details & history")
                        .font(theme.text(size::UI, 500.0))
                        .color(theme.fg),
                )
                .child(icons::view(&icons::CHEVRON_RIGHT, 14.0, theme.muted)),
        );

    col()
        .w_full()
        .h_full()
        .min_h(0.0)
        .radius(radius::XL)
        .child(header)
        .child(rows_col)
        .child(footer)
}

fn provider_row(s: &State, theme: &Theme, p: &UsageProviderItem, mode: UsageMode) -> El {
    let now = Utc::now();
    let headline = headline_window(p);
    let groups = group_summary(p, mode);
    let has_data = (p.status == "ok" || p.status == "stale") && headline.is_some();
    let reset = if has_data {
        headline.and_then(|h| reset_in(h.resets_at.as_deref(), now))
    } else {
        None
    };
    let selected = s.status_bar.detail_provider.as_deref() == Some(p.id.as_str());
    let refreshing = s.status_bar.usage_refreshing.contains(&p.id);

    let mut left = row()
        .gap(space::S)
        .center_y()
        .shrink_by(0.0)
        .child(provider_mark(theme, &p.id, &p.label))
        .child(
            text(p.label.clone())
                .font(theme.text(size::UI, 500.0))
                .color(theme.fg),
        );
    if let Some(plan) = &p.plan
        && !plan.is_empty()
    {
        left = left.child(
            text(format!("· {plan}"))
                .font(theme.text(size::SMALL, 400.0))
                .color(theme.muted),
        );
    }
    if p.status == "stale" && has_data {
        left = left.child(
            row()
                .px(4.0)
                .py(2.0)
                .gap(2.0)
                .center_y()
                .radius(4.0)
                .fill(theme.fg.alpha(0.10))
                .child(icons::view(&icons::CLOCK, 10.0, theme.muted))
                .child(
                    text("stale")
                        .font(theme.text(size::MICRO, 500.0))
                        .color(theme.muted),
                ),
        );
    }

    let right_data = if !has_data {
        let label = if p.status == "ok" || p.status == "stale" {
            "No data"
        } else {
            status_text(&p.status)
        };
        let color = if p.status == "refresh_failed" {
            theme.danger
        } else {
            theme.muted
        };
        text(label)
            .font(theme.text(size::SMALL, 400.0))
            .color(color)
    } else if groups.len() > 1 {
        let mut grp = row().gap(6.0).center_y();
        for (idx, g) in groups.iter().enumerate() {
            if idx > 0 {
                grp = grp.child(
                    text("·")
                        .font(theme.text(size::SMALL, 400.0))
                        .color(theme.muted),
                );
            }
            grp = grp.child(
                text(g.label.clone())
                    .font(theme.text(size::SMALL, 400.0))
                    .color(theme.muted),
            );
            if idx + 1 == groups.len() {
                grp = grp.child(thin_bar(
                    theme,
                    44.0,
                    6.0,
                    g.used_fraction,
                    g.display_fraction,
                ));
            }
            grp = grp.child(
                text(g.percent.clone())
                    .font(theme.text(size::SMALL, 500.0))
                    .color(theme.fg),
            );
        }
        grp
    } else if let Some(hw) = headline {
        let shown = display_fraction(hw.used_fraction, mode);
        let mut r = row().gap(10.0).center_y();
        if let Some(res) = reset {
            r = r.child(
                text(res)
                    .font(theme.text(size::SMALL, 400.0))
                    .color(theme.muted),
            );
        }
        r.child(thin_bar(theme, 44.0, 6.0, hw.used_fraction, shown))
            .child(
                row().w(32.0).shrink_by(0.0).justify_end().child(
                    text(format_quota_percent(shown))
                        .font(theme.text(size::SMALL, 500.0))
                        .color(theme.fg),
                ),
            )
    } else {
        el()
    };

    let pid_select = p.id.clone();
    let pid_hover = p.id.clone();
    let main_btn = row()
        .key(format!("usage-popover-row-{}", p.id))
        .grow(1.0)
        .min_w(0.0)
        .px(10.0)
        .py(8.0)
        .gap(space::M)
        .center_y()
        .justify_between()
        .cursor(Cursor::Pointer)
        .role("menuitem")
        .label(p.label.clone())
        .on_press(move |st: &mut State| st.select_usage_detail_provider(pid_select.clone()))
        .child(left)
        .child(
            row()
                .gap(8.0)
                .center_y()
                .child(right_data)
                .child(icons::view(&icons::CHEVRON_RIGHT, 14.0, theme.muted)),
        );

    // The web shows the refresh button on a row that is not `ok`, while it refreshes, or under
    // the pointer; the slot stays so the row does not move when it appears.
    let hovered = s.status_bar.hovered_provider.as_deref() == Some(p.id.as_str());
    let show_refresh = p.can_refresh && (p.status != "ok" || refreshing || hovered);
    let refresh_slot = if show_refresh {
        let pid_refresh = p.id.clone();
        icon_button_opt(
            theme,
            &format!("usage-popover-refresh-{}", p.id),
            &icons::REFRESH_CW,
            &format!("Refresh {}", p.label),
            refreshing,
            move |st: &mut State| st.refresh_usage_provider(pid_refresh.clone()),
        )
    } else {
        el().size(28.0, 28.0).shrink_by(0.0)
    };

    // The whole row, button included, is lit while it is the one under the pointer or shown.
    let lit = selected || hovered;
    let mut container = row()
        .key(format!("usage-popover-row-box-{}", p.id))
        .w_full()
        .gap(space::XS)
        .center_y()
        .radius(radius::M)
        .on_hover_change(move |st: &mut State, over, _tx| {
            st.hover_usage_provider(&pid_hover, over);
        })
        .child(main_btn)
        .child(refresh_slot);
    if lit {
        container = container.fill(theme.fg.alpha(0.08));
    }
    container
}

fn detail_card(s: &State, theme: &Theme, p: &UsageProviderItem, mode: UsageMode) -> El {
    let now = Utc::now();
    let updated = updated_label(p.fetched_at.as_deref(), now);
    let mode_label = match mode {
        UsageMode::Used => "Used",
        UsageMode::Left => "Left",
    };
    let refreshing = s.status_bar.usage_refreshing.contains(&p.id);

    let mut title_row = row()
        .gap(space::S)
        .center_y()
        .min_w(0.0)
        .child(provider_mark(theme, &p.id, &p.label))
        .child(
            text(p.label.clone())
                .font(theme.text(size::UI, 600.0))
                .color(theme.fg),
        );
    if let Some(plan) = &p.plan
        && !plan.is_empty()
    {
        title_row = title_row.child(
            text(format!("· {plan}"))
                .font(theme.text(size::SMALL, 400.0))
                .color(theme.muted),
        );
    }

    let mut header_right = row().gap(6.0).center_y().shrink_by(0.0);
    if let Some(upd) = updated {
        header_right = header_right.child(
            text(upd)
                .font(theme.text(size::SMALL, 400.0))
                .color(theme.muted),
        );
    }
    if p.can_refresh {
        let pid = p.id.clone();
        header_right = header_right.child(icon_button_opt(
            theme,
            &format!("usage-detail-refresh-{}", p.id),
            &icons::REFRESH_CW,
            &format!("Refresh {}", p.label),
            refreshing,
            move |st: &mut State| st.refresh_usage_provider(pid.clone()),
        ));
    }

    let header = row()
        .w_full()
        .px(14.0)
        .py(10.0)
        .gap(space::S)
        .center_y()
        .justify_between()
        .border_sides([0.0, 0.0, 1.0, 0.0], theme.border.alpha(0.6))
        .child(title_row)
        .child(header_right);

    let mode_btn = row()
        .key("usage-detail-mode-toggle")
        .px(10.0)
        .py(4.0)
        .gap(6.0)
        .center_y()
        .radius(radius::M)
        .border(1.0, theme.border.alpha(0.6))
        .fill(theme.fg.alpha(0.04))
        .cursor(Cursor::Pointer)
        .role("button")
        .label(if mode == UsageMode::Used {
            "Show remaining usage"
        } else {
            "Show used usage"
        })
        .hover_fill(theme.fg.alpha(0.08))
        .on_press(|st: &mut State| st.toggle_usage_mode_from_bar())
        .child(
            text(mode_label)
                .font(theme.text(size::SMALL, 500.0))
                .color(theme.fg),
        )
        .child(icons::view(&icons::CHEVRONS_UP_DOWN, 12.0, theme.muted));

    let mut body = col().w_full().padding(12.0).gap(10.0);
    if p.status != "ok" {
        let status_color = if p.status == "refresh_failed" {
            theme.danger
        } else {
            theme.fg
        };
        let mut status_box = col()
            .w_full()
            .px(12.0)
            .py(8.0)
            .gap(2.0)
            .radius(radius::M)
            .border(1.0, theme.border.alpha(0.6))
            .fill(theme.fg.alpha(0.03))
            .child(
                text(status_text(&p.status))
                    .font(theme.text(size::SMALL, 500.0))
                    .color(status_color),
            );
        if let Some(msg) = &p.message
            && !msg.is_empty()
        {
            status_box = status_box.child(
                text(msg.clone())
                    .font(theme.text(size::SMALL, 400.0))
                    .color(theme.muted)
                    .wrap()
                    .w_full(),
            );
        }
        body = body.child(status_box);
    }

    if let Some(err) = s.status_bar.usage_errors.get(&p.id) {
        body = body.child(
            text(err.clone())
                .font(theme.text(size::SMALL, 400.0))
                .color(theme.danger)
                .wrap()
                .w_full(),
        );
    }

    if p.groups.is_empty() {
        body = body.child(row().w_full().justify_end().child(mode_btn));
    } else {
        for (idx, group) in p.groups.iter().enumerate() {
            let mut grp_hdr = row().w_full().center_y().justify_between().child(
                text(group.label.clone())
                    .font(theme.text(size::UI, 600.0))
                    .color(theme.fg),
            );
            if idx == 0 {
                grp_hdr = grp_hdr.child(mode_btn.clone());
            }
            let mut grp_box = col()
                .w_full()
                .padding(12.0)
                .gap(10.0)
                .radius(radius::M)
                .border(1.0, theme.border.alpha(0.6))
                .fill(theme.fg.alpha(0.02))
                .child(grp_hdr);

            for win in &group.windows {
                let reset = reset_in(win.resets_at.as_deref(), now);
                let shown = display_fraction(win.used_fraction, mode);
                let mut left = row().gap(6.0).center_y().min_w(0.0).child(
                    text(win.label.clone())
                        .font(theme.text(size::SMALL, 500.0))
                        .color(theme.fg),
                );
                if let Some(res) = reset {
                    let res_text = if res == "now" {
                        "· resetting now".to_owned()
                    } else {
                        format!("· resets in {res}")
                    };
                    left = left.child(
                        text(res_text)
                            .font(theme.text(size::SMALL, 400.0))
                            .color(theme.muted),
                    );
                }
                if let Some(mult) = &win.multiplier
                    && !mult.is_empty()
                {
                    left = left.child(
                        row()
                            .px(4.0)
                            .py(1.0)
                            .radius(4.0)
                            .fill(theme.accent.alpha(0.15))
                            .child(
                                text(mult.clone())
                                    .font(theme.text(size::MICRO, 600.0))
                                    .color(theme.accent),
                            ),
                    );
                }
                let win_col = col()
                    .w_full()
                    .gap(4.0)
                    .child(
                        row()
                            .w_full()
                            .center_y()
                            .justify_between()
                            .gap(space::S)
                            .child(left)
                            .child(
                                text(format_quota_percent(shown))
                                    .font(theme.text(size::SMALL, 500.0))
                                    .color(theme.fg),
                            ),
                    )
                    .child(thin_bar(
                        theme,
                        DETAIL_WIDTH - 48.0,
                        6.0,
                        win.used_fraction,
                        shown,
                    ));
                grp_box = grp_box.child(win_col);
            }
            body = body.child(grp_box);
        }
    }

    col()
        .key(format!("usage-detail-card-{}", p.id))
        .w(DETAIL_WIDTH)
        .shrink_by(0.0)
        .fill(theme.panel)
        .radius(radius::XL)
        .border(1.0, theme.border)
        .box_shadow(Shadow {
            x: 0.0,
            y: 12.0,
            blur: 36.0,
            spread: 0.0,
            color: rune::Color::srgb(0x000000).alpha(if theme.dark { 0.55 } else { 0.18 }),
            inset: false,
        })
        .child(header)
        .child(body)
}

fn icon_button_opt(
    theme: &Theme,
    key: &str,
    icon: &'static Icon,
    label: &str,
    disabled: bool,
    on_press: impl Fn(&mut State) + 'static,
) -> El {
    if !disabled {
        return kit::icon_button(theme, key, icon, label, on_press);
    }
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
