//! Recent self-reflection runs list (`ReflectionSection.tsx`).

use rune::{El, ScrollSpec, col, el, row, text};

use super::super::State;
use super::super::kit::{self, Theme, Tone, focusable, radius, size, space};
use super::relative_time;
use crate::model::settings::memory::{
    RUNS_PREVIEW_COUNT, ReflectionRunRecord, ReflectionRunStatus,
};

fn run_tone(status: ReflectionRunStatus) -> Tone {
    match status {
        ReflectionRunStatus::Running => Tone::Accent,
        ReflectionRunStatus::Succeeded => Tone::Success,
        ReflectionRunStatus::Failed => Tone::Danger,
        ReflectionRunStatus::Cancelled => Tone::Neutral,
    }
}

fn run_row(theme: &Theme, run: &ReflectionRunRecord, is_first: bool) -> El {
    let mut left = row()
        .grow(1.0)
        .min_w(0.0)
        .gap(space::S)
        .center_y()
        .child(kit::status(theme, run_tone(run.status), run.status.label()))
        .child(
            text(run.trigger.label())
                .font(theme.text(size::SMALL, 450.0))
                .color(theme.muted),
        )
        .child(
            text(relative_time(&run.started_at))
                .font(theme.text(size::SMALL, 400.0))
                .color(theme.faint),
        );
    if let Some(err) = run.error.as_deref().filter(|e| !e.is_empty()) {
        left = left.child(
            text(err.to_owned())
                .font(theme.text(size::SMALL, 450.0))
                .color(theme.danger)
                .truncate()
                .min_w(0.0),
        );
    }

    let right = row()
        .shrink_by(0.0)
        .gap(space::S)
        .center_y()
        .child(
            text(format!(
                "+{} ~{} ⤳{}",
                run.added, run.updated, run.superseded
            ))
            .font(theme.mono(size::TINY))
            .color(theme.muted),
        )
        .child(
            text(format!("· {}s", run.sessions_seen))
                .font(theme.mono(size::TINY))
                .color(theme.faint),
        );

    let mut card_row = col().key(format!("memories-run-{}", run.id)).w_full();
    if !is_first {
        card_row = card_row.child(el().w_full().h(1.0).fill(theme.hairline));
    }
    card_row.child(
        row()
            .w_full()
            .px(space::L)
            .py(space::S + 2.0)
            .gap(space::M)
            .center_y()
            .child(left)
            .child(right),
    )
}

/// The "Recent runs" box, or `None` when there are no runs yet.
pub(super) fn runs_section(s: &State, theme: &Theme) -> Option<El> {
    let mem = &s.memories;
    if mem.runs.is_empty() {
        return None;
    }
    let visible_count = if mem.show_all_runs {
        mem.runs.len()
    } else {
        mem.runs.len().min(RUNS_PREVIEW_COUNT)
    };
    let mut runs_list = col()
        .key("memories-runs-list")
        .w_full()
        .max_h(320.0)
        .radius(radius::XL)
        .clip_rounded(radius::XL)
        .fill(theme.fg.alpha(0.025))
        .border(1.0, theme.hairline)
        .scroll(ScrollSpec {
            stick_bottom: false,
        });
    for (idx, run) in mem.runs.iter().take(visible_count).enumerate() {
        runs_list = runs_list.child(run_row(theme, run, idx == 0));
    }

    let mut runs_box = col()
        .key("memories-runs-section")
        .w_full()
        .gap(space::XS + 2.0)
        .child(
            text(format!("Recent runs ({})", mem.runs.len()))
                .font(theme.text(size::SMALL, 550.0))
                .color(theme.muted),
        )
        .child(runs_list);

    if mem.runs.len() > RUNS_PREVIEW_COUNT {
        let toggle_label = if mem.show_all_runs {
            "Show fewer runs".to_owned()
        } else {
            format!("Show all {} runs", mem.runs.len())
        };
        runs_box = runs_box.child(
            focusable(row(), theme)
                .key("memories-runs-toggle")
                .px(space::XS)
                .py(space::HAIR)
                .radius(radius::S)
                .role("button")
                .label(toggle_label.clone())
                .on_press(|st: &mut State| {
                    st.memories.show_all_runs = !st.memories.show_all_runs;
                })
                .child(
                    text(toggle_label)
                        .font(theme.text(size::SMALL, 500.0))
                        .color(theme.muted),
                ),
        );
    }

    Some(runs_box)
}
