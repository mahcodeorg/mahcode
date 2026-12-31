//! Shared animated overview progress card for compaction and model-switch summaries.
//!
//! Matches `frontend/src/components/session/overview/CompactionCard.tsx`.

use rune::{El, col, row, text};

use super::super::State;
use super::super::kit::{
    self, Condense, CondenseStage, Shimmer, SnakeBorder, Theme, Tone, WAITING_FOR_SLOT, focusable,
    format_duration, icons, radius, retry_text, size, space, stage_label, words_text,
};
use crate::model::compaction::SummaryProgressStage;
use crate::model::types::Bot;

/// Last rendered compaction card content per session so `slide_in` keeps it while closing.
#[derive(Clone, Debug)]
pub struct LastCompaction {
    pub stage: CondenseStage,
    pub since_ms: Option<i64>,
    pub elapsed_ms: Option<i64>,
    pub note: Option<String>,
    pub detail: String,
}

pub fn to_kit_stage(stage: SummaryProgressStage) -> CondenseStage {
    match stage {
        SummaryProgressStage::Waiting => CondenseStage::Waiting,
        SummaryProgressStage::Reading => CondenseStage::Reading,
        SummaryProgressStage::Thinking => CondenseStage::Thinking,
        SummaryProgressStage::Writing => CondenseStage::Writing,
        SummaryProgressStage::Finishing => CondenseStage::Finishing,
    }
}

struct CardProps<'a> {
    slot_key: String,
    id: &'a str,
    title: &'a str,
    stage: CondenseStage,
    elapsed_ms: Option<i64>,
    note: Option<String>,
    detail: String,
    running: bool,
    reduced_motion: bool,
    open_session: Option<String>,
}

fn progress_card(s: &State, theme: &Theme, props: CardProps<'_>) -> El {
    let lively = props.running && props.note.is_none();
    let clickable = props.open_session.is_some();
    let hovered = clickable && s.overview.compaction_card_hovered;

    let mut title_font = theme.text(size::SMALL, 500.0);
    title_font.line_height = 16.0;
    let title = if lively {
        kit::shimmer(
            theme,
            Shimmer {
                key: format!("{}-title", props.id),
                font: title_font,
                color: Some(theme.muted),
                highlight: Some(theme.accent),
                active: true,
                reduced_motion: props.reduced_motion,
            },
            props.title,
        )
    } else {
        text(props.title.to_owned())
            .key(format!("{}-title", props.id))
            .font(title_font)
            .color(theme.muted)
            .truncate()
            .min_w(0.0)
    };

    let mut head = row().w_full().gap(space::S).items_baseline().child(
        row()
            .grow(1.0)
            .min_w(0.0)
            .child(title)
            .child(rune::el().grow(1.0).min_w(0.0)),
    );
    if let Some(ms) = props.elapsed_ms {
        let mut elapsed_font = theme.text(size::TINY, 400.0);
        elapsed_font.line_height = 16.0;
        head = head.child(
            text(format_duration(ms))
                .key(format!("{}-elapsed", props.id))
                .font(elapsed_font)
                .font_features([(*b"tnum", 1)])
                .color(theme.faint)
                .shrink_by(0.0),
        );
    }

    let mut sub_font = theme.text(size::TINY, 400.0);
    sub_font.line_height = 15.0;
    let sub = if let Some(n) = props.note {
        text(n)
            .font(sub_font)
            .color(theme.shades(Tone::Warn).ink)
            .truncate()
            .min_w(0.0)
    } else {
        text(props.detail)
            .font(sub_font)
            .color(theme.faint)
            .truncate()
            .min_w(0.0)
    };

    let mut content = row()
        .w_full()
        .gap(10.0)
        .center_y()
        .px(12.0)
        .py(10.0)
        .child(kit::condense(
            theme,
            Condense {
                key: format!("{}-condense", props.id),
                stage: props.stage,
                size: 36.0,
                reduced_motion: props.reduced_motion,
            },
        ))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(head)
                .child(kit::stage_in(
                    theme,
                    format!("{}-stage-{}", props.id, props.stage.as_str()),
                    stage_label(props.stage),
                    size::TINY,
                    theme.muted,
                    props.reduced_motion,
                ))
                .child(sub),
        );

    if clickable {
        content = content.child(
            row()
                .w(12.0)
                .shrink_by(0.0)
                .center_y()
                .pl(if hovered && !props.reduced_motion {
                    2.0
                } else {
                    0.0
                })
                .child(icons::view(
                    &icons::CHEVRON_RIGHT,
                    14.0,
                    if hovered { theme.muted } else { theme.faint },
                )),
        );
    }

    let inner = match props.open_session {
        Some(session_id) => focusable(row(), theme)
            .key("overview-compaction-card")
            .w_full()
            .radius(radius::L - 1.5)
            .hover_fill(theme.fg.alpha(0.03))
            .on_hover_change(|s: &mut State, h, _| s.overview.compaction_card_hovered = h)
            .role("button")
            .label("Inspect live compaction")
            .on_press(move |s: &mut State| {
                s.open_compaction_live_from(&session_id, Some("overview-compaction-card"))
            })
            .child(content),
        None => row()
            .key("overview-summarizing-card")
            .w_full()
            .radius(radius::L - 1.5)
            .child(content),
    };

    let framed = col().w_full().py(2.0).child(kit::snake_border(
        theme,
        SnakeBorder {
            key: format!("{}-border", props.id),
            active: lively,
            reduced_motion: props.reduced_motion,
            ..Default::default()
        },
        inner,
    ));
    kit::slide_in(props.slot_key, props.running, props.reduced_motion, framed)
}

/// The animated overview card for a running compaction.
pub fn card(s: &State, bot: &Bot, theme: &Theme, reduced_motion: bool) -> El {
    let running = bot.compacting && !bot.summarizing;
    card_of(s, &bot.session_id, running, theme, reduced_motion)
}

/// The same card for any session; `running` says whether it compacts now.
pub(crate) fn card_of(
    s: &State,
    session_id: &str,
    running: bool,
    theme: &Theme,
    reduced_motion: bool,
) -> El {
    let slot_key = format!("overview-compaction-slot-{session_id}");
    let now_ms = chrono::Utc::now().timestamp_millis();
    let (stage, elapsed_ms, note, detail) = if running {
        let chat = s.chats.get(session_id);
        let progress = chat.map(|c| &c.summary_progress);
        let stage = progress.map_or(CondenseStage::Reading, |p| to_kit_stage(p.stage()));
        let elapsed_ms = chat
            .and_then(|c| c.summary_started_at_ms)
            .map(|ms| (now_ms - ms).max(0));
        let waiting = stage == CondenseStage::Waiting;
        let retry = if waiting {
            None
        } else {
            progress.and_then(|p| p.retry.as_ref())
        };
        let note = if waiting {
            Some(WAITING_FOR_SLOT.to_owned())
        } else {
            retry.map(|r| retry_text(r.attempt, r.max_retries, r.retry_in_seconds))
        };
        let detail = if stage == CondenseStage::Writing {
            words_text(progress.map_or(0, |p| p.words))
                .unwrap_or_else(|| "Recent messages are kept as they are.".to_owned())
        } else {
            "Recent messages are kept as they are.".to_owned()
        };
        (stage, elapsed_ms, note, detail)
    } else if let Some(last) = s.overview.compaction_last.get(session_id) {
        (
            last.stage,
            last.elapsed_ms,
            last.note.clone(),
            last.detail.clone(),
        )
    } else {
        (
            CondenseStage::Reading,
            None,
            None,
            "Recent messages are kept as they are.".to_owned(),
        )
    };

    let id = format!("overview-compaction-{session_id}");
    progress_card(
        s,
        theme,
        CardProps {
            slot_key,
            id: &id,
            title: "Compacting context…",
            stage,
            elapsed_ms,
            note,
            detail,
            running,
            reduced_motion,
            open_session: Some(session_id.to_owned()),
        },
    )
}

/// The same small card for a model switch summary (not clickable, no arrow).
pub fn summarizing_card(s: &State, bot: &Bot, theme: &Theme, reduced_motion: bool) -> El {
    let chat = s.chats.get(&bot.session_id);
    let progress = chat.map(|c| &c.summary_progress);
    let stage = progress.map_or(CondenseStage::Reading, |p| to_kit_stage(p.stage()));
    let now_ms = chrono::Utc::now().timestamp_millis();
    let elapsed_ms = chat
        .and_then(|c| c.summary_started_at_ms)
        .map(|ms| (now_ms - ms).max(0));
    let waiting = stage == CondenseStage::Waiting;
    let retry = if waiting {
        None
    } else {
        progress.and_then(|p| p.retry.as_ref())
    };
    let note = if waiting {
        Some(WAITING_FOR_SLOT.to_owned())
    } else {
        retry.map(|r| retry_text(r.attempt, r.max_retries, r.retry_in_seconds))
    };
    let detail = if stage == CondenseStage::Writing {
        words_text(progress.map_or(0, |p| p.words))
            .unwrap_or_else(|| "For the new model".to_owned())
    } else {
        "For the new model".to_owned()
    };
    let id = format!("overview-summarizing-{}", bot.session_id);
    progress_card(
        s,
        theme,
        CardProps {
            slot_key: format!("overview-summarizing-slot-{}", bot.session_id),
            id: &id,
            title: "Summarizing the chat…",
            stage,
            elapsed_ms,
            note,
            detail,
            running: bot.summarizing,
            reduced_motion,
            open_session: None,
        },
    )
}
