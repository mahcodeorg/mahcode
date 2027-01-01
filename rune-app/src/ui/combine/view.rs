use std::collections::BTreeSet;

use rune::{El, ScrollSpec, Tx, col, el, row, text, text_input};

use super::{Job, State};
use crate::ui::kit::{self, CondenseStage, Look, Theme, Tone, icons, radius, size, space};

fn line(theme: &Theme, words: impl Into<String>, color: rune::Color) -> El {
    text(words.into())
        .font(theme.text(size::SMALL, 450.0))
        .color(color)
        .wrap()
}

pub(in crate::ui) fn toolbar(s: &State, theme: &Theme) -> Option<El> {
    if s.sidebar.session_selection.selected.len() < 2 {
        return None;
    }
    let eligibility = s.combine_eligibility();
    Some(
        kit::small_button(
            theme,
            "combine-selection",
            None,
            "Combine",
            Look::Quiet,
            State::open_combine_dialog,
        )
        .label(eligibility.err().unwrap_or("Combine selected sessions"))
        .disabled(eligibility.is_err()),
    )
}

pub(in crate::ui) fn dialog(s: &State, theme: &Theme, narrow: bool) -> Option<El> {
    let dialog = s.combine.dialog.as_ref()?;
    let count = dialog.ids.len();
    let pending = dialog.pending.is_some();
    let heading = format!("Combine {count} sessions");
    let placeholder = format!("Combined session ({count} sessions)");
    let sessions: Vec<_> = dialog
        .ids
        .iter()
        .filter_map(|id| s.overview.store.session(id))
        .collect();
    let across = sessions
        .iter()
        .map(|session| &session.workspace_id)
        .collect::<BTreeSet<_>>()
        .len()
        > 1;
    let mut list = col()
        .w_full()
        .gap(space::XS)
        .padding(space::S)
        .radius(radius::M)
        .fill(theme.canvas)
        .child(
            row()
                .w_full()
                .gap(space::S)
                .center_y()
                .child(line(theme, format!("Selected sessions ({count})"), theme.muted).grow(1.0))
                .children(across.then(|| line(theme, "Across worktrees", theme.faint))),
        );
    let mut titles = col().w_full().gap(space::XS);
    for session in sessions {
        let workspace = across
            .then(|| {
                s.sidebar
                    .store
                    .workspaces_for(&session.project_id)
                    .iter()
                    .find(|ws| Some(&ws.id) == session.workspace_id.as_ref())
                    .map(|ws| ws.display_name.as_deref().unwrap_or(&ws.name))
            })
            .flatten();
        titles = titles.child(
            row()
                .w_full()
                .gap(space::XS)
                .center_y()
                .children(
                    session
                        .private
                        .then(|| icons::view(&icons::LOCK, 12.0, theme.muted)),
                )
                .child(
                    line(theme, session.label(), theme.fg)
                        .truncate()
                        .grow(1.0)
                        .min_w(0.0),
                )
                .children(
                    workspace.map(|name| line(theme, name, theme.muted).truncate().max_w(120.0)),
                ),
        );
    }
    list = list.child(
        col()
            .w_full()
            .min_h(0.0)
            .max_h(108.0)
            .scroll(ScrollSpec::default())
            .child(titles),
    );
    let input = text_input(&dialog.title, theme.text(size::UI, 400.0))
        .key("combine-title")
        .single_line()
        .grow(1.0)
        .min_w(0.0)
        .label("Title (optional)")
        .placeholder(kit::placeholder(&placeholder), theme.faint)
        .color(theme.fg)
        .caret_color(theme.accent)
        .read_only(pending)
        .on_edit(|s: &mut State| &mut s.combine.dialog.as_mut().unwrap().title)
        .on_submit(|s: &mut State, _: &mut Tx| s.start_combine());
    let body = col()
        .w_full()
        .gap(space::S)
        .child(
            col()
                .w_full()
                .px(space::L)
                .gap(space::S)
                .child(list)
                .child(line(theme, "Title (optional)", theme.muted))
                .child(
                    row()
                        .w_full()
                        .min_h(36.0)
                        .px(space::M)
                        .center_y()
                        .radius(radius::M)
                        .fill(theme.canvas)
                        .child(input),
                ),
        )
        .child(kit::checkbox_row(
            theme,
            "combine-delete",
            "Delete source sessions after combining",
            Some("Uncheck to archive them instead."),
            dialog.delete_sources,
            pending,
            |s: &mut State| {
                if let Some(dialog) = &mut s.combine.dialog {
                    dialog.delete_sources = !dialog.delete_sources;
                }
            },
        ))
        .child(kit::checkbox_row(
            theme,
            "combine-memory",
            "Also save lasting knowledge to Memory",
            Some("Extracts key preferences and conventions into project memory."),
            dialog.save_memory,
            pending,
            |s: &mut State| {
                if let Some(dialog) = &mut s.combine.dialog {
                    dialog.save_memory = !dialog.save_memory;
                }
            },
        ))
        .children(dialog.error.as_ref().map(|error| {
            let mut notice = col()
                .w_full()
                .px(space::L)
                .gap(space::XS)
                .child(line(theme, error, theme.danger).role("alert"));
            if error.contains("Choose a utility model first") {
                notice = notice.child(kit::link_button(
                    theme,
                    "combine-settings",
                    "Open Settings",
                    |s: &mut State| {
                        s.close_combine_dialog();
                        s.open_app_settings(Some(
                            crate::model::app_prefs::SettingsSection::Utility,
                        ));
                    },
                ));
            }
            notice
        }));
    let footer = row()
        .w_full()
        .px(space::L)
        .py(space::M)
        .gap(space::S)
        .justify_end()
        .child(
            kit::small_button(
                theme,
                "combine-dismiss",
                None,
                "Cancel",
                Look::Quiet,
                State::close_combine_dialog,
            )
            .disabled(pending),
        )
        .child(
            kit::small_button(
                theme,
                "combine-confirm",
                None,
                if pending { "Starting…" } else { &heading },
                Look::Accent,
                State::start_combine,
            )
            .disabled(pending || s.combine_sources(&dialog.ids).is_err()),
        );
    Some(kit::sheet_dialog_tx(
        theme,
        kit::Dialog {
            key: "combine-dialog",
            title: &heading,
            subtitle: Some(
                "Summarizes and cross-references these sessions into a single fresh thread.".into(),
            ),
            width: 460.0,
            body: col()
                .w_full()
                .min_h(0.0)
                .scroll(ScrollSpec::default())
                .child(body),
            footer: Some(footer),
        },
        narrow,
        |s: &mut State, _: &mut Tx| s.close_combine_dialog(),
    ))
}

fn action(s: &State, theme: &Theme, job: &Job, key: &str, resume: bool) -> El {
    let label = if resume { "Resume" } else { "Cancel & unlock" };
    let id = job.job_id.clone();
    kit::small_button(
        theme,
        key,
        None,
        label,
        if resume { Look::Accent } else { Look::Quiet },
        move |s: &mut State| s.change_combine(&id, resume),
    )
    .disabled(s.combine.pending.contains_key(&job.job_id))
}

pub(in crate::ui) fn banner(s: &State, theme: &Theme) -> Option<El> {
    if s.combine.jobs.is_empty() {
        return None;
    }
    let mut jobs = col().w_full().gap(space::XS);
    for job in s.combine.jobs.values() {
        let problem = job.needs_attention();
        let key = format!("combine-job-{}", job.job_id);
        let mut controls = row().w_full().gap(space::XS).center_y().justify_end();
        if problem {
            controls = controls.child(action(s, theme, job, &format!("{key}-resume"), true));
        }
        let cancel = action(s, theme, job, &format!("{key}-cancel"), false);
        jobs = jobs.child(
            col()
                .key(key)
                .w_full()
                .gap(space::XS)
                .padding(space::S)
                .radius(radius::M)
                .fill(if problem {
                    theme.danger.alpha(0.10)
                } else {
                    theme.hover
                })
                .role(if problem { "alert" } else { "status" })
                .child(line(theme, job.label(true), theme.fg))
                .children(
                    job.error
                        .as_ref()
                        .filter(|_| problem)
                        .map(|error| line(theme, error, theme.danger).truncate()),
                )
                .children((!problem).then(|| progress(theme, job)))
                .child(controls.child(cancel)),
        );
    }
    Some(
        col()
            .key("combine-jobs")
            .w_full()
            .max_h(180.0)
            .px(space::S)
            .py(space::XS)
            .scroll(ScrollSpec::default())
            .child(jobs),
    )
}

fn progress(theme: &Theme, job: &Job) -> El {
    let fraction = if job.status == "summarizing" && job.total > 0 {
        (job.completed as f32 / job.total as f32).clamp(0.08, 1.0)
    } else {
        1.0
    };
    row()
        .w_full()
        .h(3.0)
        .radius(radius::S)
        .fill(theme.hairline)
        .child(
            el().grow(fraction)
                .h_full()
                .radius(radius::S)
                .fill(theme.accent),
        )
        .child(el().grow(1.0 - fraction))
}

pub(in crate::ui) fn card(
    s: &State,
    id: &str,
    theme: &Theme,
    narrow: bool,
    reduced_motion: bool,
) -> Option<El> {
    let job = s.combine.job(id)?;
    let stage_label = job.label(false);
    if job.needs_attention() {
        let message = job
            .error
            .as_deref()
            .unwrap_or("This session is locked until the combine job is resumed or cancelled.");
        let headline = format!("{stage_label} · {}/{}", job.completed, job.total);
        return Some(
            col()
                .key("combine-failure")
                .w_full()
                .gap(space::S)
                .padding(space::M)
                .radius(radius::L)
                .fill(theme.shades(Tone::Danger).wash)
                .role("alert")
                .child(line(theme, headline, theme.fg))
                .child(line(theme, message, theme.danger))
                .child(
                    row()
                        .w_full()
                        .gap(space::S)
                        .justify_end()
                        .child(action(s, theme, job, "combine-failure-resume", true))
                        .child(action(s, theme, job, "combine-failure-cancel", false)),
                ),
        );
    }
    let stage = if job.queued {
        CondenseStage::Waiting
    } else if matches!(job.status.as_str(), "summarizing" | "synthesizing") {
        CondenseStage::Writing
    } else {
        CondenseStage::Finishing
    };
    let detail = if job.queued {
        kit::WAITING_FOR_SLOT.to_owned()
    } else if let Some(retry) = &job.retry {
        kit::retry_text(retry.attempt, retry.max_retries, retry.retry_in_seconds)
    } else if job.status == "summarizing" && job.total > 0 {
        format!(
            "{:.0}%",
            (100.0 * job.completed as f64 / job.total as f64).min(100.0)
        )
    } else {
        String::new()
    };
    let key = "combine-progress";
    let job_id = job.job_id.clone();
    let card = kit::progress_card(
        theme,
        kit::ProgressCard {
            key,
            headline: "Combining sessions",
            stage,
            stage_label: &stage_label,
            elapsed: None,
            detail: &detail,
            warn: job.queued || job.retry.is_some(),
            steps: &[],
            active: None,
            cancel_label: "Cancel & unlock",
            cancel_pending: s.combine.pending.contains_key(&job.job_id),
            footnote: "This session is locked while combining completes.",
            narrow,
            reduced_motion,
        },
        Some(move |s: &mut State| s.change_combine(&job_id, false)),
    );
    Some(
        col()
            .w_full()
            .gap(space::XS)
            .child(card)
            .child(progress(theme, job)),
    )
}

pub(in crate::ui) fn toast(s: &State, theme: &Theme) -> Option<El> {
    let item = s.toast.as_ref()?;
    let link = s
        .combine
        .result
        .as_ref()
        .filter(|link| link.toast == item.id)?;
    Some(
        row()
            .key("combine-result")
            .pin(
                Some(space::L),
                None,
                Some(space::L),
                Some(space::XL + theme.insets.bottom_or_keyboard()),
            )
            .gap(space::XS)
            .center_y()
            .justify_center()
            .child(
                kit::toast(
                    theme,
                    "combine-result-message",
                    &item.message,
                    item.tone,
                    State::dismiss_toast,
                )
                .min_w(0.0),
            )
            .child(
                kit::small_button(
                    theme,
                    "combine-open-result",
                    None,
                    "Open",
                    Look::Accent,
                    State::open_combine_result,
                )
                .disabled(link.request.is_some() && link.source.is_none()),
            ),
    )
}
