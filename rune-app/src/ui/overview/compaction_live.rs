//! Live compaction inspection modal (`CompactionLiveModal.tsx`).

use rune::{Beat, Color, Easing, El, ScrollSpec, Sequence, col, row, text};

use super::super::State;
use super::super::kit::{
    self, Segment, Theme, Tone, WAITING_FOR_SLOT, format_commas, format_duration, radius,
    retry_text, size, space,
};
use super::compaction_live_tab::live_tab;
use super::compaction_reading::reading_tab;
use super::compaction_state::{CompactionLiveSession, CompactionTab};
use crate::model::compaction::{CompactionLiveSnapshot, CompactionLiveStatus};

/// Matches Tailwind `sm:` in `Sheet.tsx`: below 640 px the dialog becomes a bottom sheet.
const SHEET_BREAK: f32 = 640.0;
const TAB_FADE_FRAMES: &[Beat] = &[
    Beat::new(0.0).opacity(0.0),
    Beat::new(0.15).opacity(1.0).easing(Easing::EASE_OUT),
];

/// The Live compaction modal dialog.
pub fn dialog(
    s: &State,
    theme: &Theme,
    width: f32,
    height: f32,
    reduced_motion: bool,
) -> Option<El> {
    let ses = s.overview.compaction_live.as_ref()?;
    let now_ms = chrono::Utc::now().timestamp_millis();
    let elapsed_ms = ses.elapsed_ms(now_ms);
    let sheet = width < SHEET_BREAK;
    let modal_w = if sheet {
        width
    } else {
        (width - 2.0 * space::L).clamp(280.0, 672.0)
    };
    let tabs_w = (modal_w - 2.0 * space::L).max(0.0);

    let body_inner = if ses.loading {
        row()
            .w_full()
            .gap(space::S)
            .center_y()
            .py(space::L)
            .child(kit::spinner_ring(theme, 14.0, theme.accent, reduced_motion))
            .child(
                text("Loading compaction details…")
                    .font(theme.text(size::SMALL, 400.0))
                    .color(theme.muted),
            )
    } else if let Some(err) = &ses.error {
        kit::notice(theme, "compaction-live-error", Tone::Danger, err.clone())
    } else if let Some(live) = &ses.live {
        loaded_body(
            ses,
            live,
            elapsed_ms,
            theme,
            width,
            height,
            tabs_w,
            reduced_motion,
        )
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
        .min_h(height * 0.40)
        .shrink_by(1.0)
        .px(space::L)
        .pb(space::L)
        .pt(space::M)
        .gap(space::M)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .child(body_inner);

    Some(kit::sheet_dialog_tx(
        theme,
        kit::Dialog {
            key: "compaction-live-dialog",
            title: "Live compaction",
            subtitle: None,
            width: modal_w,
            body,
            footer: None,
        },
        sheet,
        State::close_compaction_live_tx,
    ))
}

#[allow(clippy::too_many_arguments)]
fn loaded_body(
    ses: &CompactionLiveSession,
    live: &CompactionLiveSnapshot,
    elapsed_ms: i64,
    theme: &Theme,
    width: f32,
    height: f32,
    tabs_w: f32,
    reduced_motion: bool,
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
    stack = stack.child(kit::segmented_motion(
        theme,
        "compaction-tabs",
        "Compaction view",
        &tabs,
        ses.tab,
        Some(tabs_w),
        reduced_motion,
        |s: &mut State, tab| {
            if let Some(ses) = s.overview.compaction_live.as_mut() {
                ses.set_tab(tab);
            }
        },
    ));

    let content = match ses.tab {
        CompactionTab::Live => {
            live_tab(ses, live, theme, width, height, reduced_motion).key("compaction-tab-live")
        }
        CompactionTab::Reading => reading_tab(
            live.input.as_ref(),
            live.model.as_deref(),
            ses.prev_open,
            &ses.prev_checkpoint_rc,
            theme,
            width,
            height,
            reduced_motion,
        )
        .key("compaction-tab-reading"),
    };
    let mut panel = col()
        .key(format!("compaction-tab-panel-{}", ses.tab_change_seq))
        .w_full()
        .child(content);
    if !reduced_motion && ses.tab_change_seq > 0 {
        panel = panel.sequence(Sequence::new(TAB_FADE_FRAMES));
    }
    stack.child(panel)
}

/// Web-exact status badge: sentence case, 11 px medium, fully round, 8x2 px padding, tinted
/// background without a border.
fn status_pill(theme: &Theme, tone: Tone, label: &str) -> El {
    let (bg, fg): (Color, Color) = match tone {
        Tone::Accent => (theme.accent.alpha(0.15), theme.accent),
        Tone::Success => (theme.success.alpha(0.15), theme.success),
        Tone::Danger => (theme.danger.alpha(0.15), theme.danger),
        Tone::Warn => (theme.warn.alpha(0.15), theme.warn),
        _ => (theme.fg.alpha(0.10), theme.muted),
    };
    row()
        .px(8.0)
        .py(2.0)
        .radius(radius::PILL)
        .fill(bg)
        .center_y()
        .shrink_by(0.0)
        .child(
            text(label.to_owned())
                .font(theme.text(size::TINY, 500.0))
                .color(fg),
        )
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
        .child(status_pill(theme, tone, badge_label));

    if live.attempt > 1 {
        strip = strip.child(status_pill(
            theme,
            Tone::Warn,
            &format!("Attempt {}", live.attempt),
        ));
    }
    if let Some(model) = &live.model {
        strip = strip.child(
            text(model.clone())
                .font(theme.mono(size::TINY))
                .color(theme.fg.alpha(0.9)),
        );
    }
    strip = strip.child(
        text(format_duration(elapsed_ms))
            .font(theme.text(size::TINY, 400.0))
            .font_features([(*b"tnum", 1)])
            .color(theme.faint),
    );
    if let Some(input) = &live.input {
        strip = strip.child(
            text(format!(
                "{} read · {} turns kept",
                input.older_message_count, input.kept_turns
            ))
            .font(theme.text(size::TINY, 400.0))
            .font_features([(*b"tnum", 1)])
            .color(theme.muted),
        );
    }
    strip = strip.child(
        text(format!("{} words", format_commas(live.words)))
            .font(theme.text(size::TINY, 400.0))
            .font_features([(*b"tnum", 1)])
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
            .font(theme.text(size::TINY, 500.0))
            .font_features([(*b"tnum", 1)])
            .color(theme.fg.alpha(0.9)),
        );
    }
    strip
}
