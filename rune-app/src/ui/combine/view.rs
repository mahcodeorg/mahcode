use rune::{El, ScrollSpec, col, el, row, text};

use super::{Job, State};
use crate::ui::kit::{self, CondenseStage, Look, Theme, Tone, radius, size, space};

pub(super) fn line(theme: &Theme, words: impl Into<String>, color: rune::Color) -> El {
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
    let button = kit::small_button_unless(
        eligibility.is_err(),
        theme,
        "combine-selection",
        None,
        "Combine",
        Look::Quiet,
        State::open_combine_dialog,
    );
    Some(match eligibility {
        Ok(()) => button,
        Err(reason) => row()
            .key("combine-selection-help")
            .help(reason)
            .child(button.label(reason)),
    })
}

pub(in crate::ui) fn phone_selection_reason(s: &State, theme: &Theme) -> Option<El> {
    (s.sidebar.session_selection.selected.len() >= 2).then_some(())?;
    let reason = s.combine_eligibility().err()?;
    Some(
        line(theme, reason, theme.muted)
            .key("combine-selection-reason")
            .w_full()
            .px(space::M)
            .pb(space::XS),
    )
}

fn action(s: &State, theme: &Theme, job: &Job, key: &str, resume: bool) -> El {
    let label = if resume { "Resume" } else { "Cancel & unlock" };
    let id = job.job_id.clone();
    kit::small_button_unless(
        s.combine.pending.contains_key(&job.job_id),
        theme,
        key,
        None,
        label,
        if resume { Look::Accent } else { Look::Quiet },
        move |s: &mut State| s.change_combine(&id, resume),
    )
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
                .min_w(0.0)
                .w(0.0)
                .grow(1.0),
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
