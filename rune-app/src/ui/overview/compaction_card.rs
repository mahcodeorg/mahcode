//! Overview's animated CompactionCard (`frontend/src/components/session/overview/CompactionCard.tsx`).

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

/// The animated overview card for a running compaction. Always mounted inside a `slide_in`
/// wrapper while the session is running or closing so sections below move smoothly.
pub fn card(s: &State, bot: &Bot, theme: &Theme, reduced_motion: bool) -> El {
    let running = bot.compacting && !bot.summarizing;
    let was_running = s.overview.compaction_was_running.contains(&bot.session_id);
    let slot_key = format!("overview-compaction-slot-{}", bot.session_id);
    if !running && !was_running {
        return col().key(slot_key);
    }

    let now_ms = chrono::Utc::now().timestamp_millis();
    let (stage, since_ms, elapsed_ms, note, detail) = if running {
        let chat = s.chats.get(&bot.session_id);
        let progress = chat.map(|c| &c.summary_progress);
        let stage = progress.map_or(CondenseStage::Reading, |p| to_kit_stage(p.stage()));
        let since_ms = chat.and_then(|c| c.summary_started_at_ms);
        let elapsed_ms = since_ms.map(|ms| (now_ms - ms).max(0));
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
        (stage, since_ms, elapsed_ms, note, detail)
    } else if let Some(last) = s.overview.compaction_last.get(&bot.session_id) {
        (
            last.stage,
            last.since_ms,
            last.elapsed_ms,
            last.note.clone(),
            last.detail.clone(),
        )
    } else {
        (
            CondenseStage::Reading,
            None,
            None,
            None,
            "Recent messages are kept as they are.".to_owned(),
        )
    };

    let lively = running && note.is_none();
    let session_id = bot.session_id.clone();
    let hovered = s.overview.compaction_card_hovered;

    let mut title_font = theme.text(size::SMALL, 500.0);
    title_font.line_height = 16.0;
    let title = if lively {
        kit::shimmer(
            theme,
            Shimmer {
                key: format!("overview-compaction-title-{}", bot.session_id),
                font: title_font,
                color: Some(theme.muted),
                highlight: Some(theme.accent),
                active: true,
                reduced_motion,
            },
            "Compacting context…",
        )
    } else {
        text("Compacting context…")
            .key(format!("overview-compaction-title-{}", bot.session_id))
            .font(title_font)
            .color(theme.muted)
            .truncate()
            .min_w(0.0)
    };

    let mut head = row()
        .w_full()
        .gap(space::S)
        .items_baseline()
        .child(title.grow(1.0).min_w(0.0));
    if let Some(ms) = elapsed_ms.or_else(|| since_ms.map(|s| (now_ms - s).max(0))) {
        let mut elapsed_font = theme.text(size::TINY, 400.0);
        elapsed_font.line_height = 16.0;
        head = head.child(
            text(format_duration(ms))
                .key(format!("overview-compaction-elapsed-{}", bot.session_id))
                .font(elapsed_font)
                .font_features([(*b"tnum", 1)])
                .color(theme.faint)
                .shrink_by(0.0),
        );
    }

    let mut sub_font = theme.text(size::TINY, 400.0);
    sub_font.line_height = 15.0;
    let sub = if let Some(n) = note {
        text(n)
            .font(sub_font)
            .color(theme.shades(Tone::Warn).ink)
            .truncate()
    } else {
        text(detail).font(sub_font).color(theme.faint).truncate()
    };

    let arrow = row()
        .w(16.0)
        .shrink_by(0.0)
        .center_y()
        .pl(if hovered && !reduced_motion { 2.0 } else { 0.0 })
        .child(icons::view(
            &icons::CHEVRON_RIGHT,
            14.0,
            if hovered { theme.muted } else { theme.faint },
        ));

    let content = row()
        .w_full()
        .gap(10.0)
        .center_y()
        .px(12.0)
        .py(10.0)
        .child(kit::condense(
            theme,
            Condense {
                key: format!("overview-compaction-condense-{}", bot.session_id),
                stage,
                size: 36.0,
                reduced_motion,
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
                    format!(
                        "overview-compaction-stage-{}-{}",
                        bot.session_id,
                        stage.as_str()
                    ),
                    stage_label(stage),
                    size::TINY,
                    theme.muted,
                    reduced_motion,
                ))
                .child(sub),
        )
        .child(arrow);

    let btn = focusable(row(), theme)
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
        .child(content);

    let framed = col().w_full().py(2.0).child(kit::snake_border(
        theme,
        SnakeBorder {
            key: format!("overview-compaction-border-{}", bot.session_id),
            active: lively,
            reduced_motion,
            ..Default::default()
        },
        btn,
    ));
    kit::slide_in(slot_key, running, reduced_motion, framed)
}
