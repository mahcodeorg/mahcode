//! The shared chat-locking summary progress card (matching `SummaryProgressCard.tsx`).

use rune::{El, IntoPressHandler, col, el, row, text};

use super::format::{WAITING_FOR_SLOT, format_duration, retry_text};
use super::motion::{
    Condense, CondenseStage, SnakeBorder, Sweep, condense, snake_border, stage_in, sweep,
};
use super::theme::{radius, size, space};
use super::{Look, Theme, icons, small_button};

/// One segment of the stage bar. Waiting and reasoning are not segments of their own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SummaryStep {
    pub stage: CondenseStage,
    pub label: &'static str,
}

pub const SUMMARY_STEPS: &[SummaryStep] = &[
    SummaryStep {
        stage: CondenseStage::Reading,
        label: "Read",
    },
    SummaryStep {
        stage: CondenseStage::Writing,
        label: "Write",
    },
];

pub fn stage_label(stage: CondenseStage) -> &'static str {
    match stage {
        CondenseStage::Waiting => "Not started yet",
        CondenseStage::Reading => "Reading the conversation",
        CondenseStage::Thinking => "Thinking it through",
        CondenseStage::Writing => "Writing the summary",
        CondenseStage::Finishing => "Finishing up",
    }
}

/// A rounded count of real output, or `None` while there is too little to mention.
pub fn words_text(words: u64) -> Option<String> {
    if words < 10 {
        return None;
    }
    let step = if words < 1000 { 10 } else { 100 };
    let rounded = ((words as f64 / step as f64).round() as u64) * step;
    Some(format!("About {} words written", format_commas(rounded)))
}

/// Format an unsigned integer with US thousands separators.
pub fn format_commas(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

pub struct RetryInfo<'a> {
    pub attempt: u32,
    pub max_retries: u32,
    pub retry_in_seconds: u64,
    pub error: &'a str,
}

pub struct SummaryProgressProps<'a> {
    pub key: &'a str,
    pub headline: &'a str,
    pub stage: CondenseStage,
    pub elapsed_ms: Option<i64>,
    pub words: u64,
    pub retry: Option<RetryInfo<'a>>,
    pub steps: &'a [SummaryStep],
    pub hint: &'a str,
    pub footnote: &'a str,
    pub error: Option<&'a str>,
    pub reduced_motion: bool,
}

/// The shared "the model is working on your context" card with condensing animation, snake border,
/// stage bar, and optional cancel / error-dismiss action.
pub fn summary_progress_card<M>(
    theme: &Theme,
    props: SummaryProgressProps<'_>,
    on_action: Option<(&str, impl IntoPressHandler<M>)>,
) -> El {
    if let Some(err) = props.error {
        let mut body = row()
            .w_full()
            .px(space::L)
            .py(space::M)
            .gap(space::S)
            .items_start()
            .child(icons::view(&icons::ALERT, 16.0, theme.danger))
            .child(
                col()
                    .grow(1.0)
                    .min_w(0.0)
                    .gap(space::XS)
                    .child(
                        text(props.headline.to_owned())
                            .font(theme.text(size::BODY, 550.0))
                            .color(theme.fg)
                            .wrap(),
                    )
                    .child(
                        text(err.to_owned())
                            .font(theme.text(size::SMALL, 400.0))
                            .color(theme.danger)
                            .wrap(),
                    ),
            );
        if let Some((label, handler)) = on_action {
            body = body.child(small_button(
                theme,
                &format!("{}-dismiss", props.key),
                None,
                label,
                Look::Quiet,
                handler,
            ));
        }
        return col()
            .key(format!("{}-error", props.key))
            .w_full()
            .radius(radius::L)
            .fill(theme.panel)
            .border(1.0, theme.danger.alpha(0.45))
            .child(body);
    }

    let queued = props.stage == CondenseStage::Waiting;
    let finishing = props.stage == CondenseStage::Finishing;
    let retry = if queued || finishing {
        None
    } else {
        props.retry.as_ref()
    };
    let words_line = if props.stage == CondenseStage::Writing {
        words_text(props.words)
    } else {
        None
    };
    let detail = if queued {
        WAITING_FOR_SLOT.to_owned()
    } else if let Some(r) = retry {
        retry_text(r.attempt, r.max_retries, r.retry_in_seconds)
    } else {
        words_line.unwrap_or_else(|| props.hint.to_owned())
    };
    let detail_color = if queued || retry.is_some() {
        theme.warn
    } else {
        theme.muted
    };

    let mut stage_row = row()
        .w_full()
        .gap(space::S)
        .items_baseline()
        .child(stage_in(
            theme,
            format!("{}-stage-{}", props.key, props.stage.as_str()),
            stage_label(props.stage),
            size::UI,
            theme.fg,
            props.reduced_motion,
        ));
    if let Some(ms) = props.elapsed_ms {
        stage_row = stage_row.child(
            text(format_duration(ms))
                .font(theme.text(size::SMALL, 400.0))
                .color(theme.faint)
                .shrink_by(0.0),
        );
    }

    let head = row()
        .w_full()
        .gap(space::M)
        .center_y()
        .child(condense(
            theme,
            Condense {
                key: format!("{}-condense", props.key),
                stage: props.stage,
                size: 48.0,
                reduced_motion: props.reduced_motion,
            },
        ))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(
                    text(props.headline.to_owned())
                        .font(theme.text(size::BODY, 550.0))
                        .color(theme.fg)
                        .wrap(),
                )
                .child(stage_row)
                .child(
                    text(detail)
                        .font(theme.text(size::SMALL, 400.0))
                        .color(detail_color)
                        .truncate(),
                ),
        );

    let bar = stage_bar(theme, props.steps, props.stage, props.reduced_motion);

    let mut footer = row().w_full().gap(space::M).center_y().child(
        text(props.footnote.to_owned())
            .font(theme.text(size::TINY, 400.0))
            .color(theme.faint)
            .grow(1.0)
            .min_w(0.0)
            .wrap(),
    );
    if let Some((label, handler)) = on_action {
        footer = footer.child(small_button(
            theme,
            &format!("{}-action", props.key),
            None,
            label,
            Look::Quiet,
            handler,
        ));
    }

    let inner = col()
        .w_full()
        .px(space::L)
        .py(space::M + 2.0)
        .gap(space::M - 2.0)
        .child(head)
        .child(bar)
        .child(footer);

    snake_border(
        theme,
        SnakeBorder {
            key: props.key.to_owned(),
            reduced_motion: props.reduced_motion,
            ..Default::default()
        }
        .wide(),
        inner,
    )
}

fn bar_segment(theme: &Theme, done: bool, active: bool, reduced_motion: bool) -> El {
    let track = el().w_full().h(4.0).radius(radius::PILL).fill(if done {
        theme.accent
    } else {
        theme.fg.alpha(0.08)
    });
    sweep(theme, Sweep::bar(active, reduced_motion), None, track)
}

fn stage_bar(
    theme: &Theme,
    steps: &[SummaryStep],
    stage: CondenseStage,
    reduced_motion: bool,
) -> El {
    let current = if stage == CondenseStage::Thinking {
        CondenseStage::Reading
    } else {
        stage
    };
    let active_idx: isize = if steps.is_empty() {
        if stage == CondenseStage::Waiting {
            -1
        } else {
            0
        }
    } else if stage == CondenseStage::Finishing {
        steps.len() as isize
    } else {
        steps
            .iter()
            .position(|s| s.stage == current)
            .map_or(-1, |i| i as isize)
    };

    let mut bar = row().w_full().gap(space::S - 2.0);
    if steps.is_empty() {
        bar = bar.child(
            bar_segment(theme, false, active_idx == 0, reduced_motion)
                .grow(1.0)
                .min_w(0.0),
        );
        return bar;
    }
    for (i, step) in steps.iter().enumerate() {
        let done = (i as isize) < active_idx;
        let active = (i as isize) == active_idx;
        let label_color = if active {
            theme.fg
        } else if done {
            theme.muted
        } else {
            theme.faint
        };
        let weight = if active { 550.0 } else { 400.0 };
        bar = bar.child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(space::XS)
                .child(bar_segment(theme, done, active, reduced_motion))
                .child(
                    text(step.label.to_owned())
                        .font(theme.text(size::TINY, weight))
                        .color(label_color)
                        .truncate(),
                ),
        );
    }
    bar
}
