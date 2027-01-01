//! Automation detail page: settings summary, prompt, and recent runs.

use rune::{El, col, row, text};

use super::actions::{load_runs, navigate, open_session, run_now, toggle};
use super::list_rows::project_chip;
use super::{AutomationRoute, menu_button, pane_header};
use crate::model::automations::{
    format_run_date_time, format_ttl, relative_until, run_duration, run_status_label,
    schedule_status_text,
};
use crate::model::overview::types::Run;
use crate::ui::State;
use crate::ui::kit::{self, Look, Theme, Tone, focusable, icons, radius, size, space};

const PAGE_MAX: f32 = 768.0;

pub fn view(s: &State, id: &str, theme: &Theme, narrow: bool) -> El {
    let Some(automation) = s.automations.find(id) else {
        return missing(theme, narrow);
    };

    let subtitle = (!automation.schedule_description.is_empty())
        .then_some(automation.schedule_description.as_str());
    let header = pane_header(
        theme,
        &automation.name,
        subtitle,
        true,
        Some(menu_button(theme, automation)),
        PAGE_MAX,
        narrow,
    );

    let now_ms = chrono::Utc::now().timestamp_millis();
    let toggle_busy = s.automations.busy.contains(id);
    let running_now = s.automations.running_now.contains(id);
    let toggle_id = automation.id.clone();
    let next_enabled = !automation.enabled;
    let edit_id = automation.id.clone();
    let run_id = automation.id.clone();
    let refresh_id = automation.id.clone();

    let card_bar = row()
        .w_full()
        .px(space::L)
        .py(space::M)
        .gap(space::S)
        .flex_wrap()
        .center_y()
        .border_sides([0.0, 0.0, 1.0, 0.0], theme.hairline)
        .child(
            row()
                .grow(1.0)
                .min_w(120.0)
                .gap(space::S)
                .center_y()
                .child(kit::switch(
                    theme,
                    "auto-detail-toggle",
                    if automation.enabled {
                        "Pause automation"
                    } else {
                        "Enable automation"
                    },
                    automation.enabled,
                    toggle_busy,
                    move |st: &mut State| toggle(st, toggle_id.clone(), next_enabled),
                ))
                .child(
                    text(if automation.enabled {
                        "Enabled"
                    } else {
                        "Paused"
                    })
                    .font(theme.text(size::UI, 450.0))
                    .color(theme.muted),
                ),
        )
        .child(
            kit::small_button(
                theme,
                "auto-detail-edit",
                Some(&icons::PENCIL),
                "Edit",
                Look::Quiet,
                move |st: &mut State| {
                    navigate(
                        st,
                        AutomationRoute::Edit {
                            id: edit_id.clone(),
                        },
                    );
                },
            )
            .h(32.0),
        )
        .child(
            kit::small_button_unless(
                running_now,
                theme,
                "auto-detail-run",
                Some(&icons::PLAY),
                if running_now { "Running…" } else { "Run now" },
                Look::Accent,
                move |st: &mut State| run_now(st, run_id.clone()),
            )
            .h(32.0),
        );

    let mut rows = col()
        .w_full()
        .px(space::L)
        .py(space::L)
        .gap(space::M)
        .child(detail_row(
            theme,
            "Project",
            row().child(project_chip(
                theme,
                if automation.project_name.is_empty() {
                    &automation.project_id
                } else {
                    &automation.project_name
                },
            )),
            narrow,
        ))
        .child(detail_text_row(
            theme,
            "Schedule",
            &automation.schedule_description,
            narrow,
        ))
        .child(detail_text_row(
            theme,
            "Status",
            &schedule_status_text(automation, now_ms),
            narrow,
        ))
        .child(detail_text_row(
            theme,
            "Model",
            automation.model.as_deref().unwrap_or("Default model"),
            narrow,
        ));
    if let Some(agent) = automation.agent.as_deref().filter(|a| !a.is_empty()) {
        rows = rows.child(detail_text_row(theme, "Agent", agent, narrow));
    }
    let ttl_text = match automation.session_ttl_seconds {
        Some(secs) => format!(
            "Run sessions are deleted after {} without activity",
            format_ttl(secs)
        ),
        None => "Off — run sessions are kept".to_owned(),
    };
    let overlap_text = if automation.overlap == "allow" {
        "Allow parallel runs"
    } else {
        "Skip if the previous run is still running"
    };
    let catch_up_text = if automation.catch_up == "run_once" {
        "Run once for missed times"
    } else {
        "Skip missed runs"
    };
    rows = rows
        .child(detail_text_row(theme, "Auto-delete", &ttl_text, narrow))
        .child(detail_text_row(theme, "Overlap", overlap_text, narrow))
        .child(detail_text_row(
            theme,
            "After downtime",
            catch_up_text,
            narrow,
        ));

    let prompt_box = col()
        .w_full()
        .px(space::L)
        .py(space::M)
        .gap(space::XS)
        .border_sides([1.0, 0.0, 0.0, 0.0], theme.hairline)
        .child(
            text("Prompt")
                .font(theme.text(size::SMALL, 450.0))
                .color(theme.faint),
        )
        .child(
            text(automation.prompt.clone())
                .font(theme.mono(size::SMALL))
                .color(theme.fg)
                .wrap()
                .w_full(),
        );

    let summary_card = col()
        .key("auto-detail-summary")
        .w_full()
        .radius(radius::XL)
        .fill(theme.panel)
        .border(1.0, theme.hairline)
        .child(card_bar)
        .child(rows)
        .child(prompt_box);

    // Recent runs section
    let runs_state = s.automations.runs.get(id);
    let runs_head = row()
        .w_full()
        .px(space::XS)
        .center_y()
        .child(
            text("Recent runs")
                .font(theme.text(size::UI, 550.0))
                .color(theme.muted)
                .grow(1.0),
        )
        .child(kit::icon_button(
            theme,
            "auto-runs-refresh",
            &icons::REFRESH,
            "Refresh runs",
            move |st: &mut State| load_runs(st, &refresh_id),
        ));

    let mut runs_sec = col()
        .key("auto-detail-runs")
        .w_full()
        .gap(space::S)
        .child(runs_head);

    if let Some(err) = runs_state.and_then(|r| r.error.as_deref()) {
        runs_sec = runs_sec.child(kit::notice(
            theme,
            "auto-runs-error",
            Tone::Danger,
            err.to_owned(),
        ));
    }

    match runs_state.and_then(|r| r.runs.as_deref()) {
        None if runs_state.is_some_and(|r| r.error.is_some()) => {}
        None => {
            runs_sec = runs_sec.child(
                kit::loading_line(
                    theme,
                    "auto-runs-loading",
                    "Loading runs…",
                    !theme.avatar_motion || !runs_state.is_some_and(|runs| runs.loading),
                )
                .py(space::S),
            );
        }
        Some([]) => {
            runs_sec = runs_sec.child(
                row()
                    .key("auto-runs-empty")
                    .w_full()
                    .py(space::XXL)
                    .px(space::L)
                    .center()
                    .radius(radius::XL)
                    .border(1.0, theme.border)
                    .child(
                        text("No runs yet. Use Run now to try it.")
                            .font(theme.text(size::UI, 400.0))
                            .color(theme.muted),
                    ),
            );
        }
        Some(runs) => {
            let mut list_card = col()
                .w_full()
                .radius(radius::XL)
                .fill(theme.panel)
                .border(1.0, theme.hairline);
            for (idx, run) in runs.iter().enumerate() {
                if idx > 0 {
                    list_card = list_card.child(kit::rule(theme));
                }
                list_card = list_card.child(run_row(run, now_ms, theme));
            }
            runs_sec = runs_sec.child(list_card);
        }
    }

    let body = row().w_full().justify_center().child(
        col()
            .w_full()
            .max_w(PAGE_MAX)
            .px(if narrow { space::L } else { space::XL })
            .py(space::XL)
            .gap(space::XL)
            .child(summary_card)
            .child(runs_sec),
    );

    col()
        .key(format!("auto-detail-page-{id}"))
        .w_full()
        .h_full()
        .min_h(0.0)
        .child(header)
        .child(
            col().w_full().grow(1.0).min_h(0.0).child(
                col()
                    .w_full()
                    .h_full()
                    .min_h(0.0)
                    .scroll(rune::ScrollSpec {
                        stick_bottom: false,
                    })
                    .child(body),
            ),
        )
}

fn missing(theme: &Theme, narrow: bool) -> El {
    let header = pane_header(theme, "Automation", None, true, None, PAGE_MAX, narrow);
    let body = col()
        .key("auto-detail-missing")
        .w_full()
        .grow(1.0)
        .center()
        .gap(space::M)
        .px(space::L)
        .child(
            text("This automation no longer exists")
                .font(theme.text(size::BODY, 500.0))
                .color(theme.fg),
        )
        .child(
            kit::small_button(
                theme,
                "auto-missing-back",
                None,
                "Back to automations",
                Look::Quiet,
                |s: &mut State| navigate(s, AutomationRoute::List),
            )
            .h(34.0),
        );
    col().w_full().h_full().min_h(0.0).child(header).child(body)
}

fn detail_text_row(theme: &Theme, label: &str, value: &str, narrow: bool) -> El {
    detail_row(
        theme,
        label,
        text(value.to_owned())
            .font(theme.text(size::UI, 400.0))
            .color(theme.fg)
            .wrap()
            .w_full(),
        narrow,
    )
}

fn detail_row(theme: &Theme, label: &str, value: El, narrow: bool) -> El {
    let lbl = text(label.to_owned())
        .font(theme.text(size::UI, 450.0))
        .color(theme.faint);
    if narrow {
        col().w_full().gap(space::HAIR).child(lbl).child(value)
    } else {
        row()
            .w_full()
            .gap(space::L)
            .items_start()
            .child(col().w(140.0).shrink_by(0.0).child(lbl))
            .child(col().grow(1.0).min_w(0.0).items_start().child(value))
    }
}

fn run_row(run: &Run, now_ms: i64, theme: &Theme) -> El {
    let tone = match run.status.as_str() {
        "succeeded" => Tone::Success,
        "failed" => Tone::Danger,
        "running" => Tone::Accent,
        _ => Tone::Neutral,
    };
    let trigger = match run.trigger.as_str() {
        "schedule" => "Scheduled",
        "manual" => "Manual",
        "catch_up" => "Catch-up",
        other => other,
    };
    let duration = run_duration(&run.started_at, run.finished_at.as_deref());
    let stamp = format!(
        "{} ({})",
        format_run_date_time(&run.started_at, None),
        relative_until(&run.started_at, now_ms)
    );

    let session_btn = match run.session_id.clone() {
        Some(sid) => focusable(row(), theme)
            .key(format!("auto-run-session-{}", run.id))
            .h(28.0)
            .px(space::S)
            .gap(space::XS)
            .center_y()
            .radius(radius::M)
            .hover_fill(theme.accent.alpha(0.1))
            .role("button")
            .label("Open session")
            .on_press(move |st: &mut State| open_session(st, sid.clone()))
            .child(
                text("Open session")
                    .font(theme.text(size::UI, 450.0))
                    .color(theme.accent),
            )
            .child(icons::view(&icons::EXTERNAL, 13.0, theme.accent)),
        None => row().h(28.0).px(space::S).center_y().child(
            text("No session")
                .font(theme.text(size::SMALL, 400.0))
                .color(theme.faint),
        ),
    };

    let mut top = row()
        .w_full()
        .gap(space::M)
        .flex_wrap()
        .center_y()
        .child(kit::status(theme, tone, run_status_label(&run.status)))
        .child(
            text(trigger.to_owned())
                .font(theme.text(size::UI, 400.0))
                .color(theme.muted),
        )
        .child(
            text(stamp)
                .font(theme.text(size::UI, 400.0))
                .color(theme.fg),
        );
    if !duration.is_empty() {
        top = top.child(
            text(duration)
                .font(theme.text(size::UI, 400.0))
                .color(theme.faint),
        );
    }
    top = top.child(row().grow(1.0)).child(session_btn);

    let mut out = col()
        .key(format!("auto-run-{}", run.id))
        .w_full()
        .px(space::L)
        .py(space::M)
        .gap(space::XS)
        .child(top);
    if let Some(err) = &run.error {
        out = out.child(
            text(err.clone())
                .font(theme.text(size::SMALL, 400.0))
                .color(theme.danger)
                .wrap()
                .w_full(),
        );
    }
    out
}
