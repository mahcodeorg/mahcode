//! The panel behind the ring: context, quotas, tokens, compaction, watchdog, session.

use rune::{Align, Color, El, ScrollSpec, Shadow, Side, col, el, row, text};

use super::chip::level_color;
use super::{Data, State, data};
use crate::model::sidebar::model_info::format_tokens;
use crate::model::telemetry::{Source, group_digits, relative_time};
use crate::ui::kit::{self, Theme, Tone, icons, radius, size, space};
use crate::ui::overview;

fn words(theme: &Theme, value: impl Into<String>, color: Color, points: f32) -> El {
    text(value.into())
        .font(theme.text(points, 450.0))
        .color(color)
}

/// One `label … value` line, keyed `telemetry-<label>`.
fn line(theme: &Theme, label: &str, value: El) -> El {
    row()
        .w_full()
        .gap(16.0)
        .py(2.0)
        .center_y()
        .child(words(theme, label, theme.muted, size::SMALL).shrink_by(0.0))
        .child(el().grow(1.0))
        .child(
            value
                .key(format!(
                    "telemetry-{}",
                    label.to_lowercase().replace(' ', "-")
                ))
                .min_w(0.0),
        )
}

fn fact(theme: &Theme, label: &str, value: impl Into<String>) -> El {
    line(
        theme,
        label,
        words(theme, value, theme.fg, size::SMALL).truncate(),
    )
}

fn section(theme: &Theme, key: &str, title: &str, aside: Option<El>, body: El) -> El {
    col()
        .key(format!("telemetry-section-{key}"))
        .w_full()
        .px(16.0)
        .py(12.0)
        .gap(8.0)
        .border_sides([1.0, 0.0, 0.0, 0.0], theme.hairline)
        .child(
            row()
                .w_full()
                .center_y()
                .child(
                    text(title.to_uppercase())
                        .font(theme.text(size::TINY, 600.0))
                        .color(theme.faint),
                )
                .child(el().grow(1.0))
                .children(aside),
        )
        .child(body)
}

fn context(theme: &Theme, data: &Data) -> El {
    let view = &data.view;
    let used = view.used.map_or("—".to_owned(), group_digits);
    let window = if view.window_known {
        group_digits(view.window)
    } else {
        "unknown".to_owned()
    };
    let share = view.percent_label().unwrap_or_else(|| {
        if view.used.is_some() {
            "unknown"
        } else {
            "no prompt yet"
        }
        .to_owned()
    });
    let bar = col()
        .w_full()
        .child(kit::bar_sized(
            theme,
            view.ratio,
            level_color(theme, view.level, theme.accent),
            6.0,
        ))
        .children(view.threshold_ratio.map(|at| {
            row()
                .absolute(0.0, -4.0)
                .w_full()
                .h(14.0)
                .child(el().w_frac(at).h(1.0))
                .child(
                    el().key("telemetry-threshold-mark")
                        .size(1.0, 14.0)
                        .shrink_by(0.0)
                        .fill(theme.fg.alpha(0.5)),
                )
        }));
    let t = view.threshold;
    let note = match (t.effective, t.source) {
        (Some(at), source) => format!(
            "Auto-compacts at {}{}",
            format_tokens(at),
            if source == Source::Default {
                " (80% of window)"
            } else {
                ""
            }
        ),
        (None, Source::Invalid) => "Compaction settings unavailable (.mc/compact.md)".to_owned(),
        (None, _) => "Compaction threshold unknown (model window unknown)".to_owned(),
    };
    col()
        .w_full()
        .gap(8.0)
        .child(
            row()
                .w_full()
                .center_y()
                .child(
                    row()
                        .key("telemetry-used")
                        .center_y()
                        .child(words(theme, used, theme.fg, size::UI))
                        .child(words(theme, format!(" / {window}"), theme.muted, size::UI)),
                )
                .child(el().grow(1.0))
                .child(words(theme, share, theme.muted, size::SMALL).key("telemetry-share")),
        )
        .child(bar)
        .child(words(theme, note, theme.faint, size::TINY).key("telemetry-threshold-note"))
}

fn tokens(theme: &Theme, data: &Data) -> El {
    let u = &data.usage;
    let mut body = col()
        .w_full()
        .child(fact(theme, "Input", group_digits(u.input_tokens)))
        .child(fact(theme, "Output", group_digits(u.output_tokens)));
    if u.reasoning_tokens > 0 {
        body = body.child(fact(theme, "Reasoning", group_digits(u.reasoning_tokens)));
    }
    body.child(fact(theme, "Cache read", group_digits(u.cache_read_tokens)))
        .child(fact(
            theme,
            "Cache write",
            group_digits(u.cache_write_tokens),
        ))
        .child(fact(
            theme,
            "Total",
            group_digits(u.input_tokens + u.output_tokens),
        ))
}

fn compaction(s: &State, theme: &Theme, data: &Data, reduced_motion: bool) -> El {
    let disabled = data.running || data.compacting || !data.connected;
    let label = if data.compacting {
        "Compacting"
    } else {
        "Compact now"
    };
    let color = if disabled { theme.faint } else { theme.accent };
    let mut button = kit::focusable(row(), theme)
        .key("telemetry-compact")
        .h(28.0)
        .px(8.0)
        .gap(6.0)
        .center_y()
        .radius(radius::S)
        .role("button")
        .label(label)
        .children(
            data.compacting
                .then(|| kit::spinner_ring(theme, 12.0, theme.accent, reduced_motion)),
        )
        .child(words(theme, label, color, size::TINY));
    button = if disabled {
        button.disabled(true)
    } else {
        button.on_press(|s: &mut State| s.telemetry_compact())
    };
    let _ = s;
    let settings = data.compaction.as_ref();
    let body = if settings.is_some_and(|c| !c.settings_valid) {
        col().w_full().child(line(
            theme,
            "Status",
            words(
                theme,
                "Unavailable (.mc/compact.md)",
                theme.shades(Tone::Warn).ink,
                size::SMALL,
            ),
        ))
    } else {
        let t = data.view.threshold;
        let mut body = col().w_full().child(fact(
            theme,
            "Threshold",
            t.effective.map_or("unknown".to_owned(), group_digits),
        ));
        if let Some(set) = t.configured {
            body = body.child(fact(theme, "Configured", group_digits(set)));
        }
        let model = settings.and_then(|c| c.model.clone());
        let model_value = match model {
            Some(id) => text(id)
                .font(theme.mono(size::SMALL))
                .color(theme.fg)
                .truncate(),
            None => words(theme, "session model", theme.muted, size::SMALL).truncate(),
        };
        body.child(fact(
            theme,
            "Model cap",
            t.model_cap.map_or("unavailable".to_owned(), group_digits),
        ))
        .child(line(theme, "Model", model_value))
        .child(fact(
            theme,
            "Instructions",
            if settings.is_some_and(|c| c.custom_prompt) {
                "custom"
            } else {
                "built-in"
            },
        ))
    };
    section(theme, "compaction", "Compaction", Some(button), body)
}

fn watchdog_switch(theme: &Theme, enabled: bool, disabled: bool) -> El {
    if !disabled {
        return kit::switch(
            theme,
            "telemetry-watchdog",
            "Session watchdog",
            enabled,
            false,
            move |s: &mut State| s.telemetry_watchdog(!enabled),
        );
    }
    // Muted colours instead of `.opacity(...)` so an open telemetry sheet has no group-opacity layer.
    let knob = el().size(16.0, 16.0).radius(8.0).fill(if enabled {
        theme.accent_fg.alpha(0.55)
    } else {
        theme.fg.alpha(0.28)
    });
    let track = row()
        .key("telemetry-watchdog")
        .size(36.0, 20.0)
        .shrink_by(0.0)
        .px(2.0)
        .radius(radius::PILL)
        .center_y()
        .role("switch")
        .label(format!(
            "Session watchdog: {}",
            if enabled { "On" } else { "Off" }
        ))
        .fill(if enabled {
            theme.accent.alpha(0.45)
        } else {
            theme.fg.alpha(0.08)
        })
        .child(knob)
        .disabled(true);
    if enabled {
        track.justify_end()
    } else {
        track.justify_start()
    }
}

fn watchdog(theme: &Theme, data: &Data) -> El {
    let wd = data.watchdog;
    let enabled = wd.is_some_and(|w| w.enabled);
    let disabled = !data.connected || !wd.is_some_and(|w| w.available || w.enabled);
    let toggle = watchdog_switch(theme, enabled, disabled);
    let (status, color) = match wd {
        Some(w) if w.running => ("● evaluating", theme.accent),
        Some(w) if w.enabled => ("idle", theme.fg),
        Some(w) if !w.available => (
            "unavailable (.mc/watchdog.md)",
            theme.shades(Tone::Warn).ink,
        ),
        _ => ("off for this session", theme.muted),
    };
    let mut body = col().w_full().child(line(
        theme,
        "Status",
        words(theme, status, color, size::SMALL),
    ));
    if let Some(w) = wd.filter(|w| w.enabled) {
        let often = match w.frequency_seconds {
            Some(secs) => format!("every {secs}s"),
            None if w.running => "running".to_owned(),
            None => "on stop".to_owned(),
        };
        body = body.child(fact(theme, "Frequency", often));
    }
    section(theme, "watchdog", "Watchdog", Some(toggle), body)
}

fn session(theme: &Theme, data: &Data) -> El {
    let now = chrono::Utc::now().timestamp_millis();
    let status = if data.running {
        let since = data.turn_started_at_ms.map(|at| {
            format!(
                " {}",
                crate::model::processes::format_duration((now - at).max(0))
            )
        });
        words(
            theme,
            format!("running{}", since.unwrap_or_default()),
            theme.accent,
            size::SMALL,
        )
    } else {
        words(theme, "idle", theme.fg, size::SMALL)
    };
    let subagents = if data.subagents_total == 0 {
        "none".to_owned()
    } else {
        format!(
            "{} running · {} total",
            data.subagents_running, data.subagents_total
        )
    };
    let mut body = col()
        .w_full()
        .child(line(theme, "Status", status))
        .child(line(
            theme,
            "Model",
            text(data.model.clone().unwrap_or_else(|| "default".to_owned()))
                .font(theme.mono(size::SMALL))
                .color(theme.fg)
                .truncate(),
        ));
    if !data.agent.is_empty() {
        body = body.child(fact(theme, "Agent", data.agent.clone()));
    }
    body = body.child(fact(theme, "Subagents", subagents));
    if let Some(started) = relative_time(&data.created_at, now) {
        body = body.child(fact(theme, "Started", started));
    }
    if let Some(path) = &data.path {
        body = body.child(
            text(path.clone())
                .key("telemetry-path")
                .font(theme.mono(size::TINY))
                .color(theme.faint)
                .truncate()
                .w_full(),
        );
    }
    section(theme, "session", "Session", None, body)
}

/// Title and close button over the scrolling sections.
fn panel(s: &State, theme: &Theme, session_id: &str, reduced_motion: bool) -> El {
    let data = data(s, session_id);
    let quota = data
        .model
        .as_deref()
        .and_then(|model| {
            let want = overview::quota_want_for_model(model, false)?;
            s.overview
                .store
                .quota(&want)
                .data
                .is_some_and(|q| q.available && !q.groups.is_empty())
                .then_some(model)
        })
        .and_then(|model| overview::lists::quota(s, model, theme));
    let header = row()
        .w_full()
        .h(40.0)
        .shrink_by(0.0)
        .pl(16.0)
        .pr(space::S)
        .center_y()
        .child(
            text("Telemetry".to_owned())
                .font(theme.text(size::UI, 600.0))
                .color(theme.fg),
        )
        .child(el().grow(1.0))
        .child(
            kit::icon_button(
                theme,
                "telemetry-close",
                &icons::CLOSE,
                "Close telemetry",
                |s: &mut State| s.telemetry.close(),
            )
            .size(36.0, 36.0),
        );
    let mut sections = col().w_full().pb(8.0).child(section(
        theme,
        "context",
        "Context",
        None,
        context(theme, &data),
    ));
    if let Some(quota) = quota {
        sections = sections.child(section(theme, "quotas", "Quotas", None, quota));
    }
    let sections = sections
        .child(section(
            theme,
            "tokens",
            "Tokens",
            Some(words(theme, "session total", theme.faint, size::TINY)),
            tokens(theme, &data),
        ))
        .child(compaction(s, theme, &data, reduced_motion))
        .child(watchdog(theme, &data))
        .child(session(theme, &data));
    col()
        .key(format!("telemetry-panel-{session_id}"))
        .w_full()
        .min_h(0.0)
        .child(header)
        .child(
            col()
                .key("telemetry-scroll")
                .w_full()
                .min_h(0.0)
                .shrink_by(1.0)
                .scroll(ScrollSpec {
                    stick_bottom: false,
                })
                .child(sections),
        )
}

/// The phone's bottom sheet, put after the chat.
pub fn sheet(
    s: &State,
    theme: &Theme,
    window_height: f32,
    strip_h: f32,
    reduced_motion: bool,
) -> Option<El> {
    if !s.telemetry.sheet.is_mounted() {
        return None;
    }
    let session_id = s.chat_id()?;
    let max_h = kit::sheet::max_height(window_height, theme) - kit::sheet::GRABBER_HEIGHT;
    let content = panel(s, theme, &session_id, reduced_motion).max_h(max_h);
    kit::sheet::view(
        &s.telemetry.sheet,
        theme,
        "telemetry-sheet",
        "Session telemetry",
        strip_h,
        content,
        |s: &mut State| s.telemetry.close(),
        move |s: &mut State, drag, tx| s.telemetry.sheet.on_drag(drag, tx, reduced_motion),
    )
}

/// The wide window's popover under the ring. Put it in the window's root.
pub fn popover(s: &State, theme: &Theme, window_height: f32, reduced_motion: bool) -> Option<El> {
    if !s.telemetry.popover {
        return None;
    }
    let session_id = s.chat_id()?;
    Some(
        panel(s, theme, &session_id, reduced_motion)
            .key("telemetry-popover")
            .w(340.0)
            .max_h((window_height - 96.0).clamp(120.0, 640.0))
            .fill(theme.panel)
            .border(1.0, theme.border)
            .radius(radius::XL)
            .role("dialog")
            .label("Session telemetry")
            .box_shadow(Shadow {
                x: 0.0,
                y: 12.0,
                blur: 36.0,
                spread: 0.0,
                color: Color::srgb(0x000000).alpha(if theme.dark { 0.55 } else { 0.18 }),
                inset: false,
            })
            .modal_tx(true, |s: &mut State, _| s.telemetry.close())
            .anchored_fit("telemetry-chip", Side::Bottom, Align::End, space::S),
    )
}
