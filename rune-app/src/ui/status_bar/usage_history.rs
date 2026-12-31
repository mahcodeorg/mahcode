//! Usage details & history dialog (`UsageHistory.tsx`, `UsageHistoryChart.tsx`).

use chrono::Utc;
use rune::{Color, Cursor, El, Shadow, col, el, row, text};

use crate::model::settings::types::UsageOverview;
use crate::model::sidebar::types::UsageMode;
use crate::model::status_bar::{
    ChartPoint, build_chart_segments, display_fraction, filter_history_range, format_axis_date,
    format_quota_percent, history_summary, status_text,
};
use crate::ui::State;
use crate::ui::app_settings::quota::provider_mark;
use crate::ui::kit::{self, Segment, Theme, icons, radius, size, space};

pub const HISTORY_KEY: &str = "status-bar-usage-history-dialog";
const PLOT_W: f32 = 440.0;
const PLOT_H: f32 = 176.0;
const Y_AXIS_W: f32 = 38.0;
const DAY_MS: i64 = 24 * 60 * 60 * 1000;

pub fn view(s: &State, theme: &Theme, width: f32, height: f32, narrow: bool) -> Option<El> {
    if !s.status_bar.history_open {
        return None;
    }
    let overview = s.app_settings.usage_overview.as_ref()?;
    let mode = s.sidebar.store.ui_state.prefs.usage.mode;
    let sel_provider = s.status_bar.history_provider.as_deref().unwrap_or("claude");
    let sel_window = s.status_bar.history_window.as_deref().unwrap_or("5h");
    let range = s.status_bar.range_days();

    let (provider_label, window_label) = find_window_label(overview, sel_provider, sel_window);

    let header = row()
        .w_full()
        .px(space::L)
        .py(space::M)
        .center_y()
        .justify_between()
        .border_sides([0.0, 0.0, 1.0, 0.0], theme.border)
        .child(
            text("Usage details & history")
                .font(theme.text(size::BODY, 600.0))
                .color(theme.fg),
        )
        .child(kit::icon_button(
            theme,
            "usage-history-close",
            &icons::CLOSE,
            "Close",
            |st: &mut State| st.close_usage_history(),
        ));

    let sidebar = provider_window_list(theme, overview, sel_provider, sel_window, mode);

    let range_options = [Segment::new(7_u32, "7d"), Segment::new(30_u32, "30d")];
    let range_ctrl = kit::segmented(
        theme,
        "usage-history-range",
        "Time range",
        &range_options,
        range,
        |st: &mut State, days| st.set_usage_history_range(days),
    );

    let now_ms = Utc::now().timestamp_millis();
    let from_ms = now_ms - i64::from(range) * DAY_MS;
    let raw_points = s
        .status_bar
        .history_data
        .as_ref()
        .map(|h| h.points.as_slice())
        .unwrap_or(&[]);
    let filtered = filter_history_range(raw_points, range, now_ms);
    let summary = history_summary(&filtered);

    let fmt_stat = |v: Option<f64>| {
        v.map(|f| format_quota_percent(display_fraction(f, mode)))
            .unwrap_or_else(|| "—".to_owned())
    };

    let chart_area = if s.status_bar.history_loading {
        row()
            .w_full()
            .h(220.0)
            .center()
            .radius(radius::M)
            .border(1.0, theme.border)
            .fill(theme.fg.alpha(0.03))
            .child(kit::loading_line(
                theme,
                "usage-history-loading",
                "Loading usage history…",
                !theme.avatar_motion,
            ))
    } else if let Some(err) = &s.status_bar.history_error {
        row()
            .w_full()
            .h(220.0)
            .center()
            .px(space::L)
            .radius(radius::M)
            .border(1.0, theme.danger.alpha(0.3))
            .fill(theme.danger.alpha(0.10))
            .child(
                text(err.clone())
                    .font(theme.text(size::SMALL, 400.0))
                    .color(theme.danger)
                    .wrap(),
            )
    } else if filtered.is_empty() {
        row()
            .w_full()
            .h(220.0)
            .center()
            .px(space::L)
            .radius(radius::M)
            .border(1.0, theme.border)
            .fill(theme.fg.alpha(0.03))
            .child(
                text("No samples yet for this window")
                    .font(theme.text(size::SMALL, 400.0))
                    .color(theme.muted),
            )
    } else {
        let segments = build_chart_segments(&filtered, PLOT_W, PLOT_H, mode, from_ms, now_ms);
        chart_view(theme, &segments, mode, from_ms, now_ms)
    };

    let peak_label = if mode == UsageMode::Left {
        "Min left"
    } else {
        "Peak"
    };
    let stats_row = row()
        .w_full()
        .pt(space::M)
        .gap(space::S)
        .border_sides([1.0, 0.0, 0.0, 0.0], theme.border)
        .child(stat_cell(theme, "Latest", &fmt_stat(summary.latest)))
        .child(stat_cell(theme, peak_label, &fmt_stat(summary.peak)))
        .child(stat_cell(theme, "Average", &fmt_stat(summary.average)));

    let right_section = col()
        .grow(1.0)
        .min_w(0.0)
        .padding(space::L)
        .gap(space::L)
        .child(
            row()
                .w_full()
                .center_y()
                .justify_between()
                .gap(space::S)
                .child(
                    row()
                        .gap(4.0)
                        .center_y()
                        .min_w(0.0)
                        .child(
                            text(provider_label)
                                .font(theme.text(size::UI, 600.0))
                                .color(theme.fg),
                        )
                        .child(
                            text(format!("· {window_label}"))
                                .font(theme.text(size::UI, 400.0))
                                .color(theme.muted),
                        ),
                )
                .child(col().w(104.0).child(range_ctrl)),
        )
        .child(chart_area)
        .child(stats_row);

    let body = if narrow {
        col()
            .w_full()
            .child(
                col()
                    .w_full()
                    .max_h(180.0)
                    .scroll(rune::ScrollSpec::default())
                    .padding(space::M)
                    .border_sides([0.0, 0.0, 1.0, 0.0], theme.border)
                    .child(sidebar),
            )
            .child(right_section)
    } else {
        row()
            .w_full()
            .child(
                col()
                    .w(220.0)
                    .max_h(420.0)
                    .scroll(rune::ScrollSpec::default())
                    .shrink_by(0.0)
                    .padding(space::M)
                    .border_sides([0.0, 1.0, 0.0, 0.0], theme.border)
                    .child(sidebar),
            )
            .child(right_section)
    };

    let dialog_w = (width - 2.0 * space::L).min(760.0);
    let dialog_h = (height - 2.0 * space::XL).min(520.0);

    let card = col()
        .key(HISTORY_KEY)
        .w(dialog_w)
        .max_h(dialog_h)
        .fill(theme.panel)
        .radius(radius::XL)
        .border(1.0, theme.border)
        .role("dialog")
        .label("Usage history")
        .box_shadow(Shadow {
            x: 0.0,
            y: 16.0,
            blur: 40.0,
            spread: 0.0,
            color: Color::srgb(0x000000).alpha(if theme.dark { 0.55 } else { 0.18 }),
            inset: false,
        })
        .modal_tx(true, |st: &mut State, _| st.close_usage_history())
        .child(header)
        .child(body);

    Some(
        col()
            .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
            .fill(Color::srgb(0x000000).alpha(0.4))
            .pt((height * 0.1).max(space::L))
            .on_press(|st: &mut State| st.close_usage_history())
            .child(row().w_full().justify_center().child(card)),
    )
}

fn stat_cell(theme: &Theme, label: &str, value: &str) -> El {
    col()
        .grow(1.0)
        .gap(2.0)
        .child(
            text(label.to_owned())
                .font(theme.text(size::SMALL, 400.0))
                .color(theme.muted),
        )
        .child(
            text(value.to_owned())
                .font(theme.mono(size::SMALL))
                .color(theme.fg),
        )
}

fn find_window_label(
    overview: &UsageOverview,
    provider_id: &str,
    window_id: &str,
) -> (String, String) {
    let Some(provider) = overview.providers.iter().find(|p| p.id == provider_id) else {
        return (provider_id.to_owned(), window_id.to_owned());
    };
    for group in &provider.groups {
        if let Some(win) = group.windows.iter().find(|w| w.id == window_id) {
            return (provider.label.clone(), win.label.clone());
        }
    }
    (provider.label.clone(), window_id.to_owned())
}

fn provider_window_list(
    theme: &Theme,
    overview: &UsageOverview,
    sel_provider: &str,
    sel_window: &str,
    mode: UsageMode,
) -> El {
    let mut list = col().w_full().gap(space::M);
    for provider in &overview.providers {
        let has_windows = provider.groups.iter().any(|g| !g.windows.is_empty());
        let mut p_col = col().w_full().gap(space::XS);
        let mut p_hdr = row()
            .w_full()
            .px(space::S)
            .py(space::XS)
            .center_y()
            .justify_between()
            .gap(space::S)
            .child(
                row()
                    .gap(6.0)
                    .center_y()
                    .child(provider_mark(theme, &provider.id, &provider.label))
                    .child(
                        text(provider.label.clone())
                            .font(theme.text(size::SMALL, 600.0))
                            .color(theme.fg),
                    ),
            );
        if !has_windows {
            let color = if provider.status == "refresh_failed" {
                theme.danger
            } else {
                theme.muted
            };
            p_hdr = p_hdr.child(
                text(status_text(&provider.status))
                    .font(theme.text(size::TINY, 400.0))
                    .color(color),
            );
        }
        p_col = p_col.child(p_hdr);

        for group in &provider.groups {
            if group.windows.is_empty() {
                continue;
            }
            if provider.groups.len() > 1 {
                p_col = p_col.child(
                    text(group.label.to_uppercase())
                        .font(theme.text(size::MICRO, 500.0))
                        .color(theme.muted)
                        .px(space::S),
                );
            }
            for win in &group.windows {
                let selected = provider.id == sel_provider && win.id == sel_window;
                let shown = display_fraction(win.used_fraction, mode);
                let pid = provider.id.clone();
                let wid = win.id.clone();
                let mut item = row()
                    .key(format!("usage-history-win-{}-{}", provider.id, win.id))
                    .w_full()
                    .px(10.0)
                    .py(6.0)
                    .radius(radius::M)
                    .center_y()
                    .justify_between()
                    .gap(space::S)
                    .cursor(Cursor::Pointer)
                    .role("button")
                    .label(format!("{} {}", provider.label, win.label))
                    .hover_fill(theme.fg.alpha(0.05))
                    .on_press(move |st: &mut State| {
                        st.select_usage_history_window(pid.clone(), wid.clone())
                    })
                    .child(
                        text(win.label.clone())
                            .font(theme.text(size::SMALL, if selected { 500.0 } else { 400.0 }))
                            .color(if selected { theme.fg } else { theme.muted }),
                    )
                    .child(
                        text(format_quota_percent(shown))
                            .font(theme.mono(size::SMALL))
                            .color(if selected { theme.fg } else { theme.muted }),
                    );
                if selected {
                    item = item.fill(theme.fg.alpha(0.10));
                }
                p_col = p_col.child(item);
            }
        }
        list = list.child(p_col);
    }
    list
}

fn chart_view(
    theme: &Theme,
    segments: &[Vec<ChartPoint>],
    mode: UsageMode,
    from_ms: i64,
    to_ms: i64,
) -> El {
    let mut plot = el().w(PLOT_W).h(PLOT_H);

    // Gridlines at 100%, 50%, 0%.
    for frac in [0.0_f32, 0.5, 1.0] {
        let y = (1.0 - frac) * PLOT_H;
        plot = plot.child(
            el().w(PLOT_W)
                .h(1.0)
                .fill(theme.border.alpha(0.35))
                .absolute(0.0, y),
        );
    }

    // Warn (80%) and Danger (95%) threshold lines.
    let warn_y = ((1.0 - display_fraction(0.8, mode)) as f32) * PLOT_H;
    let danger_y = ((1.0 - display_fraction(0.95, mode)) as f32) * PLOT_H;
    plot = plot
        .child(
            el().w(PLOT_W)
                .h(1.0)
                .fill(theme.warn.alpha(0.65))
                .absolute(0.0, warn_y),
        )
        .child(
            el().w(PLOT_W)
                .h(1.0)
                .fill(theme.danger.alpha(0.75))
                .absolute(0.0, danger_y),
        );

    let last_t = segments.last().and_then(|s| s.last()).map(|p| p.t_ms);
    for seg in segments {
        for (idx, pt) in seg.iter().enumerate() {
            // Subtle vertical column fill under point.
            let bar_h = (PLOT_H - pt.y).max(0.0);
            if bar_h > 0.5 {
                plot = plot.child(
                    el().w(2.0)
                        .h(bar_h)
                        .fill(theme.accent.alpha(0.16))
                        .absolute((pt.x - 1.0).clamp(0.0, PLOT_W - 2.0), pt.y),
                );
            }
            if let Some(next) = seg.get(idx + 1) {
                let x0 = pt.x.min(next.x);
                let w = (next.x - pt.x).abs().max(2.0);
                let y = (pt.y + next.y) * 0.5;
                plot = plot.child(
                    el().w(w)
                        .h(2.0)
                        .fill(theme.accent)
                        .absolute(x0.clamp(0.0, PLOT_W - w), y.clamp(0.0, PLOT_H - 2.0)),
                );
            }
            let is_last = last_t == Some(pt.t_ms);
            let r = if is_last { 3.5 } else { 2.5 };
            plot = plot.child(
                el().size(r * 2.0, r * 2.0)
                    .radius(r)
                    .fill(theme.accent)
                    .absolute(
                        (pt.x - r).clamp(0.0, PLOT_W - r * 2.0),
                        (pt.y - r).clamp(0.0, PLOT_H - r * 2.0),
                    ),
            );
        }
    }

    let y_labels = col()
        .w(Y_AXIS_W)
        .h(PLOT_H)
        .justify_between()
        .pr(space::S)
        .child(
            row().w_full().justify_end().child(
                text("100%")
                    .font(theme.mono(size::MICRO))
                    .color(theme.muted),
            ),
        )
        .child(
            row()
                .w_full()
                .justify_end()
                .child(text("50%").font(theme.mono(size::MICRO)).color(theme.muted)),
        )
        .child(
            row()
                .w_full()
                .justify_end()
                .child(text("0%").font(theme.mono(size::MICRO)).color(theme.muted)),
        );

    let mid_ms = (from_ms + to_ms) / 2;
    let x_labels = row()
        .w(PLOT_W)
        .pl(Y_AXIS_W)
        .justify_between()
        .child(
            text(format_axis_date(from_ms))
                .font(theme.text(size::MICRO, 400.0))
                .color(theme.muted),
        )
        .child(
            text(format_axis_date(mid_ms))
                .font(theme.text(size::MICRO, 400.0))
                .color(theme.muted),
        )
        .child(
            text(format_axis_date(to_ms))
                .font(theme.text(size::MICRO, 400.0))
                .color(theme.muted),
        );

    col()
        .w_full()
        .gap(space::XS)
        .child(row().child(y_labels).child(plot))
        .child(x_labels)
}
