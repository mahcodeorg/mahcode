//! Live compaction inspection modal (`CompactionLiveModal.tsx`).
//! Behaviour is intentionally unchanged until Step 3.

use rune::{El, ScrollSpec, col, row, text};

use super::super::State;
use super::super::kit::{
    self, Segment, Theme, Tone, WAITING_FOR_SLOT, format_commas, format_duration, radius,
    retry_text, size, space,
};
use super::compaction_live_tab::live_tab;
use super::compaction_reading::reading_tab;
use super::compaction_state::{CompactionLiveSession, CompactionTab};
use crate::model::compaction::{CompactionLiveSnapshot, CompactionLiveStatus};

/// The Live compaction modal dialog.
pub fn dialog(s: &State, theme: &Theme, width: f32) -> Option<El> {
    let ses = s.overview.compaction_live.as_ref()?;
    let now_ms = chrono::Utc::now().timestamp_millis();
    let elapsed_ms = ses.elapsed_ms(now_ms);

    let body_inner = if ses.loading {
        row()
            .w_full()
            .gap(space::S)
            .center_y()
            .py(space::L)
            .child(kit::spinner_ring(theme, 14.0, theme.accent, false))
            .child(
                text("Loading compaction details…")
                    .font(theme.text(size::SMALL, 400.0))
                    .color(theme.muted),
            )
    } else if let Some(err) = &ses.error {
        kit::notice(theme, "compaction-live-error", Tone::Danger, err.clone())
    } else if let Some(live) = &ses.live {
        loaded_body(ses, live, elapsed_ms, theme, width)
    } else {
        text("No active or recent compaction found for this session.")
            .font(theme.text(size::SMALL, 400.0))
            .color(theme.muted)
            .wrap()
            .py(space::M)
    };

    let body = col()
        .key("compaction-live-body")
        .w_full()
        .min_h(220.0)
        .max_h(520.0)
        .shrink_by(1.0)
        .px(space::L)
        .pb(space::L)
        .gap(space::M)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .child(body_inner);

    let modal_w = (width - 2.0 * space::M).clamp(280.0, 680.0);
    Some(kit::dialog_tx(
        theme,
        kit::Dialog {
            key: "compaction-live-dialog",
            title: "Live compaction",
            subtitle: None,
            width: modal_w,
            body,
            footer: None,
        },
        State::close_compaction_live_tx,
    ))
}

fn loaded_body(
    ses: &CompactionLiveSession,
    live: &CompactionLiveSnapshot,
    elapsed_ms: i64,
    theme: &Theme,
    width: f32,
) -> El {
    let mut stack = col()
        .w_full()
        .gap(space::M)
        .child(metadata_strip(live, elapsed_ms, theme));

    if live.queued {
        stack = stack.child(kit::notice(
            theme,
            "compaction-queued",
            Tone::Warn,
            WAITING_FOR_SLOT,
        ));
    } else if let Some(retry) = &live.retry {
        stack = stack.child(kit::notice(
            theme,
            "compaction-retry",
            Tone::Warn,
            retry_text(retry.attempt, retry.max_retries, retry.retry_in_seconds),
        ));
    }

    if let Some(reason) = &live.quality_retry_reason {
        stack = stack.child(kit::notice(
            theme,
            "compaction-quality-retry",
            Tone::Accent,
            format!("Quality retry (attempt {}): {reason}", live.attempt),
        ));
    }

    if live.status == CompactionLiveStatus::Failed
        && let Some(err) = &live.error
    {
        stack = stack.child(kit::notice(
            theme,
            "compaction-failed-banner",
            Tone::Danger,
            err.clone(),
        ));
    }

    let reading_label = match &live.input {
        Some(input) => format!("Reading ({})", input.older_message_count),
        None => "Reading".to_owned(),
    };
    let tabs = [
        Segment::new(CompactionTab::Live, "Live"),
        Segment::new(CompactionTab::Reading, reading_label),
    ];
    stack = stack.child(kit::segmented(
        theme,
        "compaction-tabs",
        "Compaction view",
        &tabs,
        ses.tab,
        |s: &mut State, tab| {
            if let Some(ses) = s.overview.compaction_live.as_mut() {
                ses.tab = tab;
            }
        },
    ));

    match ses.tab {
        CompactionTab::Live => stack.child(live_tab(ses, live, theme).key("compaction-tab-live")),
        CompactionTab::Reading => stack.child(
            reading_tab(
                live.input.as_ref(),
                live.model.as_deref(),
                ses.prev_open,
                theme,
                width,
            )
            .key("compaction-tab-reading"),
        ),
    }
}

fn metadata_strip(live: &CompactionLiveSnapshot, elapsed_ms: i64, theme: &Theme) -> El {
    let (badge_label, tone) = if live.status == CompactionLiveStatus::Running {
        (live.stage.badge(), Tone::Accent)
    } else {
        let t = match live.status {
            CompactionLiveStatus::Completed => Tone::Success,
            CompactionLiveStatus::Failed => Tone::Danger,
            CompactionLiveStatus::Stopped => Tone::Neutral,
            CompactionLiveStatus::Running => Tone::Accent,
        };
        (live.status.badge(), t)
    };
    let mut strip = row()
        .w_full()
        .flex_wrap()
        .gap(space::S)
        .px(space::M)
        .py(space::S)
        .radius(radius::M)
        .fill(theme.fg.alpha(0.03))
        .border(1.0, theme.hairline)
        .center_y()
        .child(kit::badge(theme, tone, None, badge_label));

    if live.attempt > 1 {
        strip = strip.child(kit::badge(
            theme,
            Tone::Warn,
            None,
            &format!("Attempt {}", live.attempt),
        ));
    }
    if let Some(model) = &live.model {
        strip = strip.child(
            text(model.clone())
                .font(theme.mono(size::TINY))
                .color(theme.fg),
        );
    }
    strip = strip.child(
        text(format_duration(elapsed_ms))
            .font(theme.text(size::TINY, 400.0))
            .color(theme.faint),
    );
    if let Some(input) = &live.input {
        strip = strip.child(
            text(format!(
                "{} read · {} turns kept",
                input.older_message_count, input.kept_turns
            ))
            .font(theme.text(size::TINY, 400.0))
            .color(theme.muted),
        );
    }
    strip = strip.child(
        text(format!("{} words", format_commas(live.words)))
            .font(theme.text(size::TINY, 400.0))
            .color(theme.muted),
    );
    if live.status == CompactionLiveStatus::Completed
        && let (Some(input), Some(after)) = (&live.input, live.tokens_after)
    {
        let before = input.context_tokens_before.unwrap_or(input.tokens_before);
        strip = strip.child(
            text(format!(
                "{} → {} tokens",
                format_commas(before),
                format_commas(after)
            ))
            .font(theme.text(size::TINY, 450.0))
            .color(theme.fg),
        );
    }
    strip
}
